//! `arm-wasm` — the browser machine for the Rust A32 core.
//!
//! This is the wasm32 equivalent of `arm-run --baremetal`: flat RAM, an ELF32
//! `ET_EXEC` loader, and the `read`/`write`/`exit_group` syscall shim the
//! freestanding UMPIRE clients use. It runs the real ARM guest; the JS
//! hypervisor only moves bytes and schedules `run` calls.
//!
//! The ABI is deliberately small and static-buffered (no allocator, no
//! wasm-bindgen):
//!
//! ```text
//! arm_elf_ptr()/arm_elf_cap()      staging buffer for the ELF asset
//! arm_load(len)                     load ELF from the staging buffer
//! arm_run(max_steps) -> status     0 budget, 1 need input, 2 exited,
//!                                  3 fault, 4 drain output
//! arm_out_ptr()/arm_out_len()      guest stdout since the last clear
//! arm_out_clear()
//! arm_in_ptr()/arm_in_cap()        line input staging
//! arm_in_push(len)/arm_in_clear()
//! arm_pc()/arm_exit_code()/arm_fault()/arm_loaded()
//! arm_gpu_available()              1 when syscall 400 is serviced
//! arm_gpu_fb_ptr()/arm_gpu_fb_len()/arm_gpu_fb_width()/arm_gpu_fb_height()
//! arm_gpu_present_seq()/arm_gpu_fnv1a64()
//! ```
//!
//! `read` with no queued input returns `NeedInput` with the PC still on the
//! `SVC`; the host prompts, queues bytes, and calls `arm_run` again. A write
//! that would overflow the output buffer returns `DrainOutput` before the
//! syscall is serviced, so the host can drain and retry without losing bytes.

#![no_std]

extern crate alloc;

use core::alloc::{GlobalAlloc, Layout};
use core::ptr::addr_of_mut;
use core::sync::atomic::{AtomicUsize, Ordering};

use arm_core::{Bus, Cpu, Trap};
use ldlt_gpu_device::{fnv1a64, GpuDevice};
use ldlt_gpu_protocol::{errno, validate_request, MAX_FB_BYTES};

const ABI_VERSION: u32 = 1;

const RAM_SIZE: usize = 0x0040_0000; // 4 MiB, same as arm-run
const STACK_TOP: u32 = 0x0020_0000;
const ELF_CAP: usize = 0x0008_0000; // 512 KiB staging
const OUT_CAP: usize = 0x0000_4000; // 16 KiB per drain
const IN_CAP: usize = 0x0000_2000; // 8 KiB line input
const MAX_IO: usize = 0x0000_1000;

const STATUS_BUDGET: i32 = 0;
const STATUS_NEED_INPUT: i32 = 1;
const STATUS_EXITED: i32 = 2;
const STATUS_FAULT: i32 = 3;
const STATUS_DRAIN: i32 = 4;

const SYSCALL_READ: u32 = 3;
const SYSCALL_WRITE: u32 = 4;
const SYSCALL_EXIT_GROUP: u32 = 248;
/// GPU hypercall serviced by the native appliance (B28) and, since B28d, by the
/// browser machine through the same `ldlt-gpu-device` crate.
const SYSCALL_GPU_SUBMIT: u32 = 400;

// `ldlt-gles` allocates its surfaces/buffers through `alloc`. wasm32 has no
// system allocator, so provide a small static bump arena. Deallocation only
// rewinds when the freed block is the most recent allocation (the common
// Vec-drop pattern); otherwise the bytes stay reserved. 8 MiB covers a
// 256x256 device (the protocol cap) plus transient renderer buffers.
const ALLOC_ARENA_SIZE: usize = 8 * 1024 * 1024;

#[repr(align(16))]
#[allow(dead_code)] // the field is addressed through `addr_of_mut!`
struct AllocArena([u8; ALLOC_ARENA_SIZE]);

