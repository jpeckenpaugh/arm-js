//! `--boot`: run the stock Linux 3.10 image on the Rust machine.
//!
//! This is the B19 integration seam.  It loads the same three blobs the JS
//! hypervisor loads, applies the Linux ARM boot protocol, and drives
//! [`arm_core::Cpu`] against an [`arm_devs::Machine`] (RAM + PL011 + SP804 +
//! GIC + system registers).
//!
//! ## Boot protocol (matches `js/vexpress.js` `VersatileExpress.boot`)
//!
//! ```text
//! r0 = 0                 (must be zero)
//! r1 = 2272              (arch/arm/tools/mach-types: vexpress)
//! r2 = 0x0000_0100       (physical address of the DTB)
//! pc = 0x0000_8000       (raw ARM Image entry)
//! CPSR = SVC mode, I/F set, MMU off (the core has no MMU yet)
//! ```
//!
//! Blob placement:
//!
//! ```text
//! 0x0000_0100  vexpress-armjs.dtb
//! 0x0000_8000  Image-3.10.29
//! 0x0080_0000  initramfs.cpio.lzo
//! ```
//!
//! ## Guest time and interrupts
//!
//! Deterministic mode (default) uses the JS instruction-time model:
//! `now_ns = steps * NS_PER_INSTRUCTION` with `NS_PER_INSTRUCTION = 1000`
//! (1 us), so the 1 MHz SP804 advances one tick per retired instruction.
//! `--realtime` swaps in a monotonic host clock instead.
//!
//! At every instruction boundary the device model is polled and, when IRQs
//! are unmasked and the GIC has a line pending, the IRQ is vectored through
//! [`arm_core::cpu::Exception::Irq`].  The runner does **not** acknowledge or
//! EOI: the guest's `IAR` read performs the acknowledge and its `EOIR` write
//! retires the interrupt through [`arm_devs::Machine`].
//!
//! ## Trap policy
//!
//! The Linux image executes its own `SVC` instructions, so a `Syscall` trap is
//! delivered back into the guest as an SVC exception — it is never serviced by
//! the bare-metal host syscall shim.  Undefined instructions, data aborts and
//! prefetch aborts are likewise vectored into the guest and counted.  A
//! repeating undefined instruction (a handler that is itself undefined) stops
//! the run with the PC and instruction word.  `Coprocessor`/`Breakpoint` traps
//! mean CP15/MMU or debug support is missing; they stop the run and are the
//! expected first blocker until B18 lands.
//!
//! ## Current blocker
//!
//! `arm-core` does not yet model CP15, so the kernel's first `MCR`/`MRC`
//! (cache/id setup or MMU enable) reports `Trap::Coprocessor` and the run
//! stops with the guest-fault exit code.  That is the intended seam: the boot
//! loop, device wiring, UART, timer, GIC and exception delivery are complete
//! and exercised up to that point.  See `rust/arm-run/BOOT.md`.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::Instant;

use arm9p_native::StdHostFs;
use arm_core::cpu::{Exception, SVC_MODE};
use arm_core::{Cpu, Trap};
use arm_devs::Machine;

/// Load addresses, matching `misc/headless.js` / `js/vexpress.js`.
pub const DTB_BASE: u32 = 0x0000_0100;
pub const IMAGE_BASE: u32 = 0x0000_8000;
pub const INITRAMFS_BASE: u32 = 0x0080_0000;

/// Versatile Express machine id (`arch/arm/tools/mach-types`).
const MACHINE_ID: u32 = 2272;
const DTB_MAGIC: u32 = 0xd00d_feed;

/// Guest RAM: the 3.19 DTB advertises 64 MiB (the stock 3.10 DTB uses 20 MiB).
const RAM_SIZE: usize = 64 * 1024 * 1024;

/// The JS deterministic-time model: 1000 ns per retired instruction.
const NS_PER_INSTRUCTION: u64 = 1000;

/// Sample devices/IRQs every N instructions (N us of simulated time).
const POLL_STRIDE: u64 = 64;

