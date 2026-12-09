//! Frozen command protocol for the arm-rs GPU appliance (`SYS_GPU_SUBMIT`).
//!
//! This crate is the single source of truth for the syscall number, the ABI
//! caps, the command opcodes, the fixed-capacity guest writer and the host
//! pull parser. It is `#![no_std]` with no allocator and no external
//! dependencies, so both the freestanding guest and the host device can use
//! it.
//!
//! All command words are little-endian `u32`. A submit is one frame: one or
//! more draw commands followed by exactly one [`OP_PRESENT`].

#![no_std]
#![forbid(unsafe_code)]

/// `r7` value for the GPU submit hypercall.
pub const SYS_GPU_SUBMIT: u32 = 400;

/// Linux-style errno values returned in `r0` (negated) on failure.
pub mod errno {
    /// A guest buffer range was not mapped in flat RAM.
    pub const EFAULT: i32 = 14;
    /// The renderer failed after the request was accepted.
    pub const EIO: i32 = 5;
    /// A length, dimension, encoding, rectangle or PRESENT rule was invalid.
    pub const EINVAL: i32 = 22;
    /// A command length, framebuffer length or dimension exceeded its cap.
    pub const E2BIG: i32 = 7;
    /// The host has no GPU device attached.
    pub const ENOSYS: i32 = 38;
}

/// Minimum accepted command stream length in bytes.
pub const MIN_CMD_BYTES: usize = 4;
/// Maximum accepted command stream length in bytes (16 KiB).
pub const MAX_CMD_BYTES: usize = 16 * 1024;
/// Minimum framebuffer width or height in pixels.
pub const MIN_DIMENSION: u32 = 1;
/// Maximum framebuffer width or height in pixels.
pub const MAX_DIMENSION: u32 = 256;
/// Maximum accepted RGBA8 framebuffer length in bytes.
pub const MAX_FB_BYTES: usize = MAX_DIMENSION as usize * MAX_DIMENSION as usize * 4;

/// `CLEAR` opcode followed by `r, g, b, a` words.
pub const OP_CLEAR: u32 = 1;
/// `RECT` opcode followed by `x, y, w, h, r, g, b, a` words.
pub const OP_RECT: u32 = 2;
/// `ALPHA_RECT` opcode, same shape as [`OP_RECT`].
pub const OP_ALPHA_RECT: u32 = 3;
/// `SPRITE` opcode followed by `x, y, w, h, tr, tg, tb, ta` words.
pub const OP_SPRITE: u32 = 4;
/// `PRESENT` opcode. It must be the last word and appear exactly once.
pub const OP_PRESENT: u32 = 5;

/// `CLEAR` length in words.
pub const CLEAR_WORDS: usize = 5;
/// `RECT`, `ALPHA_RECT` and `SPRITE` length in words.
pub const DRAW_WORDS: usize = 9;
/// `PRESENT` length in words.
pub const PRESENT_WORDS: usize = 1;

/// Required RGBA8 framebuffer length for `width * height`, or `None` on
/// overflow.
pub fn framebuffer_bytes(width: u32, height: u32) -> Option<usize> {
    (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
}

/// The two failure classes shared by the ABI caps and the command parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestError {
    /// A cap (command bytes, framebuffer bytes, width or height) was exceeded.
    TooBig,
    /// A length shape, dimension, framebuffer length or encoding was invalid.
    Invalid,
}

impl RequestError {
    /// Negative errno suitable for `r0`.
    pub fn errno(self) -> i32 {
        match self {
            RequestError::TooBig => -errno::E2BIG,
            RequestError::Invalid => -errno::EINVAL,
        }
    }
}

impl core::fmt::Display for RequestError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            RequestError::TooBig => f.write_str("request exceeds an ABI cap"),
            RequestError::Invalid => f.write_str("invalid request shape"),
        }
    }
}

/// Validate the six-argument syscall shape in the frozen order:
/// caps, length shape, dimensions, framebuffer length match.
///
/// Guest pointer ranges are deliberately not part of this function; the host
/// checks them against flat RAM before parsing or rendering.
pub fn validate_request(
    cmd_len: usize,
    fb_len: usize,
    width: u32,
    height: u32,
) -> Result<(), RequestError> {
    if cmd_len > MAX_CMD_BYTES
        || fb_len > MAX_FB_BYTES
        || width > MAX_DIMENSION
        || height > MAX_DIMENSION
    {
        return Err(RequestError::TooBig);
    }
    if cmd_len < MIN_CMD_BYTES || !cmd_len.is_multiple_of(4) {
        return Err(RequestError::Invalid);
    }
    if width < MIN_DIMENSION || height < MIN_DIMENSION {
        return Err(RequestError::Invalid);
    }
    match framebuffer_bytes(width, height) {
        Some(expected) if expected == fb_len => Ok(()),
        _ => Err(RequestError::Invalid),
    }
}