static mut ALLOC_ARENA: AllocArena = AllocArena([0; ALLOC_ARENA_SIZE]);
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
            Some(value) if value <= ALLOC_ARENA_SIZE => value,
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
            && end <= base + ALLOC_ARENA_SIZE
            && end == base + ALLOC_NEXT.load(Ordering::Relaxed)
        {
            ALLOC_NEXT.store(start - base, Ordering::Relaxed);
        }
    }
}

#[global_allocator]
static GLOBAL_ALLOCATOR: BumpAllocator = BumpAllocator;

static mut RAM: [u8; RAM_SIZE] = [0; RAM_SIZE];
static mut ELF: [u8; ELF_CAP] = [0; ELF_CAP];
static mut OUT: [u8; OUT_CAP] = [0; OUT_CAP];
static mut IN: [u8; IN_CAP] = [0; IN_CAP];
static mut OUT_LEN: usize = 0;
static mut IN_LEN: usize = 0;
static mut IN_POS: usize = 0;
static mut IN_EOF: bool = false;
static mut CPU: Cpu = Cpu::new();
static mut LOADED: bool = false;
static mut EXIT_CODE: i32 = 0;
static mut FAULT: i32 = 0;

static mut GPU: Option<GpuDevice> = None;
/// Scratch RGBA8 target for `GpuDevice::submit`; copied into guest RAM only
/// after a successful render.
static mut GPU_FB: [u8; MAX_FB_BYTES] = [0; MAX_FB_BYTES];
static mut GPU_FB_ADDR: u32 = 0;
static mut GPU_FB_LEN: u32 = 0;
static mut GPU_FB_WIDTH: u32 = 0;
static mut GPU_FB_HEIGHT: u32 = 0;
static mut GPU_PRESENT_SEQ: u32 = 0;

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}

// ---------------------------------------------------------------------------
// Raw static-buffer helpers. wasm32 is single-threaded; each export is a
// complete critical section.
// ---------------------------------------------------------------------------

#[inline]
fn ram_ptr() -> *mut u8 {
    addr_of_mut!(RAM) as *mut u8
}

#[inline]
fn elf_ptr() -> *mut u8 {
    addr_of_mut!(ELF) as *mut u8
}

#[inline]
fn out_ptr() -> *mut u8 {
    addr_of_mut!(OUT) as *mut u8
}

#[inline]
fn in_ptr() -> *mut u8 {
    addr_of_mut!(IN) as *mut u8
}

#[inline]
fn cpu() -> &'static mut Cpu {
    // SAFETY: single-threaded wasm; no live aliases across an export.
    unsafe { &mut *addr_of_mut!(CPU) }
}

fn ram_write(addr: u32, bytes: &[u8]) -> Result<(), Trap> {
    let start = addr as usize;
    let end = start.checked_add(bytes.len()).ok_or(Trap::DataAbort)?;
    if end > RAM_SIZE {
        return Err(Trap::DataAbort);
    }
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), ram_ptr().add(start), bytes.len());
    }
    Ok(())
}

fn ram_zero(addr: u32, len: usize) -> Result<(), Trap> {
    let start = addr as usize;
    let end = start.checked_add(len).ok_or(Trap::DataAbort)?;
    if end > RAM_SIZE {
        return Err(Trap::DataAbort);
    }
    unsafe {
        core::ptr::write_bytes(ram_ptr().add(start), 0, len);
    }
    Ok(())
}

fn ram_read(addr: u32, out: &mut [u8]) -> Result<(), Trap> {
    let start = addr as usize;
    let end = start.checked_add(out.len()).ok_or(Trap::DataAbort)?;
    if end > RAM_SIZE {
        return Err(Trap::DataAbort);
    }
    unsafe {
        core::ptr::copy_nonoverlapping(ram_ptr().add(start), out.as_mut_ptr(), out.len());
    }
    Ok(())
}

fn ram_range_ok(addr: u32, len: usize) -> bool {
    let start = addr as usize;
    match start.checked_add(len) {
        Some(end) => end <= RAM_SIZE,
        None => false,
    }
}

