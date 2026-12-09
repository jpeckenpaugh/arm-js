//! Deterministic GPU device for the arm-rs appliance.
//!
//! [`GpuDevice`] wraps exactly one `lodolite_gles::Context`, a solid program,
//! a textured program, a reusable vertex buffer/VAO pair, and an 8x8 built-in
//! gem texture. It decodes the frozen [`gpu_protocol`] stream, validates the
//! whole frame before touching the renderer, draws through the general
//! pipeline, and reads back the full RGBA8 framebuffer.
//!
//! This crate is `#![no_std]` + `extern crate alloc` (the lodolite context
//! allocates its surfaces), and contains no `unsafe`, so the deferred wasm
//! host can reuse it unchanged.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

use gpu_protocol::{
    errno, validate_request, Command, ParseError, Parser, RequestError, MAX_DIMENSION,
};
use lodolite_gles::{
    BlendFactor, BufferId, BuiltinProgram, ClearMask, Context, Counters, Format, Mode, ProgramId,
    TextureId, Usage, VaoId,
};

/// Built-in sprite texture edge length.
pub const GEM_SIZE: u32 = 8;

/// Cumulative device counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stats {
    /// Successful submissions.
    pub submits: u64,
    /// `PRESENT` commands executed (one per successful submit).
    pub frames: u64,
    /// Draw calls issued across all commands.
    pub draws: u64,
    /// Vertices submitted to the pipeline.
    pub vertices: u64,
    /// Fragments shaded by the rasteriser.
    pub fragments: u64,
    /// Bytes written by clears and fragment writes.
    pub bytes: u64,
    /// lodolite's deterministic simulated-cycle cost model.
    pub cycles: u64,
}

impl Stats {
    /// Add another counter snapshot into this one.
    pub fn accumulate(&mut self, other: Stats) {
        self.submits = self.submits.saturating_add(other.submits);
        self.frames = self.frames.saturating_add(other.frames);
        self.draws = self.draws.saturating_add(other.draws);
        self.vertices = self.vertices.saturating_add(other.vertices);
        self.fragments = self.fragments.saturating_add(other.fragments);
        self.bytes = self.bytes.saturating_add(other.bytes);
        self.cycles = self.cycles.saturating_add(other.cycles);
    }
}

/// Device failure classes mapped to the frozen errno table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuError {
    /// Bad request shape, malformed command, bad rectangle or PRESENT rule.
    Invalid,
    /// A command/framebuffer/dimension cap was exceeded.
    TooBig,
    /// The renderer returned an error.
    Io,
}

impl GpuError {
    /// Negative errno suitable for `r0`.
    pub fn errno(self) -> i32 {
        match self {
            GpuError::Invalid => -errno::EINVAL,
            GpuError::TooBig => -errno::E2BIG,
            GpuError::Io => -errno::EIO,
        }
    }
}

impl core::fmt::Display for GpuError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            GpuError::Invalid => f.write_str("invalid GPU command stream"),
            GpuError::TooBig => f.write_str("GPU request exceeds a cap"),
            GpuError::Io => f.write_str("GPU renderer error"),
        }
    }
}

impl From<RequestError> for GpuError {
    fn from(value: RequestError) -> Self {
        match value {
            RequestError::TooBig => GpuError::TooBig,
            RequestError::Invalid => GpuError::Invalid,
        }
    }
}

impl From<ParseError> for GpuError {
    fn from(_value: ParseError) -> Self {
        GpuError::Invalid
    }
}

impl From<lodolite_gles::Error> for GpuError {
    fn from(_value: lodolite_gles::Error) -> Self {
        GpuError::Io
    }
}

/// One deterministic 2D device for a fixed framebuffer size.
pub struct GpuDevice {
    width: u32,
    height: u32,
    ctx: Context,
    solid: ProgramId,
    textured: ProgramId,
    buffer: BufferId,
    solid_vao: VaoId,
    tex_vao: VaoId,
    gem: TextureId,
    stats: Stats,
}