/// Writer failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriterError {
    /// The fixed-capacity buffer cannot hold another word.
    Full { capacity: usize },
}

impl core::fmt::Display for WriterError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            WriterError::Full { capacity } => {
                write!(f, "command writer is full ({capacity} bytes)")
            }
        }
    }
}

/// Fixed-capacity little-endian command writer for the guest.
///
/// Typical guest use is `Writer::<{ MAX_CMD_BYTES }>::new()` or a smaller
/// buffer sized for the demo. The writer never allocates and never panics on
/// capacity exhaustion; every command push returns [`WriterError`].
#[derive(Debug, Clone)]
pub struct Writer<const N: usize> {
    data: [u8; N],
    len: usize,
}

impl<const N: usize> Default for Writer<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Writer<N> {
    /// Create an empty writer.
    pub const fn new() -> Self {
        Self {
            data: [0u8; N],
            len: 0,
        }
    }

    /// Discard all bytes.
    pub fn reset(&mut self) {
        self.len = 0;
    }

    /// Number of bytes written.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether no bytes have been written.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// View the encoded command stream.
    pub fn as_bytes(&self) -> &[u8] {
        &self.data[..self.len]
    }

    fn push_word(&mut self, word: u32) -> Result<(), WriterError> {
        let end = self.len + 4;
        if end > N {
            return Err(WriterError::Full { capacity: N });
        }
        self.data[self.len..end].copy_from_slice(&word.to_le_bytes());
        self.len = end;
        Ok(())
    }

    fn push_color(&mut self, color: [u8; 4]) -> Result<(), WriterError> {
        for channel in color {
            self.push_word(channel as u32)?;
        }
        Ok(())
    }

    /// Append `op, r, g, b, a`.
    pub fn clear(&mut self, color: [u8; 4]) -> Result<(), WriterError> {
        self.push_word(OP_CLEAR)?;
        self.push_color(color)
    }

    /// Append a solid `RECT` (no blending).
    pub fn rect(
        &mut self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        color: [u8; 4],
    ) -> Result<(), WriterError> {
        self.push_word(OP_RECT)?;
        self.push_rect_body(x, y, w, h, color)
    }

    /// Append an alpha-blended `ALPHA_RECT`.
    pub fn alpha_rect(
        &mut self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        color: [u8; 4],
    ) -> Result<(), WriterError> {
        self.push_word(OP_ALPHA_RECT)?;
        self.push_rect_body(x, y, w, h, color)
    }

    /// Append a tinted, alpha-blended `SPRITE` using the device's built-in
    /// 8x8 gem texture.
    pub fn sprite(
        &mut self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        tint: [u8; 4],
    ) -> Result<(), WriterError> {
        self.push_word(OP_SPRITE)?;
        self.push_rect_body(x, y, w, h, tint)
    }

    fn push_rect_body(
        &mut self,
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        color: [u8; 4],
    ) -> Result<(), WriterError> {
        self.push_word(x)?;
        self.push_word(y)?;
        self.push_word(w)?;
        self.push_word(h)?;
        self.push_color(color)
    }

    /// Append the terminating `PRESENT`.
    pub fn present(&mut self) -> Result<(), WriterError> {
        self.push_word(OP_PRESENT)
    }
}

/// Append the frozen 128x128 reference scene used by the GPU appliance demo.
///
/// This helper keeps the host self-test and the guest demo byte-identical so
/// the pinned frame hash cannot drift between the two implementations.
pub fn write_reference_scene<const N: usize>(writer: &mut Writer<N>) -> Result<(), WriterError> {
    writer.clear([8, 10, 18, 255])?;
    writer.rect(0, 0, 128, 16, [24, 120, 128, 255])?;
    writer.rect(8, 24, 52, 88, [32, 40, 56, 255])?;
    writer.rect(68, 24, 52, 88, [32, 40, 56, 255])?;
    writer.alpha_rect(16, 36, 36, 36, [220, 40, 180, 128])?;
    writer.sprite(48, 48, 32, 32, [255, 220, 120, 255])?;
    writer.rect(8, 104, 112, 8, [80, 90, 110, 255])?;
    writer.present()
}

