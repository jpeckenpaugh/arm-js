# Architecture

## Goal

Run the existing arm-js guest (Linux 3.10.29 + busybox) headlessly, expose a
host directory to it over 9P, and replace the JavaScript 9P server with a Rust
`no_std` engine compiled to wasm — without porting the CPU yet.

## Layers

```text
                       guest Linux / busybox
                              │
                    MMIO + virtio descriptors
                              │
                 js/vexpress.js, js/virtio.js
                 (VirtioMMIO, VirtioVring, Virtio9P)
                              │  9P request bytes (desc 0)
                              ▼
                    misc/rust9p.js `Rust9p`
             (Net9p-shaped adapter; synchronous reply)
                              │  wasm call
                              ▼
        rust/arm9p-wasm  ──handle_request──►  rust/arm9p `Machine`
          (C ABI shim)                         wire / proto / fs / fid table
                              ▲                        │
                              │  env.host_* imports    │
                              ▼                        ▼
                    misc/rust9p.js `ShareFs`
                    (path <-> entry id, Node fs)
                              │
                              ▼
                        host directory (./share)
```

In the browser path, `js/9p.js` (`Net9p` + `Protocol9P2000u` +
`HTML5FileSystem`) still exists, but is bypassed when the headless harness
attaches `Rust9p`. The browser path is currently broken because
`window.webkitStorageInfo` was removed from Chrome.

## Headless harness

`misc/headless.js`:

- Loads the unmodified ES5 core into Node with `vm.runInThisContext` (the
  scripts are global-scope scripts, not modules).
- Shims only the browser edges:
  - `$.get` for `System.load_binary`
  - `display.log` (silent unless `HEADLESS_DEBUG=1`)
  - `HTML5FileSystem` (no-op; unused on the boot path)
  - `localStorage`
- Instantiates `VersatileExpress`, attaches:
  - UART0 TX → `process.stdout`
  - stdin bytes → `uart0.input_char`
- Detects guest shutdown markers (`Kernel panic`, `Power down`, ...) and
  auto-detaches, restoring the TTY. `Ctrl-]` detaches manually.

The harness is intentionally the *oracle*: the emulator core is unchanged.

## 9P engine

`rust/arm9p` is a pure request/response state machine:

```text
handle(frame: &[u8]) -> Vec<u8>
```

No virtio, guest memory, JS, timers, or async callbacks inside the engine.

| Module | Responsibility |
|---|---|
| `wire.rs` | LE codec: u8/u16/u32/u64, 9P strings, QIDs, patchable sizes |
| `proto.rs` | message IDs, open flags, QID/DMDIR constants, `MAX_MSIZE` |
| `fs.rs` | `HostFs` trait, `Entry`, `Meta`, `DirEntry`, `Errno` |
| `machine.rs` | fid table + full 9P2000.u dispatch and reply construction |

Design choices:

- `#![no_std]` + `alloc`; the protocol is portable.
- Fids live in a `BTreeMap<u32, Fid>`; each fid stores entry, name, parent,
  atime.
- QID `path` is the host `Entry` handle (u32); the guest treats it as opaque.
- Timestamps are milliseconds truncated to u32, matching `js/utils.js`.
- `HostFs` is synchronous. This is sufficient for native/headless and for a
  browser Worker with OPFS sync access handles. A main-thread async backend
  would need the `Step::Call` / `resume` wrapper described in
  `rust/arm9p/README.md`; all continuation state already lives in `Machine`.
- Stat mode is propagated from the host (`statSync().mode & 0o7777`); dirs get
  `DMDIR | mode`, files get `mode`. Host scripts/binaries can execute from
  `/v9fs`.

## Virtio detail that matters

Linux's 9p virtio client uses zero-copy scatter/gather in both directions:

- TWRITE: a 23-byte 9P header in descriptor 0, payload in following
  **readable** descriptors, then the writable reply header.
- TREAD: request header in descriptor 0, then a writable reply header and
  payload pages.

The original emulator read only descriptor 0 and wrote replies starting at
descriptor 1, and it read `flags`/`next` from the wrong offsets. `js/virtio.js`
now corrects the descriptor layout, walks the chain, gathers the full readable
request (using the TWRITE `count` at offset 19 and patching the 9P `size`), and
writes replies across the writable chain. See ADR 0006.