impl GpuDevice {
    /// Create a device and its renderer state.
    pub fn new(width: u32, height: u32) -> Result<Self, GpuError> {
        if width == 0 || height == 0 {
            return Err(GpuError::Invalid);
        }
        if width > MAX_DIMENSION || height > MAX_DIMENSION {
            return Err(GpuError::TooBig);
        }
        let mut ctx = Context::new(width, height).map_err(|_| GpuError::Io)?;
        let solid = ctx.create_program(BuiltinProgram::Solid);
        let textured = ctx.create_program(BuiltinProgram::Textured);
        let buffer = ctx.create_buffer();

        let solid_vao = ctx.create_vao();
        // position (2 x f32) + per-vertex RGBA (4 x f32)
        ctx.vertex_attrib(solid_vao, 0, buffer, 2, 24, 0, 0)?;
        ctx.vertex_attrib(solid_vao, 3, buffer, 4, 24, 8, 0)?;

        let tex_vao = ctx.create_vao();
        // position (2 x f32) + UV (2 x f32)
        ctx.vertex_attrib(tex_vao, 0, buffer, 2, 16, 0, 0)?;
        ctx.vertex_attrib(tex_vao, 1, buffer, 2, 16, 8, 0)?;

        let projection = lodolite_gles::ortho_pixels(width, height);
        ctx.use_program(solid)?;
        ctx.uniform_mat4(lodolite_gles::Uniform::Mvp, &projection)?;
        ctx.use_program(textured)?;
        ctx.uniform_mat4(lodolite_gles::Uniform::Mvp, &projection)?;

        let gem = ctx.create_texture_2d(GEM_SIZE, GEM_SIZE, Format::Rgba8);
        ctx.texture_sub_image(gem, 0, 0, 0, 0, GEM_SIZE, GEM_SIZE, &GEM_TEXTURE)?;
        ctx.sampler(
            gem,
            lodolite_gles::Filter::Nearest,
            lodolite_gles::Filter::Nearest,
            lodolite_gles::Wrap::ClampToEdge,
        )?;
        ctx.bind_texture(0, Some(gem))?;
        ctx.set_viewport(0, 0, width, height)?;
        ctx.set_scissor_test(false);
        ctx.set_depth_test(false);
        ctx.set_stencil_test(false);
        ctx.set_blend(false);

        Ok(Self {
            width,
            height,
            ctx,
            solid,
            textured,
            buffer,
            solid_vao,
            tex_vao,
            gem,
            stats: Stats::default(),
        })
    }

    /// Framebuffer dimensions.
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Cumulative counters since this device was created.
    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Validate and render one frame, writing `width * height * 4` RGBA8 bytes
    /// into `fb`. Returns the number of bytes written.
    ///
    /// The entire stream is parsed and bounds-checked before any draw, so a
    /// malformed request cannot leave a partially rendered frame.
    pub fn submit(&mut self, cmd: &[u8], fb: &mut [u8]) -> Result<u32, GpuError> {
        validate_request(cmd.len(), fb.len(), self.width, self.height)?;
        self.validate_stream(cmd)?;

        let before = self.ctx.counters();
        let execute = (|| -> Result<(), GpuError> {
            let mut parser = Parser::new(cmd)?;
            while let Some(command) = parser.next_command()? {
                match command {
                    Command::Clear { color } => {
                        self.ctx.clear(ClearMask::COLOR, rgba(color), 1.0, 0)?;
                    }
                    Command::Rect { x, y, w, h, color } => {
                        self.draw_solid(x, y, w, h, color, false)?;
                    }
                    Command::AlphaRect { x, y, w, h, color } => {
                        self.draw_solid(x, y, w, h, color, true)?;
                    }
                    Command::Sprite { x, y, w, h, tint } => {
                        self.draw_sprite(x, y, w, h, tint)?;
                    }
                    Command::Present => {}
                }
            }
            parser.finish()?;
            Ok(())
        })();
        if let Err(error) = execute {
            // Leave pipeline state in a clean, non-blended condition.
            self.ctx.set_blend(false);
            return Err(error);
        }

        self.ctx
            .read_pixels(0, 0, self.width, self.height, fb)
            .map_err(|_| GpuError::Io)?;

        let after = self.ctx.counters();
        accumulate_counters(&mut self.stats, before, after);
        self.stats.submits = self.stats.submits.saturating_add(1);
        self.stats.frames = self.stats.frames.saturating_add(1);
        Ok(fb.len() as u32)
    }

    fn validate_stream(&self, cmd: &[u8]) -> Result<(), GpuError> {
        let mut parser = Parser::new(cmd)?;
        let mut saw_command = false;
        while let Some(command) = parser.next_command()? {
            match command {
                Command::Present => {}
                Command::Clear { .. } => saw_command = true,
                Command::Rect { x, y, w, h, .. }
                | Command::AlphaRect { x, y, w, h, .. }
                | Command::Sprite { x, y, w, h, .. } => {
                    saw_command = true;
                    let right = x.checked_add(w).ok_or(GpuError::Invalid)?;
                    let bottom = y.checked_add(h).ok_or(GpuError::Invalid)?;
                    if right > self.width || bottom > self.height {
                        return Err(GpuError::Invalid);
                    }
                }
            }
        }
        parser.finish()?;
        if !saw_command {
            return Err(GpuError::Invalid);
        }
        Ok(())
    }

