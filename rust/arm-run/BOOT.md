# `arm-run --boot` — Linux 3.10 boot seam (B19)

Boots the stock image on the pure-Rust CPU/device stack:

```sh
cargo build --release --manifest-path rust/arm-run/Cargo.toml
./rust/arm-run/target/release/arm-run --boot \
    [--root DIR] [--9p DIR] [--max-steps N] [--trace-pc [N]] [--realtime] \
    [--trace-irq] [--stop-at-shell]
```

`--root` defaults to the working directory; it must contain
`Image-3.10.29`, `initramfs.cpio.lzo`, and `vexpress-armjs.dtb`.
`--9p DIR` installs the Rust virtio-9p device with tag `armjs` (the guest
init already mounts it at `/v9fs`). `--max-steps` defaults to 500,000,000
(0 = unlimited). `--trace-pc` logs the PC every N instructions (default
1,000,000). `--trace-irq` logs each delivered IRQ with its step count and PC.
`--stop-at-shell` exits 0 at the first prompt instead of staying interactive.
Guest stdin is the host stdin; guest UART0 output is written to stdout.

## What it does

1. Loads the blobs into `arm_devs::Machine` (20 MiB RAM):

   | blob | address |
   |---|---|
   | `vexpress-armjs.dtb` | `0x0000_0100` |
   | `Image-3.10.29` | `0x0000_8000` |
   | `initramfs.cpio.lzo` | `0x0080_0000` |

2. Resets the core the way `js/vexpress.js` does: `r0=0`, `r1=2272`
   (vexpress machine id), `r2=0x0000_0100` (DTB), `pc=0x0000_8000`, SVC mode,
   IRQ/FIQ masked, MMU off.

3. Runs instruction by instruction. Every `POLL_STRIDE` (64) instructions it:

   - advances guest time (`steps * 1000 ns`, the JS deterministic model, or a
     host clock with `--realtime`) and calls `Machine::poll`;
   - if `!CPSR.I` and the GIC has a line pending, takes an IRQ exception. The
     runner never acknowledges or EOIs: the guest's `IAR` read acknowledges
     and its `EOIR` write retires the interrupt through `Machine`.

   Every instruction it steps the CPU, vectors `Syscall` (guest SVC),
   `Undefined`, `DataAbort`, `PrefetchAbort`, and `Unaligned` back into the
   guest, and drains UART0 TX. The UART/marker scan only runs when bytes were
   actually produced (the earlier per-instruction scan and 64-IRQ GIC scan were
   the entire boot-time bottleneck).

4. Prompt/stop policy:
   - `~ #` is a milestone; interactive mode keeps running so you can type.
     `--stop-at-shell` exits 0 there.
   - Guest stdin is line-buffered. A bare `exit`/`logout` is **intercepted
     host-side** and detaches cleanly (exit 0) instead of being forwarded, so
     the guest never kills PID 1 and never prints a kernel panic.
   - Clean powerdown/halt exits 0; other panics and the step limit exit 4.
   - A summary with steps, PC, CPSR, trap counts, and the last UART line goes
     to stderr.

## Current status (2026-12-08)

The stock image boots on the pure-Rust core to the busybox prompt, mounts the
Rust virtio-9p share, and passes the full guest suite:

```text
~ #
arm-run: guest shell reached (continuing; Ctrl-] to detach)
```

- 13,995,356 steps to the prompt, PC `0xc00d1648`, CPSR `0x60000093` (SVC)
- traps: `svc=115 irq=1179 undefined=21 data_abort=76 prefetch_abort=160`
- the 21 undefined instructions are the userspace VFP/coprocessor probe the
  JS oracle also sees (guest SIGILL); other coprocessors (FPA/VFP) are
  vectored to the guest UND handler so NWFPE can run `sleep`
- deterministic: repeated runs are byte-identical
- release boot to prompt is ~0.4 s on this machine
- `make rust-eval` → **46/46** guest checks over `/v9fs`

## Notes for the next slice

- `/v9fs` is the Rust virtio-9p device (`arm-devs::virtio9p`) over
  `arm9p::Machine<Box<dyn HostFs>>` with `arm9p_native::StdHostFs`. The
  no-`--9p` boot keeps the silent stub and reports `Wrong magic`/
  `no channels available`, matching JS without a share.
- CP15 VBAR updates now reach exception delivery through `Cpu::cp15`.
- `Trap::Syscall` from the kernel is vectored to the guest SVC handler; the
  bare-metal host syscall shim is only used by `--baremetal`.
- WFI/WFE are not modelled; the boot polls instead of halting, so an idle
  interactive session still consumes host instructions. Guest time advances
  at 1 µs/instruction; use `--realtime` if you want wall-clock guest time.
- A single cosmetic NUL byte is emitted before `Freeing unused kernel memory`.