/// Keep consuming guest output for this many steps after `Kernel panic` so the
/// panic reason line can distinguish an intentional PID-1 exit from a crash.
const PANIC_GRACE_STEPS: u64 = 200_000;

/// Stop an undefined-instruction loop once the same PC/word repeats this often.
///
/// Userspace probes for absent coprocessors (busybox does this) can hit the
/// same undefined word repeatedly while the kernel delivers SIGILL; the JS
/// oracle tolerates ~21 such deliveries per boot.  The limit is only a guard
/// against a genuinely stuck handler, so keep it well above that.
const UNDEFINED_REPEAT_LIMIT: u32 = 4096;

/// How much recent UART output to keep for marker scanning / the summary.
const UART_TAIL: usize = 1024;

/// Exit code when the guest traps in a way the runner cannot vector.
const EXIT_GUEST_FAULT: u8 = 4;
/// Usage / load / validation error.
const EXIT_ERROR: u8 = 2;

/// Default `--trace-pc` cadence.
pub const DEFAULT_TRACE_PC_STRIDE: u64 = 1_000_000;

/// Boot-loop configuration from the CLI.
pub struct BootOptions {
    pub root: PathBuf,
    /// Optional explicit boot-blob paths. When `None`, the file is resolved
    /// relative to `root` using its canonical name.
    pub dtb: Option<PathBuf>,
    pub image: Option<PathBuf>,
    pub initramfs: Option<PathBuf>,
    /// Optional override for the initramfs load address.
    pub initramfs_base: Option<u32>,
    pub max_steps: u64,
    pub trace_pc: Option<u64>,
    pub realtime: bool,
    pub trace_irq: bool,
    /// Optional host directory exported to the guest as `/v9fs` via the Rust
    /// virtio-9p device (tag `armjs`).
    pub share: Option<PathBuf>,
    /// Stop as soon as the guest prints `~ #`.  Off by default so `make
    /// rust-boot` stays interactive; scripted gates can opt in.
    pub stop_at_shell: bool,
}

#[derive(Default)]
struct TrapCounts {
    svc: u64,
    irq: u64,
    undefined: u64,
    data_abort: u64,
    prefetch_abort: u64,
}

impl TrapCounts {
    fn summary(&self) -> String {
        format!(
            "svc={} irq={} undefined={} data_abort={} prefetch_abort={}",
            self.svc, self.irq, self.undefined, self.data_abort, self.prefetch_abort
        )
    }
}

struct BlobSpec {
    label: &'static str,
    file: &'static str,
    base: u32,
}

const BLOBS: [BlobSpec; 3] = [
    BlobSpec {
        label: "dtb",
        file: "vexpress-armjs.dtb",
        base: DTB_BASE,
    },
    BlobSpec {
        label: "image",
        file: "Image-3.10.29",
        base: IMAGE_BASE,
    },
    BlobSpec {
        label: "initramfs",
        file: "initramfs.cpio.lzo",
        base: INITRAMFS_BASE,
    },
];

/// Marker detected in the guest UART stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    Shell,
    Panic,
    InitExit,
    PowerDown,
    SystemHalted,
}

impl Marker {
    const fn text(self) -> &'static str {
        match self {
            Marker::Shell => "~ #",
            Marker::Panic => "Kernel panic",
            // `exit` in the guest kills PID 1 (init is `sh`); the JS harness
            // treats this as a clean detach, not a failure.
            Marker::InitExit => "Attempted to kill init",
            Marker::PowerDown => "Power down",
            Marker::SystemHalted => "System halted",
        }
    }
}

const MARKERS: [Marker; 5] = [
    Marker::InitExit,
    Marker::Panic,
    Marker::PowerDown,
    Marker::SystemHalted,
    Marker::Shell,
];

// ---------------------------------------------------------------------------
// Boot entry point
// ---------------------------------------------------------------------------

