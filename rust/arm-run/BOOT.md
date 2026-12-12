# `arm-run --boot` — Linux 3.10/3.19/4.19 boot

Boots Linux 3.10, 3.19, or 4.19 on the pure-Rust CPU/device stack:

```sh
cargo build --release --manifest-path rust/arm-run/Cargo.toml
./rust/arm-run/target/release/arm-run --boot \
    [--root DIR] [--image FILE] [--dtb FILE] [--initramfs FILE]
    [--initramfs-base ADDR] [--9p DIR] [--max-steps N] [--trace-pc [N]]
    [--realtime] [--trace-irq] [--stop-at-shell]
```

`--root` defaults to the working directory and supplies the default
`Image-3.10.29`, `initramfs.cpio.lzo`, and `vexpress-armjs.dtb`.
`--image/--dtb/--initramfs/--initramfs-base` override those paths and the
initramfs address (e.g. `Image-3.19.8` + `vexpress-armjs-3.19.dtb` + the gzip
initramfs).
`--9p DIR` installs the Rust virtio-9p device with tag `armjs` (the guest
init already mounts it at `/v9fs`). `--max-steps` defaults to 500,000,000
(0 = unlimited). `--trace-pc` logs the PC every N instructions (default
1,000,000). `--trace-irq` logs each delivered IRQ with its step count and PC.
`--stop-at-shell` exits 0 at the first prompt instead of staying interactive.
The interactive make targets (`make rust-boot`, `make linux-3.19-boot`) pass
`--max-steps 0` so a guest idle loop does not end the session. Guest stdin is
the host stdin; guest UART0 output is written to stdout.

## What it does

1. Loads the blobs into `arm_devs::Machine` (64 MiB RAM):

   | blob | address |
   |---|---|
   | `vexpress-armjs.dtb` | `0x0000_0100` |
   | `Image-3.10.29` | `0x0000_8000` |
   | `initramfs.cpio.lzo` | `0x0080_0000` |

   The 3.19 image uses the same addresses; its initramfs is gzip and its DTB
   declares 64 MiB of RAM.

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

## Current status (2026-12-12)

The stock 3.10 image boots on the pure-Rust core to the busybox prompt, mounts
the Rust virtio-9p share, and passes the full guest suite. Linux 3.19.8 boots
on the same path with 64 MiB RAM and BusyBox 1.38.0 (133 applets):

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
- `make linux-3.19-build` + `make linux-3.19-check` boot the 3.19.8 image to
  `~ #`; `make linux-3.19-boot` is interactive with `./share` at `/v9fs`
- `make linux-4.19-build` + `make linux-4.19-check` boot 4.19.325 on the same
  path (92.8M steps, 7.82 MB Image, initramfs at 16 MiB). The 4.19 build reuses
  the 3.19 BusyBox rootfs and no-ops `v7_invalidate_l1` until the core models
  `DCISW`.
- a CP14 debug access is a zero-valued dummy unit; non-CP15 coprocessors are
  vectored to the guest UND handler (NWFPE)
- the 3.19 init runs `stty -echo` because the native terminal owns echo; the
  wasm console re-enables guest echo once it sees `~ #`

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