/// Decoded command. Coordinates are pixels with a top-left origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Fill the whole framebuffer with `color`.
    Clear { color: [u8; 4] },
    /// Solid rectangle; alpha is stored but not blended.
    Rect {
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        color: [u8; 4],
    },
    /// Standard source-alpha / one-minus-source-alpha rectangle.
    AlphaRect {
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        color: [u8; 4],
    },
    /// Built-in gem sprite, nearest-scaled and alpha-blended with `tint`.
    Sprite {
        x: u32,
        y: u32,
        w: u32,
        h: u32,
        tint: [u8; 4],
    },
    /// End of frame. Must be last and exactly once.
    Present,
}

/// Precise pull-parser failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// The stream length is not a multiple of four bytes.
    LengthNotMultipleOfFour { len: usize },
    /// A command ended before its fixed word count was read.
    Truncated {
        offset: usize,
        needed: usize,
        remaining: usize,
    },
    /// The opcode word is not one of the five frozen values.
    UnknownOpcode { offset: usize, opcode: u32 },
    /// A colour or tint channel was outside 0..=255.
    BadColor { offset: usize, value: u32 },
    /// A rectangle or sprite had `w == 0` or `h == 0`.
    BadRect { offset: usize },
    /// A second `PRESENT` appeared.
    DuplicatePresent { offset: usize },
    /// A word appeared after `PRESENT`.
    TrailingAfterPresent { offset: usize, word: u32 },
    /// The stream ended without `PRESENT`.
    MissingPresent,
}

impl ParseError {
    /// Negative errno suitable for `r0`; every parser failure is `EINVAL`.
    pub fn errno(self) -> i32 {
        -errno::EINVAL
    }
}

impl core::fmt::Display for ParseError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ParseError::LengthNotMultipleOfFour { len } => {
                write!(f, "command length {len} is not a multiple of four")
            }
            ParseError::Truncated {
                offset,
                needed,
                remaining,
            } => write!(
                f,
                "truncated command at byte {offset}: needed {needed}, remaining {remaining}"
            ),
            ParseError::UnknownOpcode { offset, opcode } => {
                write!(f, "unknown opcode {opcode} at byte {offset}")
            }
            ParseError::BadColor { offset, value } => {
                write!(f, "colour channel {value} at byte {offset} exceeds 255")
            }
            ParseError::BadRect { offset } => {
                write!(f, "rectangle at byte {offset} has zero width or height")
            }
            ParseError::DuplicatePresent { offset } => {
                write!(f, "duplicate PRESENT at byte {offset}")
            }
            ParseError::TrailingAfterPresent { offset, word } => {
                write!(f, "word {word:#010x} after PRESENT at byte {offset}")
            }
            ParseError::MissingPresent => f.write_str("command stream has no PRESENT"),
        }
    }
}

/// Fixed-word pull parser over a little-endian command stream.
pub struct Parser<'a> {
    bytes: &'a [u8],
    offset: usize,
    seen_present: bool,
}

impl<'a> Parser<'a> {
    /// Create a parser. Only the byte-length shape is checked here; command
    /// errors surface through [`Parser::next_command`].
    pub fn new(bytes: &'a [u8]) -> Result<Self, ParseError> {
        if !bytes.len().is_multiple_of(4) {
            return Err(ParseError::LengthNotMultipleOfFour { len: bytes.len() });
        }
        Ok(Self {
            bytes,
            offset: 0,
            seen_present: false,
        })
    }

    /// Byte offset of the next unread word.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// Whether a `PRESENT` command has been yielded.
    pub fn seen_present(&self) -> bool {
        self.seen_present
    }

    fn read_word(&mut self) -> Result<u32, ParseError> {
        let offset = self.offset;
        if offset + 4 > self.bytes.len() {
            return Err(ParseError::Truncated {
                offset,
                needed: 4,
                remaining: self.bytes.len().saturating_sub(offset),
            });
        }
        let word = u32::from_le_bytes([
            self.bytes[offset],
            self.bytes[offset + 1],
            self.bytes[offset + 2],
            self.bytes[offset + 3],
        ]);
        self.offset = offset + 4;
        Ok(word)
    }

    fn read_color(&mut self) -> Result<[u8; 4], ParseError> {
        let mut color = [0u8; 4];
        for slot in &mut color {
            let offset = self.offset;
            let value = self.read_word()?;
            if value > u8::MAX as u32 {
                return Err(ParseError::BadColor { offset, value });
            }
            *slot = value as u8;
        }
        Ok(color)
    }