/// Load the boot blobs and run the guest.  Returns the process exit code.
pub fn run(opts: &BootOptions) -> u8 {
    let mut machine = match &opts.share {
        Some(dir) => match StdHostFs::new(dir) {
            Ok(host) => {
                eprintln!(
                    "arm-run: 9p share {} -> tag armjs (Rust virtio-9p)",
                    host.root().display()
                );
                Machine::with_9p(RAM_SIZE, Box::new(host), b"armjs")
            }
            Err(err) => {
                eprintln!("arm-run: cannot open 9p share {}: {}", dir.display(), err);
                return EXIT_ERROR;
            }
        },
        None => Machine::new(RAM_SIZE),
    };

    for spec in &BLOBS {
        let override_path = match spec.label {
            "dtb" => opts.dtb.as_ref(),
            "image" => opts.image.as_ref(),
            "initramfs" => opts.initramfs.as_ref(),
            _ => None,
        };
        let path = override_path
            .cloned()
            .unwrap_or_else(|| opts.root.join(spec.file));
        let base = if spec.label == "initramfs" {
            opts.initramfs_base.unwrap_or(spec.base)
        } else {
            spec.base
        };
        let data = match std::fs::read(&path) {
            Ok(data) if !data.is_empty() => data,
            Ok(_) => {
                eprintln!("arm-run: {} is empty", path.display());
                return EXIT_ERROR;
            }
            Err(err) => {
                eprintln!("arm-run: cannot read {}: {}", path.display(), err);
                return EXIT_ERROR;
            }
        };
        if let Err(trap) = machine.load(base, &data) {
            eprintln!(
                "arm-run: {} at {:#010x} does not fit guest RAM ({})",
                spec.label,
                base,
                trap.name()
            );
            return EXIT_ERROR;
        }
        eprintln!(
            "arm-run: boot loaded {:<9} {:#010x}  {:>10} bytes",
            spec.label,
            base,
            data.len()
        );
    }

    // Sanity-check the DTB before handing its address to the kernel.
    match machine.read_u32(DTB_BASE) {
        Ok(word) if word.swap_bytes() == DTB_MAGIC => {}
        Ok(word) => {
            eprintln!(
                "arm-run: DTB magic at {:#010x} is {:#010x} (expected big-endian {:#010x})",
                DTB_BASE,
                word.swap_bytes(),
                DTB_MAGIC
            );
            return EXIT_ERROR;
        }
        Err(trap) => {
            eprintln!("arm-run: DTB load address is not mapped ({})", trap.name());
            return EXIT_ERROR;
        }
    }

    let mut cpu = Cpu::new();
    // Linux ARM boot protocol: MMU off, SVC mode, IRQ/FIQ masked.
    cpu.regs[0] = 0;
    cpu.regs[1] = MACHINE_ID;
    cpu.regs[2] = DTB_BASE;
    cpu.cpsr.mode = SVC_MODE;
    cpu.cpsr.i = true;
    cpu.cpsr.f = true;
    cpu.cpsr.t = false;
    cpu.vbar = 0; // low vectors until CP15 VBAR support lands
    cpu.set_pc(IMAGE_BASE);

    let step_limit = if opts.max_steps == 0 {
        "unlimited".to_string()
    } else {
        format!("{} steps max", opts.max_steps)
    };
    eprintln!(
        "arm-run: boot starting at pc {:#010x} (r1={}, dtb={:#010x}, {}, {})",
        cpu.pc(),
        MACHINE_ID,
        DTB_BASE,
        step_limit,
        if opts.realtime {
            "realtime"
        } else {
            "deterministic"
        }
    );

    run_loop(cpu, machine, opts)
}

