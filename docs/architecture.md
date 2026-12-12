# Architecture

## Goal

Run the arm-js guests headlessly, expose a host directory over 9P, and port
the JavaScript components to Rust behind differential gates. The 9P server is
Rust; `ldlt-arm-core` + `ldlt-arm-devs` boot Linux 3.10.29 and 3.19.8 on the
Rust CPU, run the freestanding UMPIRE client bare-metal, and drive the wasm32
game appliance and Linux console in the browser.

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
        rust/arm9p-wasm  ──handle_request──►  ldlt-arm9p `Machine`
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
attaches `Rust9p`. The upstream JS browser path is broken because
`window.webkitStorageInfo` was removed from Chrome. The Rust 3.19 browser
console bypasses it: `/linux/` uses `ArchiveFs` over a packed `v9fs.bin`
(read-only), with `DemoFs` as the fallback.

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

`ldlt-arm9p` is a pure request/response state machine:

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
  `ldlt-arm9p/README.md`; all continuation state already lives in `Machine`.
- Stat mode is propagated from the host (`statSync().mode & 0o7777`); dirs get
  `DMDIR | mode`, files get `mode`. Host scripts/binaries can execute from
  `/v9fs`.

## Rust core path

`ldlt-arm-core` is the first slice of the CPU port. It is `no_std`,
`#![forbid(unsafe_code)]`, and pure: `Bus` for memory, `Host` for time, `Cpu`
for architectural state, and `step()` returning `Trap` on unsupported input.
It covers the A32 subset exercised by the UMPIRE client, the B16
micro-programs, CP15/MMU, exceptions, and the Linux boot paths, and compares
against the JS core per step.

`rust/arm-run` is the std harness. It has three modes:

- `--check` / default: load the boot blobs (image, initrd, DTB) and validate
  them without running Linux.
- `--boot`: boot Linux 3.10.29 or 3.19.8 against `arm-devs` (PL011, GIC,
  SP804, sysregs, virtio-9p). Use `--image/--dtb/--initramfs` for the 3.19
  names; `--stop-at-shell` gates the prompt.
- `--baremetal FILE [--input FILE]`: parse an ELF32 `PT_LOAD` image, zero BSS,
  set `SP`, and run it with a three-syscall shim (`read`/`write`/`exit_group`).
  This is how `share/umpire-play` runs on the Rust CPU (`make umpire-core`).

## Browser machine

`rust/arm-wasm` is the same bare-metal machine for `wasm32-unknown-unknown`: a
static 4 MiB bus, ELF32 loader, and `read`/`write`/`exit_group` shim over
`arm-core`. `web/hypervisor.js` loads the real ARM `umpire-play` ELF, moves
stdin/stdout, and schedules bounded CPU slices; it contains no game rules. The
site is deployed from `web/` to <https://arm-rs.livive.net/> by
`.github/workflows/pages.yml`; `make web` rebuilds the module and assets, and
`make web-check` runs the headless transcript.

`rust/arm-linux-wasm` is the Linux sibling: the same A32 core plus the VExpress
machine and `lterm`, compiled into one wasm32 module. It boots the 3.19.8 image
with 64 MiB RAM, streams `ttyAMA0` into the terminal, and serves `/v9fs` from a
packed `ArchiveFs` (`web/linux/v9fs.bin`) or the built-in `DemoFs`.
`web/linux/` is the `/linux/` page; `make linux-wasm` stages it and
`make linux-wasm-check` boots it headlessly.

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
ADR 0008. A 5-payload subset runs in `make check` (`make cpu-gate`); all 15
run in `make payload-gate`, which is required on push in CI. `arm-core` also
has a per-step JS micro-oracle differential (`make arm-core-diff`) and a
bare-metal qemu-arm differential for the UMPIRE client
(`make umpire-core-check`).

## Guest clients

`rust/umpire-guest` is a `no_std` Rust staticlib (C ABI shim over the published
`ldlt-umpire` crate) linked into two freestanding ARM adapters:
`misc/umpire-guest.c` (canonical JSONL) and `misc/umpire-play.c` (menu). The
authority owns rules; the C clients only map keys/lines to intents and render
events/state. `misc/build-umpire-guest.sh` builds both. Both run in the Linux
guest; `umpire-play` also runs bare-metal on `arm-core`
(`make umpire-core`, `make umpire-core-check`).

## Two-player referee and appliance menu

`rust/game-core` is a `no_std` two-player referee over published game
contracts. `Referee<G>` owns seats, phases, the append-only log, and the hash;
the `Game` trait owns rules, views, and state. UMPIRE 2P is simultaneous/hidden
(the referee holds both moves and never broadcasts a pending move); Checkers 2P
is alternating/open (published `ldlt-checkers` 0.1.0). The rules engines for
Checkers, Chess, and Minesweeper now come from crates.io. The compile-time
registry selects a game by contract.

The contract also carries an `ActionSpec` table and a state-conditioned
`ActionSet`: each game publishes the valid actions for the current seat/phase
(UMPIRE moves or New/Menu; Checkers legal hops or New/Menu). The text client and
browser render the same set. The guest emits it as a hidden OSC manifest, so the
browser shows only valid buttons; free text is a debug escape hatch.