    /// Yield the next command, `None` at the end of the stream.
    ///
    /// Once a `PRESENT` has been yielded, any further word is a
    /// [`ParseError::DuplicatePresent`] or [`ParseError::TrailingAfterPresent`].
    pub fn next_command(&mut self) -> Result<Option<Command>, ParseError> {
        if self.offset == self.bytes.len() {
            return Ok(None);
        }
        if self.seen_present {
            let offset = self.offset;
            let word = self.read_word()?;
            if word == OP_PRESENT {
                return Err(ParseError::DuplicatePresent { offset });
            }
            return Err(ParseError::TrailingAfterPresent { offset, word });
        }
        let offset = self.offset;
        let opcode = self.read_word()?;
        let command = match opcode {
            OP_CLEAR => Command::Clear {
                color: self.read_color()?,
            },
            OP_RECT | OP_ALPHA_RECT | OP_SPRITE => {
                let x = self.read_word()?;
                let y = self.read_word()?;
                let w = self.read_word()?;
                let h = self.read_word()?;
                if w == 0 || h == 0 {
                    return Err(ParseError::BadRect { offset });
                }
                let color = self.read_color()?;
                match opcode {
                    OP_RECT => Command::Rect { x, y, w, h, color },
                    OP_ALPHA_RECT => Command::AlphaRect { x, y, w, h, color },
                    _ => Command::Sprite {
                        x,
                        y,
                        w,
                        h,
                        tint: color,
                    },
                }
            }
            OP_PRESENT => {
                self.seen_present = true;
                Command::Present
            }
            _ => return Err(ParseError::UnknownOpcode { offset, opcode }),
        };
        Ok(Some(command))
    }