fn run_loop(mut cpu: Cpu, mut machine: Machine, opts: &BootOptions) -> u8 {
    let stdin = spawn_stdin_reader();
    let mut stdin_closed = false;
    let start = Instant::now();

    let mut steps: u64 = 0;
    let mut counts = TrapCounts::default();
    let mut stdout = std::io::stdout();
    let mut tail: Vec<u8> = Vec::with_capacity(UART_TAIL);

    // Tight-loop detection for undefined instructions.
    let mut last_undefined: Option<(u32, u32)> = None;
    let mut undefined_repeats: u32 = 0;
    let mut shell_seen = false;
    let mut panic_at: Option<u64> = None;
    let mut stdin_line: Vec<u8> = Vec::new();

    let stop_reason;

    loop {
        if opts.max_steps != 0 && steps >= opts.max_steps {
            eprintln!(
                "arm-run: step limit {} reached at pc {:#010x}",
                opts.max_steps,
                cpu.pc()
            );
            stop_reason = StopReason::StepLimit;
            break;
        }

        // Host input -> UART RX.  Never blocks the guest.  Input latency of a
        // few hundred simulated microseconds is irrelevant, so batch it with
        // the device poll instead of taking a channel lock every instruction.
        // Lines are forwarded whole; a bare `exit` detaches from the emulator
        // instead of killing guest PID 1 (which would print a kernel panic).
        if !stdin_closed && steps % POLL_STRIDE == 0 {
            let mut detach = false;
            loop {
                match stdin.try_recv() {
                    Ok(bytes) => {
                        for &byte in &bytes {
                            if byte == b'\n' {
                                if forward_stdin_line(&stdin_line, &mut machine) {
                                    detach = true;
                                }
                                stdin_line.clear();
                            } else {
                                stdin_line.push(byte);
                            }
                        }
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        stdin_closed = true;
                        break;
                    }
                }
            }
            if detach {
                stop_reason = StopReason::UserDetach;
                break;
            }
        }

        // Advance guest time and devices at this instruction boundary.  The
        // timer/GIC/sysreg path is sampled every POLL_STRIDE instructions
        // rather than every instruction: 64 instructions = 64 us of simulated
        // time, far below the kernel's 10 ms tick, and it removes the GIC's
        // 64-IRQ scan from the per-instruction hot path.
        if steps % POLL_STRIDE == 0 {
            let now = if opts.realtime {
                start.elapsed().as_nanos() as u64
            } else {
                steps.wrapping_mul(NS_PER_INSTRUCTION)
            };
            machine.poll(now);

            // IRQ delivery: only vector the CPU.  The GIC acknowledge must be
            // the guest's `IAR` read and the retire must be its `EOIR` write —
            // both are MMIO routed by `Machine`.  Acknowledging here would
            // clear the pending bit early, so the handler's `IAR` read would
            // return 1023 (spurious) and the line would stay stuck.
            if !cpu.cpsr.i && machine.irq_pending() {
                if opts.trace_irq {
                    eprintln!(
                        "arm-run: irq delivered steps={} pc={:#010x}",
                        steps,
                        cpu.pc()
                    );
                }
                counts.irq += 1;
                cpu.take_irq();
            }
        }

        if let Some(stride) = opts.trace_pc {
            if stride != 0 && steps % stride == 0 {
                eprintln!(
                    "arm-run: trace step {} pc {:#010x} cpsr {:#010x}",
                    steps,
                    cpu.pc(),
                    cpu.cpsr.to_u32()
                );
            }
        }

        match cpu.step(&mut machine) {
            Ok(_) => {
                steps += 1;
            }
            Err(Trap::Syscall(_)) => {
                // A kernel SVC, not a host syscall: deliver it to the guest.
                counts.svc += 1;
                cpu.take_exception(Exception::Svc);
                steps += 1;
            }
            Err(
                trap @ (Trap::Undefined | Trap::DataAbort | Trap::PrefetchAbort | Trap::Unaligned),
            ) => {
                let pc = cpu.pc();
                if trap == Trap::Undefined {
                    counts.undefined += 1;
                    let inst = machine.read_u32(pc).unwrap_or(0);
                    if last_undefined == Some((pc, inst)) {
                        undefined_repeats += 1;
                    } else {
                        last_undefined = Some((pc, inst));
                        undefined_repeats = 1;
                    }
                    if undefined_repeats > UNDEFINED_REPEAT_LIMIT {
                        eprintln!(
                            "arm-run: undefined instruction repeats at pc {:#010x} inst {:#010x} \
                             ({} times) — no progress, stopping",
                            pc, inst, undefined_repeats
                        );
                        drain_uart(&mut machine, &mut stdout, &mut tail);
                        print_summary(steps, &cpu, &counts, &tail);
                        return EXIT_GUEST_FAULT;
                    }
                } else if trap == Trap::DataAbort {
                    counts.data_abort += 1;
                } else {
                    counts.prefetch_abort += 1;
                }

                // Vector into the guest (Unaligned is an alignment data abort).
                cpu.deliver_trap(trap);
                steps += 1;
            }
            Err(Trap::Coprocessor {
                coproc: 14,
                read,
                rd,
                ..
            }) => {
                // The machine has no ARM debug unit.  Linux probes CP14 for
                // breakpoint/watchpoint support during boot; treat those
                // accesses as a zero-valued, write-ignoring debug unit rather
                // than vectoring them as an undefined instruction.
                if read && rd != 15 {
                    cpu.regs[rd as usize] = 0;
                }
                cpu.resume_at(cpu.pc().wrapping_add(4));
                steps += 1;
            }
            Err(Trap::Coprocessor { coproc, .. }) if coproc != 15 => {
                // VFP/FPA/NEON and other coprocessors belong to the guest:
                // Linux's NWFPE/VFP emulation handles them from the UND
                // vector.  This is how the JS core runs `sleep` (an FPA
                // build); never stop the emulator on userspace coprocessor
                // probes.
                counts.undefined += 1;
                cpu.take_exception(Exception::Undefined);
                steps += 1;
            }
            Err(trap @ (Trap::Coprocessor { .. } | Trap::Breakpoint)) => {
                let pc = cpu.pc();
                let inst = machine.read_u32(pc).unwrap_or(0);
                match trap {
                    Trap::Coprocessor {
                        coproc,
                        opc1,
                        crn,
                        crm,
                        opc2,
                        rd,
                        read,
                    } => eprintln!(
                        "arm-run: cpu trap {} at pc {:#010x} inst {:#010x}: {} p{}, opc1={}, \
                         r{}, c{}, c{}, {}, opc2={} — unsupported CP15 access",
                        trap.name(),
                        pc,
                        inst,
                        if read { "MRC" } else { "MCR" },
                        coproc,
                        opc1,
                        rd,
                        crn,
                        crm,
                        if read { "read" } else { "write" },
                        opc2
                    ),
                    _ => eprintln!(
                        "arm-run: cpu trap {} at pc {:#010x} inst {:#010x} — debug support is not implemented",
                        trap.name(),
                        pc,
                        inst
                    ),
                }
                drain_uart(&mut machine, &mut stdout, &mut tail);
                print_summary(steps, &cpu, &counts, &tail);
                return EXIT_GUEST_FAULT;
            }
        }

        // Drain console output and look for stop markers.
        if let Some(marker) = drain_uart(&mut machine, &mut stdout, &mut tail) {
            match marker {
                Marker::InitExit => {
                    stop_reason = StopReason::Marker(marker);
                    break;
                }
                Marker::Panic => {
                    // Linux writes `Kernel panic` before the reason; give the
                    // rest of the line a short window so an intentional
                    // `exit` (`Attempted to kill init`) can be classified as a
                    // clean detach instead of a crash.
                    if panic_at.is_none() {
                        panic_at = Some(steps);
                    }
                }
                Marker::Shell if !opts.stop_at_shell => {
                    // Interactive mode: reaching the prompt is a milestone,
                    // not a stop.  Keep the shell alive and wait for stdin.
                    if !shell_seen {
                        shell_seen = true;
                        eprintln!("arm-run: guest shell reached (continuing; Ctrl-] to detach)");
                    }
                }
                other => {
                    stop_reason = StopReason::Marker(other);
                    break;
                }
            }
        }

        if let Some(at) = panic_at {
            if steps.saturating_sub(at) > PANIC_GRACE_STEPS {
                stop_reason = StopReason::Marker(Marker::Panic);
                break;
            }
        }
    }

    // Final drain so nothing is lost.
    if !matches!(stop_reason, StopReason::Marker(_)) {
        drain_uart(&mut machine, &mut stdout, &mut tail);
    }

    print_summary(steps, &cpu, &counts, &tail);

    match stop_reason {
        StopReason::Marker(Marker::Shell) => {
            eprintln!("arm-run: guest shell reached");
            0
        }
        StopReason::Marker(Marker::InitExit) => {
            eprintln!("arm-run: guest init exited (PID 1); detaching cleanly");
            0
        }
        StopReason::UserDetach => {
            eprintln!("arm-run: detaching (guest exit was not forwarded)");
            0
        }
        StopReason::Marker(Marker::PowerDown) | StopReason::Marker(Marker::SystemHalted) => {
            eprintln!("arm-run: guest powered down cleanly");
            0
        }
        StopReason::Marker(Marker::Panic) => {
            eprintln!("arm-run: guest kernel panic");
            EXIT_GUEST_FAULT
        }
        StopReason::StepLimit => EXIT_GUEST_FAULT,
    }
}

