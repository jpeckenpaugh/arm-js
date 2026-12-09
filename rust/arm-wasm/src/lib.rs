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
//! ```
//!
//! `read` with no queued input returns `NeedInput` with the PC still on the
//! `SVC`; the host prompts, queues bytes, and calls `arm_run` again. A write
//! that would overflow the output buffer returns `DrainOutput` before the
//! syscall is serviced, so the host can drain and retry without losing bytes.

#![no_std]

use core::ptr::addr_of_mut;

use arm_core::{Bus, Cpu, Trap};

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
/// GPU hypercall reserved by the native appliance (B28). The browser machine
/// implements it in the deferred B28d follow-up; until then, return ENOSYS so
/// the guest's GPU menu item degrades cleanly instead of faulting.
const SYSCALL_GPU_SUBMIT: u32 = 400;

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
                        // B28d: attach the wasm GPU device. For now the guest
                        // prints "GPU unavailable (ENOSYS)" and returns.
                        cpu.regs[0] = (-38i32) as u32;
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
