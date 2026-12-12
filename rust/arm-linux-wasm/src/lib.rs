//! `arm-linux-wasm` — boot Linux 3.19 to a BusyBox shell in the browser.
//!
//! This is the wasm32 sibling of `arm-run --boot`, with the machine's PL011
//! UART wired straight into `lterm`'s VT100 parser. The JS page only copies
//! the three boot blobs into the staging buffer, schedules `linux_run` calls,
//! and blits the framebuffer.
//!
//! ```text
//! linux_asset_ptr()/linux_asset_cap()   staging buffer for one boot blob
//! linux_load(kind, len)                 kind 0=dtb 1=image 2=initramfs
//! linux_set_initramfs_base(addr)        initramfs load address (default 8 MiB)
//! linux_boot()                          apply the ARM Linux boot protocol
//! linux_run(max_steps) -> status        0 budget, 3 fault
//! linux_steps()/linux_pc()/linux_fault()
//! scratch_ptr()/scratch_cap()           JS <-> wasm byte staging
//! term_input(len)/term_paste(len)       keyboard bytes from scratch
//! term_render() -> changed              redraw dirty rows, 1 when blitted
//! term_blink(on)                        cursor blink phase
//! term_text(cap) -> len                 visible screen as UTF-8 in scratch
//! term_fb_ptr()/term_fb_width()/term_fb_height()
//! ```
//!
//! Time is the deterministic model from `arm-run`: `now_ns = steps * 1000`,
//! with devices and IRQs sampled every 64 instructions. Nothing here uses
//! `std`, a clock, threads, or filesystem access.

#![no_std]
#![allow(static_mut_refs)]

extern crate alloc;

use core::alloc::{GlobalAlloc, Layout};
use core::ptr::{addr_of, addr_of_mut};
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use arm_core::cpu::{Exception, SVC_MODE};
use arm_core::{Cpu, Trap};
use arm_devs::Machine;
use arm9p::HostFs;
use lterm::Terminal;

mod archive_fs;
mod demo_fs;

use archive_fs::ArchiveFs;
use demo_fs::DemoFs;

const ABI_VERSION: u32 = 1;

/// Guest RAM: matches the 64 MiB DTB and `arm-run`.
const RAM_SIZE: usize = 64 * 1024 * 1024;
/// Backing arena for the machine's 64 MiB RAM vector, device queues, and the
/// read-only demo 9P share.
const ARENA_SIZE: usize = 80 * 1024 * 1024;
/// One boot blob at a time (the 3.19 Image is ~6.3 MiB, 4.19 needs headroom).
const ASSET_CAP: usize = 16 * 1024 * 1024;
/// Shared staging for keyboard input and screen text.
const SCRATCH_CAP: usize = 64 * 1024;
/// Maximum `v9fs.bin` archive size.  The packed share is fetched by JS and
/// copied into `SHARE` before boot; raise both this and the packer limit if
/// the host share grows past it.
const SHARE_CAP: usize = 48 * 1024 * 1024;

const COLS: usize = 80;
const ROWS: usize = 24;
const SCROLLBACK: usize = 256;
const SCALE: usize = 2;
const FB_W: usize = COLS * 6 * SCALE;
const FB_H: usize = ROWS * 10 * SCALE;

const DTB_BASE: u32 = 0x0000_0100;
const IMAGE_BASE: u32 = 0x0000_8000;
/// Default initramfs load address for the 3.19 kernel. The JS can move it with
/// `linux_set_initramfs_base` (4.19 uses 0x0100_0000).
const INITRAMFS_BASE_DEFAULT: u32 = 0x0080_0000;
const MACHINE_ID: u32 = 2272;
const DTB_MAGIC: u32 = 0xd00d_feed;

const NS_PER_INSTRUCTION: u64 = 1000;
const POLL_STRIDE: u64 = 64;
const UNDEFINED_REPEAT_LIMIT: u32 = 4096;

const ASSET_DTB: u32 = 0;
const ASSET_IMAGE: u32 = 1;
const ASSET_INITRAMFS: u32 = 2;

const STATUS_BUDGET: i32 = 0;
const STATUS_FAULT: i32 = 3;

type Term = Terminal<COLS, ROWS, SCROLLBACK>;