enum StopReason {
    Marker(Marker),
    UserDetach,
    StepLimit,
}

/// Forward one complete stdin line to the guest UART.  Returns true when the
/// line requests a host-side detach (`exit`/`logout`) so the guest never sees
/// the PID-1-killing command.
fn forward_stdin_line(line: &[u8], machine: &mut Machine) -> bool {
    let trimmed = line.trim_ascii();
    if trimmed == b"exit" || trimmed == b"logout" {
        return true;
    }
    machine.push_uart_rx(line);
    machine.push_uart_rx(b"\n");
    false
}

// ---------------------------------------------------------------------------
// UART / markers
// ---------------------------------------------------------------------------

/// Drain UART TX to stdout, keeping a short tail for marker scanning.
fn drain_uart(
    machine: &mut Machine,
    stdout: &mut std::io::Stdout,
    tail: &mut Vec<u8>,
) -> Option<Marker> {
    let bytes = machine.take_uart_tx();
    if bytes.is_empty() {
        // Hot path: no output means nothing new to scan.  Doing the marker
        // scan unconditionally here made the per-instruction cost dominate the
        // boot.
        return None;
    }
    let _ = stdout.write_all(&bytes);
    let _ = stdout.flush();
    tail.extend_from_slice(&bytes);
    if tail.len() > UART_TAIL {
        let excess = tail.len() - UART_TAIL;
        tail.drain(..excess);
    }

    for marker in MARKERS {
        if contains(tail, marker.text().as_bytes()) {
            return Some(marker);
        }
    }
    None
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn print_summary(steps: u64, cpu: &Cpu, counts: &TrapCounts, tail: &[u8]) {
    eprintln!("arm-run: boot summary");
    eprintln!("  steps: {}", steps);
    eprintln!("  pc:    {:#010x}", cpu.pc());
    eprintln!(
        "  cpsr:  {:#010x} (mode {:#04x})",
        cpu.cpsr.to_u32(),
        cpu.mode()
    );
    eprintln!("  traps: {}", counts.summary());
    let text = String::from_utf8_lossy(tail);
    let text = text.trim_end();
    if text.is_empty() {
        eprintln!("  uart:  (no output)");
    } else {
        let last_line = text.lines().last().unwrap_or("");
        eprintln!("  uart (last line): {:?}", last_line);
    }
}

// ---------------------------------------------------------------------------
// stdin
// ---------------------------------------------------------------------------

/// Read host stdin on a background thread and forward chunks over a channel.
/// EOF (or a read error) drops the sender, which the loop sees as
/// `Disconnected`.
fn spawn_stdin_reader() -> Receiver<Vec<u8>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin();
        let mut buffer = [0u8; 256];
        loop {
            match stdin.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if tx.send(buffer[..n].to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    rx
}