/// Reset the lazily-created GPU device and its presented-frame metadata.
fn gpu_reset() {
    unsafe {
        GPU = None;
        GPU_FB_ADDR = 0;
        GPU_FB_LEN = 0;
        GPU_FB_WIDTH = 0;
        GPU_FB_HEIGHT = 0;
        GPU_PRESENT_SEQ = 0;
        // The only allocator users are the GPU device and the renderer, and
        // the device has just been dropped, so the whole bump arena is free.
        ALLOC_NEXT.store(0, Ordering::Relaxed);
    }
}

/// Validate and service `SYS_GPU_SUBMIT`, mirroring native
/// `arm-run::service_gpu`: frozen validation order, ARM-RAM bounds checks,
/// device reuse by dimensions, and the rendered RGBA8 copy into guest RAM.
#[allow(clippy::too_many_arguments)]
fn service_gpu(
    cmd_ptr: u32,
    cmd_len: usize,
    fb_ptr: u32,
    fb_len: usize,
    width: u32,
    height: u32,
) -> i32 {
    if let Err(error) = validate_request(cmd_len, fb_len, width, height) {
        return error.errno();
    }
    if !ram_range_ok(cmd_ptr, cmd_len) {
        return -errno::EFAULT;
    }
    if !ram_range_ok(fb_ptr, fb_len) {
        return -errno::EFAULT;
    }

    // SAFETY: wasm32 is single-threaded and the range was checked above.
    let cmd = unsafe { core::slice::from_raw_parts(ram_ptr().add(cmd_ptr as usize), cmd_len) };

    // SAFETY: single-threaded wasm; no live aliases across an export.
    let gpu = unsafe { &mut *addr_of_mut!(GPU) };
    if gpu.as_ref().map(GpuDevice::dimensions) != Some((width, height)) {
        *gpu = None;
        match GpuDevice::new(width, height) {
            Ok(device) => *gpu = Some(device),
            Err(error) => return error.errno(),
        }
    }
    let device = match gpu.as_mut() {
        Some(device) => device,
        None => return -errno::EIO,
    };

    // SAFETY: `fb_len` is bounded by `MAX_FB_BYTES` by validation.
    let fb = unsafe { core::slice::from_raw_parts_mut(addr_of_mut!(GPU_FB) as *mut u8, fb_len) };
    match device.submit(cmd, fb) {
        Ok(written) => {
            if ram_write(fb_ptr, &fb[..written as usize]).is_err() {
                return -errno::EFAULT;
            }
            unsafe {
                GPU_FB_ADDR = fb_ptr;
                GPU_FB_LEN = written;
                GPU_FB_WIDTH = width;
                GPU_FB_HEIGHT = height;
                GPU_PRESENT_SEQ = GPU_PRESENT_SEQ.wrapping_add(1);
            }
            written as i32
        }
        Err(error) => error.errno(),
    }
}

struct FlatBus;

impl Bus for FlatBus {
    fn read_u8(&mut self, addr: u32) -> Result<u8, Trap> {
        let offset = addr as usize;
        if offset >= RAM_SIZE {
            return Err(Trap::DataAbort);
        }
        // SAFETY: bounds checked; single-threaded wasm.
        Ok(unsafe { *ram_ptr().add(offset) })
    }