#[repr(align(16))]
struct AllocArena(#[allow(dead_code)] [u8; ARENA_SIZE]);
static mut ALLOC_ARENA: AllocArena = AllocArena([0; ARENA_SIZE]);
static ALLOC_NEXT: AtomicUsize = AtomicUsize::new(0);

struct BumpAllocator;

unsafe impl GlobalAlloc for BumpAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let align = layout.align();
        let current = ALLOC_NEXT.load(Ordering::Relaxed);
        let start = match current.checked_add(align - 1) {
            Some(value) => value & !(align - 1),
            None => return core::ptr::null_mut(),
        };
        let end = match start.checked_add(layout.size()) {
            Some(value) if value <= ARENA_SIZE => value,
            _ => return core::ptr::null_mut(),
        };
        ALLOC_NEXT.store(end, Ordering::Relaxed);
        // SAFETY: `start..end` is inside the static arena and the arena base is
        // 16-byte aligned; wasm32 is single-threaded.
        unsafe { (addr_of_mut!(ALLOC_ARENA) as *mut u8).add(start) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        let base = addr_of_mut!(ALLOC_ARENA) as usize;
        let start = ptr as usize;
        let end = start.saturating_add(layout.size());
        if start >= base
            && end <= base + ARENA_SIZE
            && end == base + ALLOC_NEXT.load(Ordering::Relaxed)
        {
            ALLOC_NEXT.store(start - base, Ordering::Relaxed);
        }
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: BumpAllocator = BumpAllocator;

static mut ASSET: [u8; ASSET_CAP] = [0; ASSET_CAP];
static mut SHARE: [u8; SHARE_CAP] = [0; SHARE_CAP];
static SHARE_LEN: AtomicUsize = AtomicUsize::new(0);
static mut SCRATCH: [u8; SCRATCH_CAP] = [0; SCRATCH_CAP];
static mut FB: [u32; FB_W * FB_H] = [0; FB_W * FB_H];
static mut TERM: Term = Terminal::new();

static INITRAMFS_BASE: AtomicU32 = AtomicU32::new(INITRAMFS_BASE_DEFAULT);

static mut MACHINE: Option<Machine> = None;
static mut CPU: Cpu = Cpu::new();

static mut TOTAL_STEPS: u64 = 0;
static mut BOOTED: bool = false;
static mut FAULT: u32 = 0;
static mut DIRTY: bool = true;
static mut OUTPUT_SEQ: u32 = 0;

static mut LAST_UNDEFINED: (u32, u32) = (0, 0);
static mut UNDEFINED_REPEATS: u32 = 0;

/// UART tail, used to spot the BusyBox prompt across chunk boundaries.
static mut TAIL: [u8; 8] = [0; 8];
static mut TAIL_LEN: usize = 0;
/// The 3.19 init runs `stty -echo` so the native host terminal owns echo.
/// A browser canvas has no host echo, so once the shell is up we turn the
/// guest's own echo back on (which also restores tty line editing).
static mut ECHO_FIXED: bool = false;

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

// ---------------------------------------------------------------------------
// Static accessors.
// ---------------------------------------------------------------------------

fn host_fs() -> alloc::boxed::Box<dyn HostFs> {
    let len = SHARE_LEN.load(Ordering::Relaxed);
    if len > 0 {
        let data = unsafe { core::slice::from_raw_parts(addr_of!(SHARE) as *const u8, len) };
        match ArchiveFs::parse(data) {
            Ok(fs) => return alloc::boxed::Box::new(fs),
            Err(()) => {}
        }
    }
    alloc::boxed::Box::new(DemoFs::new())
}

#[inline]
fn machine() -> &'static mut Machine {
    unsafe {
        let slot = &mut *addr_of_mut!(MACHINE);
        if slot.is_none() {
            *slot = Some(Machine::with_9p(RAM_SIZE, host_fs(), b"armjs"));
        }
        match slot.as_mut() {
            Some(machine) => machine,
            None => loop {},
        }
    }
}

fn install_share() {
    unsafe {
        let slot = &mut *addr_of_mut!(MACHINE);
        match slot.as_mut() {
            Some(machine) => machine.install_9p(host_fs(), b"armjs"),
            None => *slot = Some(Machine::with_9p(RAM_SIZE, host_fs(), b"armjs")),
        }
    }
}

#[inline]
fn cpu() -> &'static mut Cpu {
    unsafe { &mut *addr_of_mut!(CPU) }
}

#[inline]
fn term() -> &'static mut Term {
    unsafe { &mut *addr_of_mut!(TERM) }
}