    /// Confirm that the stream ended with exactly one `PRESENT`.
    pub fn finish(&self) -> Result<(), ParseError> {
        if self.seen_present {
            Ok(())
        } else {
            Err(ParseError::MissingPresent)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene<const N: usize>() -> Writer<N> {
        let mut w = Writer::<N>::new();
        w.clear([1, 2, 3, 255]).unwrap();
        w.rect(0, 0, 8, 8, [10, 20, 30, 255]).unwrap();
        w.alpha_rect(1, 1, 4, 4, [40, 50, 60, 128]).unwrap();
        w.sprite(2, 2, 6, 6, [255, 220, 120, 255]).unwrap();
        w.present().unwrap();
        w
    }

    #[test]
    fn writer_round_trips_all_commands() {
        let writer = scene::<256>();
        let mut parser = Parser::new(writer.as_bytes()).unwrap();
        assert_eq!(
            parser.next_command().unwrap(),
            Some(Command::Clear {
                color: [1, 2, 3, 255]
            })
        );
        assert_eq!(
            parser.next_command().unwrap(),
            Some(Command::Rect {
                x: 0,
                y: 0,
                w: 8,
                h: 8,
                color: [10, 20, 30, 255]
            })
        );
        assert_eq!(
            parser.next_command().unwrap(),
            Some(Command::AlphaRect {
                x: 1,
                y: 1,
                w: 4,
                h: 4,
                color: [40, 50, 60, 128]
            })
        );
        assert_eq!(
            parser.next_command().unwrap(),
            Some(Command::Sprite {
                x: 2,
                y: 2,
                w: 6,
                h: 6,
                tint: [255, 220, 120, 255]
            })
        );
        assert_eq!(parser.next_command().unwrap(), Some(Command::Present));
        assert_eq!(parser.next_command().unwrap(), None);
        parser.finish().unwrap();
        assert_eq!(writer.len(), 5 * 4 + 9 * 4 * 3 + 4);
    }

    #[test]
    fn caps_accept_the_frozen_boundaries() {
        assert_eq!(validate_request(4, 4, 1, 1), Ok(()));
        assert_eq!(
            validate_request(MAX_CMD_BYTES, MAX_FB_BYTES, MAX_DIMENSION, MAX_DIMENSION),
            Ok(())
        );
        assert_eq!(framebuffer_bytes(128, 128), Some(65_536));
    }

    #[test]
    fn caps_reject_oversized_values_as_e2big() {
        assert_eq!(
            validate_request(MAX_CMD_BYTES + 4, 4, 1, 1),
            Err(RequestError::TooBig)
        );
        assert_eq!(
            validate_request(4, MAX_FB_BYTES + 4, 1, 1),
            Err(RequestError::TooBig)
        );
        assert_eq!(validate_request(4, 4, 257, 1), Err(RequestError::TooBig));
        assert_eq!(validate_request(4, 4, 1, 257), Err(RequestError::TooBig));
        assert_eq!(RequestError::TooBig.errno(), -7);
    }

    #[test]
    fn caps_reject_bad_shapes_as_einval() {
        assert_eq!(validate_request(0, 4, 1, 1), Err(RequestError::Invalid));
        assert_eq!(validate_request(5, 4, 1, 1), Err(RequestError::Invalid));
        assert_eq!(validate_request(4, 4, 0, 1), Err(RequestError::Invalid));
        assert_eq!(validate_request(4, 4, 1, 0), Err(RequestError::Invalid));
        assert_eq!(validate_request(4, 8, 1, 1), Err(RequestError::Invalid));
        assert_eq!(validate_request(4, 3, 1, 1), Err(RequestError::Invalid));
        assert_eq!(RequestError::Invalid.errno(), -22);
    }

    #[test]
    fn missing_present_is_an_error() {
        let mut writer = Writer::<64>::new();
        writer.clear([0, 0, 0, 0]).unwrap();
        let mut parser = Parser::new(writer.as_bytes()).unwrap();
        while parser.next_command().unwrap().is_some() {}
        assert_eq!(parser.finish(), Err(ParseError::MissingPresent));
    }

    #[test]
    fn duplicate_present_is_an_error() {
        let mut writer = Writer::<8>::new();
        writer.present().unwrap();
        writer.present().unwrap();
        let mut parser = Parser::new(writer.as_bytes()).unwrap();
        assert_eq!(parser.next_command().unwrap(), Some(Command::Present));
        assert_eq!(
            parser.next_command(),
            Err(ParseError::DuplicatePresent { offset: 4 })
        );
    }

    #[test]
    fn trailing_word_after_present_is_an_error() {
        let mut writer = Writer::<8>::new();
        writer.present().unwrap();
        writer.push_word(OP_CLEAR).unwrap();
        let mut parser = Parser::new(writer.as_bytes()).unwrap();
        assert_eq!(parser.next_command().unwrap(), Some(Command::Present));
        assert_eq!(
            parser.next_command(),
            Err(ParseError::TrailingAfterPresent {
                offset: 4,
                word: OP_CLEAR
            })
        );
    }

    #[test]
    fn zero_sized_rect_is_rejected() {
        let mut writer = Writer::<64>::new();
        writer.rect(0, 0, 0, 4, [1, 2, 3, 4]).unwrap();
        let mut parser = Parser::new(writer.as_bytes()).unwrap();
        assert_eq!(
            parser.next_command(),
            Err(ParseError::BadRect { offset: 0 })
        );
    }

    #[test]
    fn oversized_color_is_rejected() {
        let words = [OP_CLEAR, 1, 2, 3, 256];
        let mut bytes = [0u8; 20];
        for (i, word) in words.iter().enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        let mut parser = Parser::new(&bytes).unwrap();
        assert_eq!(
            parser.next_command(),
            Err(ParseError::BadColor {
                offset: 16,
                value: 256
            })
        );
    }

    #[test]
    fn truncated_command_is_rejected() {
        let words = [OP_CLEAR, 1, 2];
        let mut bytes = [0u8; 12];
        for (i, word) in words.iter().enumerate() {
            bytes[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        let mut parser = Parser::new(&bytes).unwrap();
        assert_eq!(
            parser.next_command(),
            Err(ParseError::Truncated {
                offset: 12,
                needed: 4,
                remaining: 0
            })
        );
    }

    #[test]
    fn unaligned_stream_is_rejected() {
        let bytes = [0u8; 5];
        assert_eq!(
            Parser::new(&bytes).err(),
            Some(ParseError::LengthNotMultipleOfFour { len: 5 })
        );
    }

    #[test]
    fn unknown_opcode_is_rejected() {
        let bytes = 99u32.to_le_bytes();
        let mut parser = Parser::new(&bytes).unwrap();
        assert_eq!(
            parser.next_command(),
            Err(ParseError::UnknownOpcode {
                offset: 0,
                opcode: 99
            })
        );
    }

    #[test]
    fn writer_reports_capacity_without_panicking() {
        let mut writer = Writer::<4>::new();
        writer.present().unwrap();
        assert_eq!(writer.present(), Err(WriterError::Full { capacity: 4 }));
    }
}
