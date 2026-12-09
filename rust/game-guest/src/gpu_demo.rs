//! Guest-side GPU appliance demo.
//!
//! One 128x128 RGBA8 frame is submitted through `SYS_GPU_SUBMIT` (the C
//! `guest_gpu_submit` shim). On success the demo prints a 32x16 ANSI truecolor
//! preview and the pinned FNV-1a 64 hash of the returned framebuffer.

use gpu_protocol::{write_reference_scene, Writer, MAX_CMD_BYTES};
use umpire_core::Fnv1a64;

use crate::{print, print_frame, read_line, write_text, LINE_CAP};

const WIDTH: usize = 128;
const HEIGHT: usize = 128;
const FB_BYTES: usize = WIDTH * HEIGHT * 4;
const CMD_CAP: usize = MAX_CMD_BYTES;
const PREVIEW_COLS: usize = 32;
const PREVIEW_ROWS: usize = 16;
const EXPECTED_FB_BYTES: i32 = FB_BYTES as i32;
const ENOSYS_RETURN: i32 = -38;

// The ABI wants a writable destination and a stable, 4-byte-aligned command
// stream. Both live in BSS; the total added static memory is 80 KiB.
#[repr(align(4))]
struct Framebuffer([u8; FB_BYTES]);

#[repr(align(4))]
struct CommandBuffer([u8; CMD_CAP]);

static mut FB: Framebuffer = Framebuffer([0u8; FB_BYTES]);
static mut CMD: CommandBuffer = CommandBuffer([0u8; CMD_CAP]);

extern "C" {
    fn guest_gpu_submit(
        cmd_ptr: u32,
        cmd_len: u32,
        fb_ptr: u32,
        fb_len: u32,
        width: u32,
        height: u32,
    ) -> i32;
}

/// Run the reference scene, print the preview/hash, and wait for Enter.
pub(crate) fn run_gpu_demo() {
    print_frame("GPU demo — 128×128 reference frame");

    // The frozen reference scene is 60 words today. A small stack writer keeps
    // the 16 KiB CMD buffer out of the stack frame while still using the shared
    // protocol source of truth.
    let mut writer = Writer::<256>::new();
    if write_reference_scene(&mut writer).is_err() {
        write_text("\nGPU demo error: command buffer full\n");
        wait_for_enter();
        return;
    }
    let cmd_len = writer.len();
    if cmd_len > CMD_CAP {
        write_text("\nGPU demo error: command buffer exceeds the ABI cap\n");
        wait_for_enter();
        return;
    }

    // SAFETY: single-threaded guest; these pointers are only used to fill and
    // submit the two dedicated static buffers.
    let (cmd_ptr, fb_ptr) = unsafe {
        (
            core::ptr::addr_of_mut!(CMD.0).cast::<u8>() as u32,
            core::ptr::addr_of_mut!(FB.0).cast::<u8>() as u32,
        )
    };
    // SAFETY: CMD is a distinct static buffer, the writer's bytes live on the
    // stack, and cmd_len is bounded by CMD_CAP. Single-threaded guest.
    unsafe {
        core::ptr::copy_nonoverlapping(writer.as_bytes().as_ptr(), cmd_ptr as *mut u8, cmd_len);
    }

    let ret = unsafe {
        guest_gpu_submit(
            cmd_ptr,
            cmd_len as u32,
            fb_ptr,
            FB_BYTES as u32,
            WIDTH as u32,
            HEIGHT as u32,
        )
    };

    match ret {
        EXPECTED_FB_BYTES => {
            // SAFETY: the hypercall has returned successfully and wrote exactly
            // FB_BYTES into the static framebuffer.
            let fb = unsafe { core::slice::from_raw_parts(fb_ptr as *const u8, FB_BYTES) };
            print_preview(fb);

            let mut hash = Fnv1a64::new();
            hash.write(fb);
            print(format_args!(
                "GPU bytes={} frame hash 0x{:016x}\n",
                FB_BYTES,
                hash.finish()
            ));
            write_text("GPU OK\n");
        }
        // The browser machine returns ENOSYS until B28d; treat a syscall that
        // is stubbed to return zero as unavailable too instead of dereferencing
        // an untouched framebuffer.
        ENOSYS_RETURN | 0 => write_text("\nGPU unavailable (ENOSYS)\n"),
        errno if errno < 0 => print(format_args!("\nGPU error (errno {})\n", errno)),
        other => print(format_args!("\nGPU error (unexpected return {})\n", other)),
    }

    wait_for_enter();
}

fn wait_for_enter() {
    write_text("\nPress Enter to return\n> ");
    let mut line = [0u8; LINE_CAP + 1];
    let _ = read_line(&mut line);
}

fn print_preview(fb: &[u8]) {
    write_text("\n");
    for row in 0..PREVIEW_ROWS {
        // Each preview cell covers 4x8 framebuffer pixels; sample the centre.
        let y = row * (HEIGHT / PREVIEW_ROWS) + (HEIGHT / PREVIEW_ROWS) / 2;
        for col in 0..PREVIEW_COLS {
            let x = col * (WIDTH / PREVIEW_COLS) + (WIDTH / PREVIEW_COLS) / 2;
            let index = (y * WIDTH + x) * 4;
            print(format_args!(
                "\x1b[48;2;{};{};{}m  ",
                fb[index],
                fb[index + 1],
                fb[index + 2]
            ));
        }
        write_text("\x1b[0m\n");
    }
}