This is what makes 2 KiB/10 KiB/1 MiB guest writes correct; the Rust engine
itself is unchanged.

The used ring has only `QueueNum` (256) slots, so `consume_desc` must write
`used->ring[used->idx % QueueNum]` while storing the full 16-bit `used->idx`.
Using the raw index walks past the array and corrupts adjacent guest memory
after 256 completions (KI-8, observed as a clobbered `tty_struct`). Guarded by
`misc/virtio-usedring-test.js`.

## Time model

Guest-visible time has one source, `System.now_ns()`:

- **realtime** (default): monotonic host clock (`process.hrtime.bigint()`,
  `performance.now()`, `Date.now()` fallback).
- **deterministic** (`HEADLESS_DETERMINISTIC_TIME=1`, Node): instruction count ×
  1000 ns plus an idle fast-forward offset; no host clock on guest paths.

`DualTimer` stores `{start_ns, start_value}` per timer and interpolates
`Value1`/`Value2` on read (free-running, periodic, one-shot; prescale and
16/32-bit width). Deadlines come from `Load`/`Control`; realtime arms a host
timeout, deterministic polls at instruction boundaries and fast-forwards WFI to
the next deadline. `CLOCK_24MHZ` (the kernel's `sched_clock`) also derives from
`now_ns()`. The host-timed 250 ms debug snapshot is disabled in deterministic
mode so traces are comparable. See ADR 0007.

## CPU differential corpus

`eval/payloads/` holds freestanding static ARM binaries (raw syscalls, no libc)
built by the Docker image `armjs-payload-builder:py312`. `eval/payload_diff.py`
runs each under `qemu-arm` user mode (oracle) and in the guest from `/v9fs`,
comparing stdout and exit status; it writes `last_diff.json` and exits non-zero
on a mismatch. 15 payloads cover ALU/conditions, shifts, multiply/divide,
load/store, unaligned access, strings, recursion, structs/loops, bitfields,
shift boundaries, register ROR, user faults, splitmix64, and MOVW/MOVT. See
ADR 0008. The corpus is the acceptance gate for B16–B20.

## Guest clients

`rust/umpire-guest` is a `no_std` Rust staticlib (C ABI shim over
`vendor/umpire-livive-net/core`) linked into two freestanding ARM adapters:
`misc/umpire-guest.c` (canonical JSONL) and `misc/umpire-play.c` (menu). The
authority owns rules; the C clients only map keys/lines to intents and render
events/state. `misc/build-umpire-guest.sh` builds both.

## Fault policy

- Guest-visible faults: CP1/FPA (non-CP15) and `udf` throw `"UND"` → guest
  undefined-instruction vector; MMU permission/translation/domain faults throw
  `"PF"` with CP15 DFAR/DFSR/IFAR/IFSR → guest data/prefetch abort. A user
  process gets SIGSEGV/SIGILL instead of stopping the emulator.
- Host-fatal emulator limits: supersections, large pages, `SCTLR.A` alignment
  paths without DFSR status, and genuinely unimplemented instructions.

## Boot / teardown flow

1. `boot()` loads `Image-3.10.29` at `0x8000`, initrd at `0x800000`, DTB at
   `0x100`, sets `r2 = 0x100`, and starts the loop.
2. `/init` mounts procfs and `mount -t 9p -o trans=virtio armjs /v9fs`, then
   execs `sh`.
3. PID 1 is the shell. `exit` kills init → kernel panic; the harness detects
   the panic text and detaches.

## Eval architecture

`./eval.sh` runs fast checks, then `python3 -m unittest` discovers every
`eval/test_*.py`. The boot module boots once with `--9p` and a temp share, runs
`eval/guest_eval.sh` over 9P, parses `RESULT <name> PASS|FAIL` lines, asserts
them with `subTest`, checks host/share synchronization, and writes the serial
log to `eval/last_boot.log` (gitignored). The fast phase also runs the Rust 9P
tests, the wasm selftest, and the virtio used-ring unit test.

The root `Makefile` wraps the reproducible scenarios: `make check` (fast +
boot), `make scenarios` (deterministic/timer/KI-8), and `make external` (Docker
payload corpus + UMPIRE guest clients).