#[inline]
fn framebuffer() -> &'static mut [u32] {
    unsafe { core::slice::from_raw_parts_mut(addr_of_mut!(FB) as *mut u32, FB_W * FB_H) }
}

// ---------------------------------------------------------------------------
// Boot blobs.
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn linux_abi_version() -> u32 {
    ABI_VERSION
}

#[no_mangle]
pub extern "C" fn linux_asset_ptr() -> *mut u8 {
    addr_of_mut!(ASSET) as *mut u8
}

#[no_mangle]
pub extern "C" fn linux_asset_cap() -> u32 {
    ASSET_CAP as u32
}

#[no_mangle]
pub extern "C" fn linux_share_ptr() -> *mut u8 {
    addr_of_mut!(SHARE) as *mut u8
}

#[no_mangle]
pub extern "C" fn linux_share_cap() -> u32 {
    SHARE_CAP as u32
}

/// Record the number of bytes JS copied into `linux_share_ptr()`.  Must be
/// called before `linux_boot`; a zero length falls back to `DemoFs`.
#[no_mangle]
pub extern "C" fn linux_share_load(len: u32) -> i32 {
    let len = len as usize;
    if len > SHARE_CAP {
        return -1;
    }
    SHARE_LEN.store(len, Ordering::Relaxed);
    install_share();
    0
}

/// Set the guest physical address the initramfs is loaded at. Must be called
/// before `linux_load(2, ..)`/`linux_boot`. Returns 0 on success, -1 if the
/// address is not 4-byte aligned or would overlap the Image/DTB.
#[no_mangle]
pub extern "C" fn linux_set_initramfs_base(addr: u32) -> i32 {
    if addr < IMAGE_BASE + 0x0010_0000 || addr & 0x3 != 0 {
        return -1;
    }
    INITRAMFS_BASE.store(addr, Ordering::Relaxed);
    0
}

/// Copy `len` bytes from the staging buffer into guest RAM at the address the
/// blob kind requires. Returns 0 on success, or a negative error.
#[no_mangle]
pub extern "C" fn linux_load(kind: u32, len: u32) -> i32 {
    let len = len as usize;
    if len == 0 || len > ASSET_CAP {
        return -1;
    }
    let data = unsafe { core::slice::from_raw_parts(addr_of_mut!(ASSET) as *const u8, len) };

    let (base, expected) = match kind {
        ASSET_DTB => (DTB_BASE, true),
        ASSET_IMAGE => (IMAGE_BASE, false),
        ASSET_INITRAMFS => (INITRAMFS_BASE.load(Ordering::Relaxed), false),
        _ => return -1,
    };

    if expected {
        if len < 4 {
            return -2;
        }
        let magic = u32::from_be_bytes([data[0], data[1], data[2], data[3]]);
        if magic != DTB_MAGIC {
            return -2;
        }
    }

    if machine().load(base, data).is_err() {
        return -3;
    }
    0
}

/// Apply the ARM Linux boot protocol and reset the CPU.
#[no_mangle]
pub extern "C" fn linux_boot() -> i32 {
    let machine = machine();
    match machine.read_u32(DTB_BASE) {
        Ok(word) if word.swap_bytes() == DTB_MAGIC => {}
        _ => return -2,
    }

    unsafe {
        *term() = Terminal::new();
        TOTAL_STEPS = 0;
        FAULT = 0;
        BOOTED = true;
        DIRTY = true;
        OUTPUT_SEQ = 0;
        LAST_UNDEFINED = (0, 0);
        UNDEFINED_REPEATS = 0;
        TAIL = [0; 8];
        TAIL_LEN = 0;
        ECHO_FIXED = false;
    }

    let cpu = cpu();
    *cpu = Cpu::new();
    cpu.regs[0] = 0;
    cpu.regs[1] = MACHINE_ID;
    cpu.regs[2] = DTB_BASE;
    cpu.cpsr.mode = SVC_MODE;
    cpu.cpsr.i = true;
    cpu.cpsr.f = true;
    cpu.cpsr.t = false;
    cpu.vbar = 0;
    cpu.set_pc(IMAGE_BASE);
    0
}

// ---------------------------------------------------------------------------
// Run loop.
// ---------------------------------------------------------------------------

fn feed_host_input(machine: &mut Machine) {
    // Bounded per call; the RX ring holds at most 255 bytes anyway.
    for _ in 0..256 {
        match term().rx_pop() {
            Some(byte) => machine.push_uart_rx(&[byte]),
            None => break,
        }
    }
}