Theseus is the first Tier-A port under this protocol: a 1P 5×5 maze with four
direction actions, a text board, manual ↔ Autopilot/Step/Take-control switching,
and the same contract/action/OSC path. The view includes the relay memory.

Lokarta is the first `alloc`-using solo port: vendored `textcore`, a 1 MiB bump
allocator in the ARM guest, dynamic action sets, and a guest-owned sidecar-art
renderer (logo, portraits, scenes, creatures, numbered actions, trimmed log).
The presentation is compiled into `game-core`; no JSON parser or UI logic runs
in JavaScript.

Chess is a Tier-A 2P/open port (published `ldlt-chess` 0.1.0) with piece-first
action selection: the first action set is legal origin squares, then
destinations for the selected piece. The same adapter supports 1P vs the
deterministic search at the host layer. Minesweeper is a masked 1P cursor board
(published `ldlt-mines` 0.1.0), and Colour Cube is a seeded 1P 18-face-turn
puzzle (published `ldlt-color-cube` 0.1.0). The appliance menu selects a game
first, then a mode.

Byte-Y-Mice is a deterministic 15×19 tick-driven maze chase over the published
`ldlt-bym` crate: crumbs, cheese, shield/speed/boots,
and six creature behaviors with explicit friendly rules. Walls render as
`+`/`-`/`|` runs and the mouse is drawn as a heading arrow. The adapter
publishes direction/wait/jump actions plus a host-repeatable `step` action, a
hidden `_frame` action for a host clock to request presentation-only animation
frames, and a guest-owned deterministic crumb-seeking demo policy for
auto-play. Seed 42 is the hand-built demo; other seeds generate deterministic
mazes and layouts, with a seed action for a new board. Life loss runs a local
Try-again beat before the next tick. It is single-player only.

`rust/referee-cli` exposes the same authority over TCP or a shared-folder
maildir (`A/in`, `B/in`, `A/out`, `B/out`); `rust/player-cli` is the text
client. `rust/game-guest` + `misc/game-app.c` compile the text menu and games
into one ARM ELF (`share/game-appliance`, `web/game-appliance.elf`), which boots
to all nine games. No framebuffer or networking subsystem is involved;
`make referee-check`, `make game-app-check`, and `make world-maker-check` are
the gates. Lokarta: World Maker (game 9) is the generated-table RPG port and
needs the owner's `../lokarta` checkout for its oracle.

## Fault policy

- Guest-visible faults: CP1/FPA (non-CP15) and `udf` throw `"UND"` → guest
  undefined-instruction vector; MMU permission/translation/domain faults throw
  `"PF"` with CP15 DFAR/DFSR/IFAR/IFSR → guest data/prefetch abort. A user
  process gets SIGSEGV/SIGILL instead of stopping the emulator.
- Host-fatal emulator limits: supersections, large pages, `SCTLR.A` alignment
  paths without DFSR status, and genuinely unimplemented instructions.
- In `arm-core`, unsupported encodings return `Trap::Undefined` (never panic),
  and `SVC` returns `Trap::Syscall` to the host so a bare-metal runner can
  service `read`/`write`/`exit_group` without a mode switch.

## Boot / teardown flow

The JS boot path below and the Rust `arm-run --boot` path are both current.
The Rust path boots the same layout for 3.10 and 3.19 and vectors SVC/abort
traps back into the guest.

1. `boot()` loads `Image-3.10.29` at `0x8000`, initrd at `0x800000`, DTB at
   `0x100`, sets `r2 = 0x100`, and starts the loop.
2. `/init` mounts procfs and `mount -t 9p -o trans=virtio armjs /v9fs`, then
   execs `sh`.
3. The harness intercepts a bare `exit`/`logout` host-side and detaches
   cleanly; otherwise the guest would kill PID 1 (init is `sh`) and print a
   kernel panic.

## Eval architecture

`./eval.sh` runs fast checks, then `python3 -m unittest` discovers every
`eval/test_*.py`. The boot module boots once with `--9p` and a temp share, runs
`eval/guest_eval.sh` over 9P, parses `RESULT <name> PASS|FAIL` lines, asserts
them with `subTest`, checks host/share synchronization, and writes the serial
log to `eval/last_boot.log` (gitignored). The fast phase also runs the Rust 9P
tests, the wasm selftest, and the virtio used-ring unit test.

The root `Makefile` wraps the reproducible scenarios: `make ci-local`
(fork-delta + fast eval, Docker-free), `make check` (fast + boot + 5-payload
CPU gate; **needs Docker**), `make scenarios` (determinism + timer + KI-8),
`make mutation` (mutation negative control), `make determinism-envelope`,
`make arm-core-diff`, `make umpire-core`/`umpire-core-check`,
and `make external` (Docker payload corpus + UMPIRE guest clients).

`.github/workflows/ci.yml` runs the fast gate, the boot gate (including the
required 15-payload lane, determinism envelope/control, and bare-metal UMPIRE),
and a scheduled/`workflow_dispatch` external lane.