    fn draw_solid(
        &mut self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        color: [u8; 4],
        blend: bool,
    ) -> Result<(), GpuError> {
        let mut data = [0u8; 6 * 24];
        let corners = [
            (x, y),
            (x + w, y),
            (x, y + h),
            (x + w, y),
            (x + w, y + h),
            (x, y + h),
        ];
        let rgba = rgba(color);
        for (index, (px, py)) in corners.iter().enumerate() {
            write_f32_pair(&mut data[index * 24..], *px as f32, *py as f32);
            write_f32_quad(&mut data[index * 24 + 8..], rgba);
        }
        self.ctx.buffer_data(self.buffer, &data, Usage::Dynamic)?;
        self.ctx.use_program(self.solid)?;
        self.ctx.bind_vao(self.solid_vao)?;
        self.ctx.set_blend(blend);
        if blend {
            self.ctx
                .blend_func(BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha);
            self.ctx.blend_equation(lodolite_gles::BlendEquation::Add);
        }
        let result = self.ctx.draw_arrays(Mode::Triangles, 0, 6);
        if blend {
            self.ctx.set_blend(false);
        }
        result.map_err(|_| GpuError::Io)
    }

    fn draw_sprite(
        &mut self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        tint: [u8; 4],
    ) -> Result<(), GpuError> {
        let mut data = [0u8; 6 * 16];
        let corners = [
            (x, y, 0.0f32, 0.0f32),
            (x + w, y, 1.0, 0.0),
            (x, y + h, 0.0, 1.0),
            (x + w, y, 1.0, 0.0),
            (x + w, y + h, 1.0, 1.0),
            (x, y + h, 0.0, 1.0),
        ];
        for (index, (px, py, u, v)) in corners.iter().enumerate() {
            write_f32_pair(&mut data[index * 16..], *px as f32, *py as f32);
            write_f32_pair(&mut data[index * 16 + 8..], *u, *v);
        }
        self.ctx.buffer_data(self.buffer, &data, Usage::Dynamic)?;
        self.ctx.use_program(self.textured)?;
        self.ctx.bind_vao(self.tex_vao)?;
        self.ctx.bind_texture(0, Some(self.gem))?;
        self.ctx
            .uniform_vec4(lodolite_gles::Uniform::Color, rgba(tint))?;
        self.ctx
            .blend_func(BlendFactor::SrcAlpha, BlendFactor::OneMinusSrcAlpha);
        self.ctx.blend_equation(lodolite_gles::BlendEquation::Add);
        self.ctx.set_blend(true);
        let result = self.ctx.draw_arrays(Mode::Triangles, 0, 6);
        self.ctx.set_blend(false);
        result.map_err(|_| GpuError::Io)
    }
}

fn accumulate_counters(stats: &mut Stats, before: Counters, after: Counters) {
    stats.draws = stats
        .draws
        .saturating_add(after.draws.saturating_sub(before.draws));
    stats.vertices = stats
        .vertices
        .saturating_add(after.vertices.saturating_sub(before.vertices));
    stats.fragments = stats
        .fragments
        .saturating_add(after.fragments.saturating_sub(before.fragments));
    stats.bytes = stats
        .bytes
        .saturating_add(after.bytes_written.saturating_sub(before.bytes_written));
    stats.cycles = stats.cycles.saturating_add(
        after
            .simulated_cycles
            .saturating_sub(before.simulated_cycles),
    );
}

fn rgba(color: [u8; 4]) -> [f32; 4] {
    [
        color[0] as f32 / 255.0,
        color[1] as f32 / 255.0,
        color[2] as f32 / 255.0,
        color[3] as f32 / 255.0,
    ]
}

fn write_f32_pair(dst: &mut [u8], a: f32, b: f32) {
    dst[0..4].copy_from_slice(&a.to_le_bytes());
    dst[4..8].copy_from_slice(&b.to_le_bytes());
}

fn write_f32_quad(dst: &mut [u8], values: [f32; 4]) {
    for (index, value) in values.iter().enumerate() {
        dst[index * 4..index * 4 + 4].copy_from_slice(&value.to_le_bytes());
    }
}