fn remember_tail(bytes: &[u8]) {
    let tail = unsafe { &mut *addr_of_mut!(TAIL) };
    let mut len = unsafe { *addr_of_mut!(TAIL_LEN) };
    for &byte in bytes {
        if len < tail.len() {
            tail[len] = byte;
            len += 1;
        } else {
            tail.copy_within(1.., 0);
            tail[tail.len() - 1] = byte;
        }
    }
    unsafe {
        *addr_of_mut!(TAIL_LEN) = len;
    }
}

fn tail_contains(needle: &[u8]) -> bool {
    let tail = unsafe { &*addr_of_mut!(TAIL) };
    let len = unsafe { *addr_of_mut!(TAIL_LEN) };
    if needle.len() > len {
        return false;
    }
    (0..=len - needle.len()).any(|offset| &tail[offset..offset + needle.len()] == needle)
}

/// Hand UART output to the terminal. Once the guest prompt shows up, enable
/// guest-side echo so the canvas shows what is being typed.
fn drain_uart(machine: &mut Machine) {
    let had_output = {
        let bytes = machine.take_uart_tx();
        if bytes.is_empty() {
            false
        } else {
            remember_tail(&bytes);
            term().write_bytes(&bytes);
            unsafe {
                DIRTY = true;
                OUTPUT_SEQ = OUTPUT_SEQ.wrapping_add(1);
            }
            true
        }
    };

    // Push after the TX vector has been dropped so the bump allocator can
    // rewind it; otherwise every chunk would leak its output buffer.
    if had_output && unsafe { !ECHO_FIXED } && tail_contains(b"~ #") {
        unsafe {
            ECHO_FIXED = true;
        }
        // Drop the first prompt line before the injected command runs, so the
        // shell's fresh prompt replaces it instead of stacking on the same row.
        term().write_bytes(b"\r\x1b[2K");
        machine.push_uart_rx(b"stty echo\r");
    }
}

#[no_mangle]
pub extern "C" fn linux_run(max_steps: u32) -> i32 {
    if unsafe { !BOOTED } {
        return STATUS_FAULT;
    }

    let cpu = cpu();
    let machine = machine();
    feed_host_input(machine);

    let mut total = unsafe { TOTAL_STEPS };
    let mut steps: u32 = 0;

    while steps < max_steps {
        if total % POLL_STRIDE == 0 {
            machine.poll(total.wrapping_mul(NS_PER_INSTRUCTION));
            if !cpu.cpsr.i && machine.irq_pending() {
                cpu.take_irq();
            }
        }

        match cpu.step(machine) {
            Ok(_) => {
                steps += 1;
                total += 1;
            }
            Err(Trap::Syscall(_)) => {
                cpu.take_exception(Exception::Svc);
                steps += 1;
                total += 1;
            }
            Err(Trap::Coprocessor {
                coproc: 14,
                read,
                rd,
                ..
            }) => {
                // No ARM debug unit: a zero-valued, write-ignoring CP14.
                if read && rd != 15 {
                    cpu.regs[rd as usize] = 0;
                }
                cpu.resume_at(cpu.pc().wrapping_add(4));
                steps += 1;
                total += 1;
            }
            Err(Trap::Coprocessor { coproc, .. }) if coproc != 15 => {
                // VFP/FPA/NEON belong to the guest's undefined-instruction
                // handler (NWFPE on this kernel).
                cpu.take_exception(Exception::Undefined);
                steps += 1;
                total += 1;
            }
            Err(trap @ (Trap::Undefined | Trap::DataAbort | Trap::PrefetchAbort | Trap::Unaligned)) => {
                if trap == Trap::Undefined {
                    let pc = cpu.pc();
                    let inst = machine.read_u32(pc).unwrap_or(0);
                    let last = unsafe { *addr_of_mut!(LAST_UNDEFINED) };
                    let mut repeats = unsafe { *addr_of_mut!(UNDEFINED_REPEATS) };
                    if last == (pc, inst) {
                        repeats += 1;
                    } else {
                        unsafe {
                            *addr_of_mut!(LAST_UNDEFINED) = (pc, inst);
                        }
                        repeats = 1;
                    }
                    unsafe {
                        *addr_of_mut!(UNDEFINED_REPEATS) = repeats;
                    }
                    if repeats > UNDEFINED_REPEAT_LIMIT {
                        unsafe {
                            TOTAL_STEPS = total;
                            FAULT = 2;
                        }
                        drain_uart(machine);
                        return STATUS_FAULT;
                    }
                }
                cpu.deliver_trap(trap);
                steps += 1;
                total += 1;
            }
            Err(trap) => {
                unsafe {
                    TOTAL_STEPS = total;
                    FAULT = trap_code(trap);
                }
                drain_uart(machine);
                return STATUS_FAULT;
            }
        }
    }

    unsafe {
        TOTAL_STEPS = total;
    }
    drain_uart(machine);
    STATUS_BUDGET
}