    fn write_u8(&mut self, addr: u32, value: u8) -> Result<(), Trap> {
        let offset = addr as usize;
        if offset >= RAM_SIZE {
            return Err(Trap::DataAbort);
        }
        // SAFETY: bounds checked; single-threaded wasm.
        unsafe {
            *ram_ptr().add(offset) = value;
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// ELF32 ET_EXEC / EM_ARM loader (program headers only).
// ---------------------------------------------------------------------------

fn read_u16(bytes: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([bytes[off], bytes[off + 1]])
}

fn read_u32(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
}

fn load_elf(bytes: &[u8]) -> Result<u32, i32> {
    if bytes.len() < 52 {
        return Err(-1);
    }
    if &bytes[0..4] != b"\x7fELF" {
        return Err(-2);
    }
    if bytes[4] != 1 || bytes[5] != 1 {
        return Err(-3); // ELFCLASS32, little-endian
    }

    let e_type = read_u16(bytes, 16);
    let e_machine = read_u16(bytes, 18);
    let entry = read_u32(bytes, 24);
    let phoff = read_u32(bytes, 28) as usize;
    let phentsize = read_u16(bytes, 42) as usize;
    let phnum = read_u16(bytes, 44) as usize;

    if e_type != 2 || e_machine != 40 {
        return Err(-4); // ET_EXEC, EM_ARM
    }
    if phnum == 0 || phentsize < 32 {
        return Err(-5);
    }
    let table_end = phoff
        .checked_add(phnum.checked_mul(phentsize).ok_or(-5)?)
        .ok_or(-5)?;
    if table_end > bytes.len() {
        return Err(-5);
    }

    let mut loaded = false;
    for index in 0..phnum {
        let off = phoff + index * phentsize;
        if read_u32(bytes, off) != 1 {
            continue; // PT_LOAD
        }
        let p_offset = read_u32(bytes, off + 4) as usize;
        let p_paddr = read_u32(bytes, off + 12);
        let p_filesz = read_u32(bytes, off + 16) as usize;
        let p_memsz = read_u32(bytes, off + 20) as usize;
        if p_memsz < p_filesz {
            return Err(-6);
        }
        let file_end = p_offset.checked_add(p_filesz).ok_or(-6)?;
        if file_end > bytes.len() {
            return Err(-6);
        }
        ram_write(p_paddr, &bytes[p_offset..file_end]).map_err(|_| -7)?;
        let bss = p_memsz - p_filesz;
        if bss != 0 {
            ram_zero(p_paddr.wrapping_add(p_filesz as u32), bss).map_err(|_| -7)?;
        }
        loaded = true;
    }
    if !loaded {
        return Err(-8);
    }
    Ok(entry)
}

fn trap_code(trap: Trap) -> i32 {
    match trap {
        Trap::Undefined => 1,
        Trap::PrefetchAbort => 2,
        Trap::DataAbort => 3,
        Trap::Breakpoint => 4,
        Trap::Unaligned => 5,
        Trap::Syscall(_) => 6,
        Trap::Coprocessor { .. } => 7,
    }
}

fn out_slice_mut(len: usize) -> &'static mut [u8] {
    // SAFETY: caller stays within OUT_CAP; single-threaded.
    unsafe { core::slice::from_raw_parts_mut(out_ptr().add(len), OUT_CAP - len) }
}

fn in_slice(start: usize, len: usize) -> &'static [u8] {
    // SAFETY: caller stays within IN_CAP; single-threaded.
    unsafe { core::slice::from_raw_parts(in_ptr().add(start) as *const u8, len) }
}

// ---------------------------------------------------------------------------
// Exports.
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn arm_abi_version() -> u32 {
    ABI_VERSION
}

#[no_mangle]
pub extern "C" fn arm_elf_ptr() -> *mut u8 {
    elf_ptr()
}

#[no_mangle]
pub extern "C" fn arm_elf_cap() -> u32 {
    ELF_CAP as u32
}

/// Load an ELF32 image from the staging buffer. Returns 0, or a negative code.
#[no_mangle]
pub extern "C" fn arm_load(len: u32) -> i32 {
    let len = len as usize;
    if len == 0 || len > ELF_CAP {
        return -1;
    }
    // SAFETY: staging buffer; length checked.
    let bytes = unsafe { core::slice::from_raw_parts(elf_ptr() as *const u8, len) };

    unsafe {
        core::ptr::write_bytes(ram_ptr(), 0, RAM_SIZE);
        OUT_LEN = 0;
        IN_LEN = 0;
        IN_POS = 0;
        IN_EOF = false;
        EXIT_CODE = 0;
        FAULT = 0;
        LOADED = false;
    }
    gpu_reset();

    let entry = match load_elf(bytes) {
        Ok(entry) => entry,
        Err(code) => return code,
    };

    let cpu = cpu();
    *cpu = Cpu::new();
    cpu.set_pc(entry);
    cpu.regs[13] = STACK_TOP;
    unsafe {
        LOADED = true;
    }
    0
}

/// Step the guest. Returns a status code (see module docs).
#[no_mangle]
pub extern "C" fn arm_run(max_steps: u32) -> i32 {
    if unsafe { !LOADED } {
        return STATUS_FAULT;
    }

    let cpu = cpu();
    let mut bus = FlatBus;
    let mut steps: u32 = 0;

    while steps < max_steps {
        match cpu.step(&mut bus) {
            Ok(_) => steps += 1,
            Err(Trap::Syscall(_)) => {
                steps += 1;
                let pc = cpu.pc();
                let number = cpu.regs[7];
                match number {
                    SYSCALL_READ => {
                        if cpu.regs[0] != 0 {
                            cpu.regs[0] = (-9i32) as u32; // EBADF
                            cpu.resume_at(pc.wrapping_add(4));
                            continue;
                        }
                        let available = unsafe { IN_LEN - IN_POS };
                        if available == 0 {
                            if unsafe { IN_EOF } {
                                cpu.regs[0] = 0;
                                cpu.resume_at(pc.wrapping_add(4));
                                continue;
                            }
                            // Do not commit PC: the same SVC runs after input.
                            return STATUS_NEED_INPUT;
                        }
                        let want = (cpu.regs[2] as usize).min(MAX_IO);
                        let take = want.min(available);
                        let buffer = cpu.regs[1];
                        let chunk = in_slice(unsafe { IN_POS }, take);
                        if ram_write(buffer, chunk).is_err() {
                            cpu.regs[0] = (-14i32) as u32; // EFAULT
                        } else {
                            cpu.regs[0] = take as u32;
                        }
                        unsafe {
                            IN_POS += take;
                            if IN_POS == IN_LEN {
                                IN_POS = 0;
                                IN_LEN = 0;
                            }
                        }
                        cpu.resume_at(pc.wrapping_add(4));
                    }
                    SYSCALL_WRITE => {
                        let fd = cpu.regs[0];
                        if fd != 1 && fd != 2 {
                            cpu.regs[0] = (-9i32) as u32; // EBADF
                            cpu.resume_at(pc.wrapping_add(4));
                            continue;
                        }
                        let want = (cpu.regs[2] as usize).min(MAX_IO);
                        let used = unsafe { OUT_LEN };
                        if used + want > OUT_CAP {
                            // Do not commit PC: drain, then retry this SVC.
                            return STATUS_DRAIN;
                        }
                        let target = out_slice_mut(used);
                        let buffer = cpu.regs[1];
                        if ram_read(buffer, &mut target[..want]).is_err() {
                            cpu.regs[0] = (-14i32) as u32; // EFAULT
                        } else {
                            cpu.regs[0] = want as u32;
                            unsafe {
                                OUT_LEN += want;
                            }
                        }
                        cpu.resume_at(pc.wrapping_add(4));
                    }
                    SYSCALL_EXIT_GROUP => {
                        unsafe {
                            EXIT_CODE = (cpu.regs[0] & 0xff) as i32;
                        }
                        return STATUS_EXITED;
                    }
                    SYSCALL_GPU_SUBMIT => {
                        let result = service_gpu(
                            cpu.regs[0],
                            cpu.regs[1] as usize,
                            cpu.regs[2],
                            cpu.regs[3] as usize,
                            cpu.regs[4],
                            cpu.regs[5],
                        );
                        cpu.regs[0] = result as u32;
                        cpu.resume_at(pc.wrapping_add(4));
                    }
                    other => {
                        unsafe {
                            FAULT = other as i32;
                        }
                        return STATUS_FAULT;
                    }
                }
            }
            Err(trap) => {
                unsafe {
                    FAULT = trap_code(trap);
                }
                return STATUS_FAULT;
            }
        }
    }

    STATUS_BUDGET
}

#[no_mangle]
pub extern "C" fn arm_out_ptr() -> *const u8 {
    out_ptr() as *const u8
}

#[no_mangle]
pub extern "C" fn arm_out_len() -> u32 {
    unsafe { OUT_LEN as u32 }
}

#[no_mangle]
pub extern "C" fn arm_out_clear() {
    unsafe {
        OUT_LEN = 0;
    }
}

#[no_mangle]
pub extern "C" fn arm_in_ptr() -> *mut u8 {
    in_ptr()
}

#[no_mangle]
pub extern "C" fn arm_in_cap() -> u32 {
    IN_CAP as u32
}

/// Queue bytes from the input staging buffer. The queue must be empty; the
/// host pushes only after `arm_run` returned `NeedInput`. Returns 0 or -2.
#[no_mangle]
pub extern "C" fn arm_in_push(len: u32) -> i32 {
    let len = len as usize;
    if len > IN_CAP {
        return -1;
    }
    if unsafe { IN_LEN != IN_POS } {
        return -2;
    }
    unsafe {
        IN_LEN = len;
        IN_POS = 0;
        IN_EOF = false;
    }
    0
}

#[no_mangle]
pub extern "C" fn arm_in_clear() {
    unsafe {
        IN_LEN = 0;
        IN_POS = 0;
        IN_EOF = false;
    }
}

/// Mark the input stream as ended; subsequent reads return 0 bytes.
#[no_mangle]
pub extern "C" fn arm_in_eof() {
    unsafe {
        IN_EOF = true;
    }
}

#[no_mangle]
pub extern "C" fn arm_pc() -> u32 {
    cpu().pc()
}

#[no_mangle]
pub extern "C" fn arm_exit_code() -> i32 {
    unsafe { EXIT_CODE }
}

#[no_mangle]
pub extern "C" fn arm_fault() -> i32 {
    unsafe { FAULT }
}

#[no_mangle]
pub extern "C" fn arm_loaded() -> u32 {
    unsafe { if LOADED { 1 } else { 0 } }
}

// ---------------------------------------------------------------------------
// Additive GPU presentation exports (ABI 1). `arm_gpu_fb_ptr` is a pointer into
// the exported wasm memory at the guest's `fb_ptr`; the host can wrap it in a
// `Uint8ClampedArray`/`ImageData` without knowing ARM addresses.
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn arm_gpu_available() -> u32 {
    1
}

#[no_mangle]
pub extern "C" fn arm_gpu_fb_ptr() -> *const u8 {
    let addr = unsafe { GPU_FB_ADDR as usize };
    if addr >= RAM_SIZE {
        return core::ptr::null();
    }
    // SAFETY: `addr` points inside the static RAM arena.
    unsafe { ram_ptr().add(addr) as *const u8 }
}

#[no_mangle]
pub extern "C" fn arm_gpu_fb_len() -> u32 {
    unsafe { GPU_FB_LEN }
}

#[no_mangle]
pub extern "C" fn arm_gpu_fb_width() -> u32 {
    unsafe { GPU_FB_WIDTH }
}

#[no_mangle]
pub extern "C" fn arm_gpu_fb_height() -> u32 {
    unsafe { GPU_FB_HEIGHT }
}

#[no_mangle]
pub extern "C" fn arm_gpu_present_seq() -> u32 {
    unsafe { GPU_PRESENT_SEQ }
}

#[no_mangle]
pub extern "C" fn arm_gpu_fnv1a64() -> u64 {
    let addr = unsafe { GPU_FB_ADDR as usize };
    let len = unsafe { GPU_FB_LEN as usize };
    if addr >= RAM_SIZE || len > RAM_SIZE - addr {
        return fnv1a64(&[]);
    }
    // SAFETY: frame range was validated when the frame was presented.
    let bytes = unsafe { core::slice::from_raw_parts(ram_ptr().add(addr), len) };
    fnv1a64(bytes)
}