/// 64-bit FNV-1a over the final RGBA8 bytes.
///
/// This is the exact frame-hash pin shared with the guest:
/// `hash = 0xcbf29ce484222325`, then for every byte
/// `hash ^= byte; hash *= 0x100000001b3` (wrapping).
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Build the deterministic 8x8 gem texture: a tintable diamond with a
/// brighter core and a semi-transparent rim.
const fn build_gem_texture() -> [u8; (GEM_SIZE * GEM_SIZE * 4) as usize] {
    let mut data = [0u8; (GEM_SIZE * GEM_SIZE * 4) as usize];
    let mut y = 0usize;
    while y < GEM_SIZE as usize {
        let mut x = 0usize;
        while x < GEM_SIZE as usize {
            let dx = (x as i32) * 2 - 7;
            let dy = (y as i32) * 2 - 7;
            let ax = if dx < 0 { -dx } else { dx };
            let ay = if dy < 0 { -dy } else { dy };
            let distance = ax + ay;
            let index = (y * GEM_SIZE as usize + x) * 4;
            if distance <= 7 {
                let shade: u8 = match distance {
                    0 | 1 => 255,
                    2 | 3 => 235,
                    4 | 5 => 210,
                    _ => 180,
                };
                let alpha: u8 = if distance <= 5 { 255 } else { 200 };
                data[index] = shade;
                data[index + 1] = shade;
                data[index + 2] = 255;
                data[index + 3] = alpha;
            }
            x += 1;
        }
        y += 1;
    }
    data
}

/// The built-in gem texture (RGBA8, row-major, top-left origin).
pub const GEM_TEXTURE: [u8; (GEM_SIZE * GEM_SIZE * 4) as usize] = build_gem_texture();

#[cfg(test)]
mod tests {
    use super::*;
    use gpu_protocol::{write_reference_scene, Writer};

    fn device() -> GpuDevice {
        GpuDevice::new(128, 128).unwrap()
    }

    #[test]
    fn reference_scene_renders_and_hashes_deterministically() {
        let mut writer = Writer::<256>::new();
        write_reference_scene(&mut writer).unwrap();
        let mut fb = [0u8; 65_536];
        let mut device = device();
        let written = device.submit(writer.as_bytes(), &mut fb).unwrap();
        assert_eq!(written, 65_536);
        let first = fnv1a64(&fb);
        let stats = device.stats();
        assert_eq!(stats.submits, 1);
        assert_eq!(stats.frames, 1);
        assert_eq!(stats.draws, 6);

        let mut second_fb = [0u8; 65_536];
        device.submit(writer.as_bytes(), &mut second_fb).unwrap();
        assert_eq!(first, fnv1a64(&second_fb));
        assert_eq!(device.stats().submits, 2);
        assert_eq!(device.stats().frames, 2);
    }

    #[test]
    fn missing_present_leaves_framebuffer_untouched() {
        let mut writer = Writer::<64>::new();
        writer.clear([1, 2, 3, 255]).unwrap();
        let mut fb = [7u8; 65_536];
        let mut device = device();
        assert_eq!(
            device.submit(writer.as_bytes(), &mut fb),
            Err(GpuError::Invalid)
        );
        assert!(fb.iter().all(|byte| *byte == 7));
        assert_eq!(device.stats(), Stats::default());
    }

    #[test]
    fn out_of_bounds_rect_is_rejected_before_rendering() {
        let mut writer = Writer::<64>::new();
        writer.rect(100, 0, 40, 8, [1, 2, 3, 255]).unwrap();
        writer.present().unwrap();
        let mut fb = [0u8; 65_536];
        let mut device = device();
        assert_eq!(
            device.submit(writer.as_bytes(), &mut fb),
            Err(GpuError::Invalid)
        );
    }

    #[test]
    fn wrong_framebuffer_length_is_rejected() {
        let mut writer = Writer::<64>::new();
        writer.clear([1, 2, 3, 255]).unwrap();
        writer.present().unwrap();
        let mut fb = [0u8; 64];
        let mut device = device();
        assert_eq!(
            device.submit(writer.as_bytes(), &mut fb),
            Err(GpuError::Invalid)
        );
    }

    #[test]
    fn errno_mapping_matches_the_abi() {
        assert_eq!(GpuError::Invalid.errno(), -22);
        assert_eq!(GpuError::TooBig.errno(), -7);
        assert_eq!(GpuError::Io.errno(), -5);
    }

    #[test]
    fn fnv_hash_matches_known_vectors() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}