fn trap_code(trap: Trap) -> u32 {
    match trap {
        Trap::Undefined => 1,
        Trap::PrefetchAbort => 3,
        Trap::DataAbort => 4,
        Trap::Breakpoint => 5,
        Trap::Unaligned => 6,
        Trap::Coprocessor { .. } => 7,
        Trap::Syscall(_) => 8,
    }
}

#[no_mangle]
pub extern "C" fn linux_steps() -> f64 {
    unsafe { TOTAL_STEPS as f64 }
}

/// Increments whenever new guest UART bytes reach the terminal.
#[no_mangle]
pub extern "C" fn linux_output_seq() -> u32 {
    unsafe { OUTPUT_SEQ }
}

#[no_mangle]
pub extern "C" fn linux_pc() -> u32 {
    cpu().pc()
}

#[no_mangle]
pub extern "C" fn linux_fault() -> u32 {
    unsafe { FAULT }
}

// ---------------------------------------------------------------------------
// Terminal ABI.
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn scratch_ptr() -> *mut u8 {
    addr_of_mut!(SCRATCH) as *mut u8
}

#[no_mangle]
pub extern "C" fn scratch_cap() -> u32 {
    SCRATCH_CAP as u32
}

/// Queue `len` bytes from the scratch buffer as guest keyboard input.
#[no_mangle]
pub extern "C" fn term_input(len: u32) {
    let len = (len as usize).min(SCRATCH_CAP);
    let bytes = unsafe { core::slice::from_raw_parts(rebased_scratch(), len) };
    term().rx_push_bytes(bytes);
}

/// Queue `len` bytes from the scratch buffer as a bracketed paste.
#[no_mangle]
pub extern "C" fn term_paste(len: u32) {
    let len = (len as usize).min(SCRATCH_CAP);
    let bytes = unsafe { core::slice::from_raw_parts(rebased_scratch(), len) };
    term().paste_bytes(bytes);
}

#[inline]
fn rebased_scratch() -> *const u8 {
    addr_of_mut!(SCRATCH) as *const u8
}

#[no_mangle]
pub extern "C" fn term_blink(on: u32) {
    term().set_blink(on != 0);
    unsafe {
        DIRTY = true;
    }
}

/// Redraw dirty rows. Returns 1 when the framebuffer changed.
#[no_mangle]
pub extern "C" fn term_render() -> u32 {
    let dirty = unsafe { DIRTY };
    if !dirty {
        return 0;
    }
    let t = term();
    let stride = t.cols() * 6 * SCALE;
    t.render_rgba8888(framebuffer(), stride, SCALE);
    unsafe {
        DIRTY = false;
    }
    1
}

/// Copy the visible screen into the scratch buffer as UTF-8. Returns the byte
/// length written.
#[no_mangle]
pub extern "C" fn term_text(cap: u32) -> u32 {
    let cap = (cap as usize).min(SCRATCH_CAP);
    if cap == 0 {
        return 0;
    }
    let t = term();
    let cols = t.cols();
    let rows = t.rows();
    let out = unsafe { core::slice::from_raw_parts_mut(rebased_scratch() as *mut u8, cap) };
    t.copy_range(0, 0, cols.saturating_sub(1), rows.saturating_sub(1), out) as u32
}

#[no_mangle]
pub extern "C" fn term_take_bel() -> u32 {
    if term().take_bel() {
        1
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn term_fb_ptr() -> *const u32 {
    addr_of_mut!(FB) as *const u32
}

#[no_mangle]
pub extern "C" fn term_fb_width() -> u32 {
    (term().cols() * 6 * SCALE) as u32
}

#[no_mangle]
pub extern "C" fn term_fb_height() -> u32 {
    (term().rows() * 10 * SCALE) as u32
}
