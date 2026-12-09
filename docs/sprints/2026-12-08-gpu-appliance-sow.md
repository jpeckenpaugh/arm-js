# SOW — GPU appliance: `syscall 400` + a deterministic lodolite GLES device

**Date:** 2026-12-08
**Owner:** PM (agent); implementation split between a host-device agent and a
guest-appliance agent.
**Base:** `feature/gpu-appliance` from clean `main` (`d338085`).
**Design status:** proposal for PM/user acceptance. No implementation code is
part of this wave.
**Related:** [`../decisions/0015-gpu-hypercall.md`](../decisions/0015-gpu-hypercall.md),
[`../backlog.md`](../backlog.md) B28, lodolite GLES profile `f64a596`
(`poc/gles`, snapshot `/tmp/lodolite-gles-f64a596.tar.gz`).

## Objective

Give the freestanding ARM appliance a **guest-visible GPU** without adding an
MMU, MMIO devices, or a browser dependency. The guest submits a small
little-endian command stream through the existing `SVC` seam; `arm-run` renders
it with the accepted `lodolite-gles` capability profile and copies the resulting
RGBA8 framebuffer back into guest RAM. The guest then prints a deterministic
ANSI truecolor preview and a frame hash.

The native path is the user-test gate. The browser `arm-wasm` path is a
follow-up: feasibility is proven (see the browser verdict below), but it is not
required to land this change.

**End state:** `make gpu-check` builds the appliance, runs a scripted GPU demo on
`arm-run --baremetal`, and fails unless the pinned 128×128 frame hash matches.

## Non-goals

- A general GPU, GLSL compiler, or OpenGL ES conformance implementation. The
  device exposes the lodolite M0 2D subset only.
- MMIO framebuffers, interrupts, DMA, or a device tree binding.
- A browser renderer or WebGL/WebGPU integration. The guest renders its own
  ANSI preview; `arm-wasm` only needs to run the same `gpu-device` crate.
- Multi-frame queues, fences, async submission, or multiple contexts.
- Changing the existing text games, the referee, or `make game-app-check`
  transcripts.

## Architecture

```text
guest (ARM ELF, no_std)                         host (native std; later wasm no_std)
  menu item 10                                     arm-run --baremetal
    │                                               │
    │ build LE u32 commands (gpu-protocol)          │ syscall 400 (r7=400)
    ├────────── SVC #0, r0..r5 ────────────────────►│
    │                                               │ 1. validate r0..r5
    │                                               │ 2. read cmd bytes from FlatBus
    │                                               │ 3. gpu-device::submit
    │                                               │      └─ lodolite-gles Context
    │                                               │ 4. write RGBA8 back to FlatBus
    │◄────────── r0 = fb_len / -errno ──────────────┤
    │
    ├─ sample 32×16 grid → ANSI truecolor preview
    └─ FNV-1a 64 over framebuffer → `GPU frame hash 0x…`
```

The host never sees guest pointers as raw memory. `FlatBus::read_bytes` and
`write_bytes` are bounds-checked against the 4 MiB RAM; the device receives
copied slices.

## Frozen ABI

The syscall keeps the existing Linux-style register convention: `r7` selects
the call, `r0` is the result.

| Register | Argument | Units / range |
|---|---|---|
| `r0` | `cmd_ptr` | guest VA of the command stream |
| `r1` | `cmd_len` | bytes; multiple of 4; `4..=16384` |
| `r2` | `fb_ptr` | guest VA of the RGBA8 destination |
| `r3` | `fb_len` | bytes; must equal `width * height * 4` |
| `r4` | `width` | pixels; `1..=256` |
| `r5` | `height` | pixels; `1..=256` |
| `r7` | `400` | `SYS_GPU_SUBMIT` |

Return in `r0`:

| Value | Meaning |
|---|---|
| `fb_len` (positive) | Success; every framebuffer byte was written. |
| `-14` (`-EFAULT`) | `cmd_ptr..cmd_len` or `fb_ptr..fb_len` is outside RAM. |
| `-22` (`-EINVAL`) | Bad length/dimensions, malformed command, bad colour, rect out of bounds, missing or trailing `PRESENT`, or `fb_len != width*height*4`. |
| `-7` (`-E2BIG`) | `cmd_len`, `fb_len`, `width`, or `height` exceeds the caps. |
| `-5` (`-EIO`) | The renderer returned an error. |
| `-38` (`-ENOSYS`) | No GPU device is attached (browser until the follow-up). |

Validation order is part of the contract, so tests can assert the exact errno:
caps → length shape → dimensions → `fb_len` match → guest ranges → parse/render.

The guest ABI shim is a C `sys6` helper in `misc/game-app.c`:

```c
long guest_gpu_submit(unsigned int cmd_ptr, unsigned int cmd_len,
                      unsigned int fb_ptr, unsigned int fb_len,
                      unsigned int width, unsigned int height);
```

It loads `r0..r5` and `r7=400`, executes `svc #0`, and returns `r0` as `long`.
The Rust guest declares it `extern "C"` and passes `&CMD as *const u32 as u32`,
`CMD_LEN_BYTES`, etc.

## Command stream (frozen)

All words are little-endian `u32`. Colours are 0..255 per channel; the device
converts with `channel as f32 / 255.0`. Coordinates are pixels with a top-left
origin; `x + w <= width` and `y + h <= height`.

| Op | Name | Words | Encoding |
|---|---|---|---|
| `1` | `CLEAR` | 5 | `op, r, g, b, a` |
| `2` | `RECT` | 9 | `op, x, y, w, h, r, g, b, a` — solid, no blend |
| `3` | `ALPHA_RECT` | 9 | same shape; standard `SrcAlpha` / `OneMinusSrcAlpha` blend |
| `4` | `SPRITE` | 9 | `op, x, y, w, h, tr, tg, tb, ta` — built-in 8×8 gem texture, nearest, scaled to `w×h`, alpha-blended and tinted by `tr..ta` |
| `5` | `PRESENT` | 1 | `op`; must be the last word, exactly once per submit |

Rules:

- A submit is one frame: one or more draw commands followed by exactly one
  `PRESENT`. A missing `PRESENT`, a duplicate `PRESENT`, or any word after it is
  `-EINVAL`.
- `w == 0` or `h == 0` is `-EINVAL`; a rect outside the framebuffer is
  `-EINVAL` (no implicit clipping, so the encoder stays honest).
- The built-in sprite texture is generated deterministically by `gpu-device`
  (an 8×8 diamond with alpha), not uploaded by the guest. Changing it is a
  device-version change and must re-pin the hash.
- The device renders all commands, then `read_pixels(0, 0, w, h, fb)` and
  returns `fb.len()`. `PRESENT` increments the frame counter; it does not
  itself read back.

`rust/gpu-protocol` is the single source of truth for these constants and for a
fixed-capacity writer (guest) and pull parser (device). It is `#![no_std]` with
no allocator. `rust/gpu-device` must not duplicate the opcode values.

## Memory budget

The current `web/game-appliance.elf` (the same ELF used by `arm-run`) has:

| Region | Range | Size |
|---|---|---|
| text + data | `0x0001_0000..0x0004_1764` | ~203 KiB |
| BSS (includes the 1 MiB guest heap) | `0x0005_EA6C..0x0016_0004` | ~1.05 MiB |
| stack top | `0x0020_0000` | grows down |

New guest statics for the demo:

| Buffer | Size |
|---|---|
| `FB` 128×128 RGBA8 | 65,536 B |
| `CMD` 4096 × `u32` | 16,384 B |
| preview/format scratch | ≤ 4 KiB |
| **total** | **≤ 86 KiB** |

Worst case BSS ends near `0x0017_5004`, leaving ~556 KiB below the stack top.
The existing menu's largest stack frames are well under 16 KiB. The ABI cap of
256×256 (`256 KiB` framebuffer) would still fit, but the demo deliberately uses
128×128 for margin. The 4 MiB `FlatBus` is unchanged; the host-side lodolite
`Context` (surface + depth + stencil ≈ 150 KiB for 128×128) lives on the host
heap, not in guest RAM.

## Work packages and ownership

Stage 0 is a hard prerequisite for both implementation agents. It is small; the
PM should assign it before the parallel split. Agent **G** can start its menu/C
work in parallel because it does not touch the protocol crate.

| Stage | Owner | Editable paths | Deliverable | Acceptance |
|---|---|---|---|---|
| **0 — foundation** | H | `rust/lodolite-gles/**`, `rust/gpu-protocol/**`, `rust/gpu-device/Cargo.toml`, `rust/gpu-device/src/lib.rs` skeleton | vendored crate + `VENDORED.md`; protocol constants/writer/parser; device skeleton | `cargo test --manifest-path rust/gpu-protocol/Cargo.toml`; `cargo check --manifest-path rust/gpu-device/Cargo.toml` |
| **1 — host device** | H | `rust/gpu-device/**`, `rust/arm-run/src/main.rs`, `rust/arm-run/Cargo.toml`, `rust/arm-run/Cargo.lock` | `GpuDevice::new/submit/stats`; `arm-run` lazy device + syscall 400 + errno mapping + optional stderr stats | `cargo test --manifest-path rust/gpu-device/Cargo.toml`; `cargo run --manifest-path rust/arm-run/Cargo.toml -- --gpu-selftest` (host-only scene) |
| **2 — guest appliance** | G | `rust/game-guest/src/lib.rs`, `rust/game-guest/src/gpu_demo.rs`, `rust/game-guest/Cargo.toml`, `rust/game-guest/Cargo.lock`, `misc/game-app.c` | menu item 10; `sys6` shim; 128×128 demo; ANSI preview; FNV hash; graceful `-ENOSYS` | native scripted run prints `GPU OK` and the pinned hash; `make game-app-check` still green |
| **3 — gate/integration** | I/PM | `Makefile`, `scripts/gpu-check.py`, `docs/results/2026-12-08-gpu-appliance.md`, `docs/status.md`, `docs/backlog.md` status | `make gpu-check`; `make gpu-device-test`; `ci-local`/`check` wiring; evidence | `make gpu-check` green; 3× identical hash; negative hash mismatch fails |
| **4 — browser (deferred)** | H or B | `rust/arm-wasm/**`, `scripts/gpu-check.mjs`, `web/**` if needed | static bump allocator; syscall 400; wasm transcript | `make gpu-wasm-check`; same hash as native |

**H** = host-device agent, **G** = guest-appliance agent, **I** = integration
owner. Do not cross-edit another owner's paths; coordinate through the PM.

### Stage 1 details (host)

- `GpuDevice::new(width, height)` creates one lodolite `Context`, a solid
  program, a textured program, a reusable quad buffer/VAO, an 8×8 gem texture,
  and full-viewport state.
- `submit(&mut self, cmd: &[u8], fb: &mut [u8]) -> Result<u32, GpuError>`:
  validate lengths/dimensions, parse with `gpu-protocol`, dispatch each command,
  require `PRESENT`, `read_pixels`, return `fb.len()`.
- `GpuError` maps to the errno table; `lodolite_gles::Error` maps to `-EIO`.
- `arm-run` adds a lazy `Option<GpuDevice>` in `run_baremetal`; it creates the
  device on the first `400` and recreates it if `(width, height)` changes.
  Cumulative stats survive recreation. Keep `--baremetal` stdout unchanged by
  default; print stats only with `ARM_RUN_GPU_STATS=1` (stderr).
- No new `unsafe` in `gpu-device`, `gpu-protocol`, or the `arm-run` syscall
  path. The vendored `lodolite-gles` is already `#![forbid(unsafe_code)]`.
- Do not make `gpu-device` `std`: it must be `#![no_std]` + `extern crate alloc`
  so the browser follow-up can reuse it unchanged.

### Stage 2 details (guest)

- Add menu action `"10"` with label `"GPU demo"`, update the prompt to `1-10`
  (both the normal prompt and the invalid-choice message), and route
  `Some(b'9') => run_gpu_demo()` directly in `game_app_main`. No
  `GameChoice`/mode submenu is needed; the GPU demo has one frame, not a game
  mode. Keep `GameChoice` for the eight existing games.
- `rust/game-guest/src/gpu_demo.rs` owns the static `FB`/`CMD` buffers, the
  reference scene, the preview, and the FNV hash. Use `gpu_protocol::Writer`.
- Reference scene (128×128):

  ```text
  CLEAR      (8, 10, 18, 255)
  RECT       (0, 0, 128, 16, 24, 120, 128, 255)      header
  RECT       (8, 24, 52, 88, 32, 40, 56, 255)        left panel
  RECT       (68, 24, 52, 88, 32, 40, 56, 255)       right panel
  ALPHA_RECT (16, 36, 36, 36, 220, 40, 180, 128)     translucent overlay
  SPRITE     (48, 48, 32, 32, 255, 220, 120, 255)    tinted gem
  RECT       (8, 104, 112, 8, 80, 90, 110, 255)      footer
  PRESENT
  ```

- Call `guest_gpu_submit`. On success (`ret == FB_SIZE`), print a header, a
  32×16 ANSI truecolor preview sampled at each cell's centre pixel, then
  `GPU bytes=65536 frame hash 0x…`. Print `GPU OK` on its own line for the
  scripted check. On `-ENOSYS`, print `GPU unavailable (ENOSYS)` and return to
  the menu; on other negative values, print the errno and return.
- The preview is integer-only. Do not introduce `f32`, 64-bit division, libc,
  or instructions outside the subset the existing games already exercise on
  `arm-core`. Reuse `umpire_core::Fnv1a64` (already a `game-guest` dependency)
  for the frame hash if convenient; it is the same 64-bit FNV-1a.
- Prompt `Press Enter to return`; scripted input is `9`, Enter, `q`.
- Rebuild the committed browser asset: `make game-app` (or `make web`) copies
  the fresh `share/game-appliance` to `web/game-appliance.elf`; commit that
  updated ELF so the browser and `make game-app-check` see menu item 10.

### Stage 3 details (gate)

- `scripts/gpu-check.py`:
  - builds/uses `share/game-appliance` (the `Makefile` target depends on
    `game-app`, which runs `misc/build-game-app.sh`);
  - writes the scripted input, runs `arm-run --baremetal … --max-steps
    50000000`;
  - strips ANSI/OSC sequences (same regex as `scripts/game-app-check.mjs`);
  - asserts exit 0, `GPU OK`, and the exact `GPU frame hash 0x…`;
  - on mismatch, prints expected/observed, the first 8×4 preview rows, and the
    stderr tail;
  - supports `--hash` and `--negative` (feed a deliberately wrong hash and
    require failure) to prove the gate is sensitive.
- `Makefile`:
  - `gpu-device-test: cargo test --manifest-path rust/gpu-device/Cargo.toml`
    and the protocol test; add to `ci-local` (Docker-free).
  - `gpu-check: game-app` then `python3 scripts/gpu-check.py …`; add to
    `check` (which already needs Docker).
  - Document in `make help`.
- Do **not** add `gpu-check` to `ci-local`: it needs Docker and the ARM
  cross-toolchain, exactly like `game-app`/`cpu-gate`. `ci-local` gets the cheap
  host tests and the existing `arm-run-check` (which now compiles the vendored
  crate and `gpu-device` as dependencies).
- `make game-app-check` must remain green unchanged; adding menu item 10 must
  not disturb the 1–8 transcript assertions.

## Vendoring mechanics

- Source: lodolite `f64a596` (`poc/gles`), or the frozen tarball
  `/tmp/lodolite-gles-f64a596.tar.gz`. The source repo is MIT; the root
  `LICENSE` is the governing text.
- Copy only `poc/gles/Cargo.toml` and `poc/gles/src/*.rs` to
  `rust/lodolite-gles/`. Omit `tests/`, `examples/`, `dev-dependencies`, and the
  `[[example]]` section (its `lodolite-raster` path does not exist in this
  tree). Add `license = "MIT"` if the copied manifest lacks it.
- Add `rust/lodolite-gles/VENDORED.md`: upstream URL, commit `f64a596`, date,
  source path `poc/gles`, MIT license, copied/omitted files, local manifest
  edits, and the refresh procedure (`git archive` or copy, diff, run the host
  tests). Treat `src/` as read-only after stage 0.
- The arm-rs root has **no Cargo workspace** (`ls Cargo.toml` fails; each crate
  is standalone, and `game-guest` carries `[workspace]`). New crates are
  standalone too. Do not add a root workspace in this change.
- `Cargo.lock`: `rust/arm-run/Cargo.lock` gains `gpu-protocol`, `gpu-device`,
  and `lodolite-gles` path entries; `rust/game-guest/Cargo.lock` gains
  `gpu-protocol`. Commit both. Do not commit a lockfile or `target/` inside the
  vendored crate.
- Host compilation must not need Docker: `cargo check/test` on
  `gpu-protocol`, `gpu-device`, and `arm-run` is enough. The ARM staticlib and
  Docker link remain only in `game-app`/`gpu-check`.
- No new link flags: `misc/build-game-app.sh` already links `misc/game-app.c`
  plus `libgame_guest.a`. The new `guest_gpu_submit` lives in the C file, and
  `gpu-protocol` is compiled into the staticlib. The existing
  `-march=armv7-a -mfloat-abi=soft -nostdlib` line is unchanged.

## Determinism

- No host time, RNG, threads, or unordered iteration reaches the device. The
  command order is the guest's fixed emit order.
- lodolite uses explicit `f32` operations and no FMA; the device does not
  introduce `f32` math beyond colour conversion. The hash is over final RGBA8
  bytes, so compiler/architecture differences only matter at rounding
  boundaries.
- Verify by running `make gpu-check` three times; all hashes must match. If a
  cross-architecture mismatch appears (native arm64 vs CI x86_64), record it in
  the result doc and either pin per-arch or quantize the scene before hashing;
  do not weaken the gate silently.
- `ARM_RUN_GPU_STATS=1` is stderr-only and must not change guest output.

## Acceptance commands

```sh
# Docker-free host checks
cargo test --manifest-path rust/gpu-protocol/Cargo.toml
cargo test --manifest-path rust/gpu-device/Cargo.toml
make arm-run-check

# Native appliance gate (needs Docker + armv7-unknown-linux-gnueabi)
make gpu-check
make game-app-check

# Regression / determinism
make ci-local
make gpu-check   # ×3, identical hashes
make gpu-check GPU_EXPECT_NEGATIVE=1   # must fail loudly

# Browser follow-up (deferred, not part of this acceptance)
make gpu-wasm-check
```

`make gpu-check` success line (shape):

```text
GPU OK
GPU bytes=65536 frame hash 0x<16 hex digits>
gpu-check: ok 0x<16 hex digits>
```

## Design validation (2026-12-08)

Checked before writing this SOW:

- **Toolchain:** `docker image inspect armjs-payload-builder:py312` succeeds;
  `rustup target list --installed` includes `armv7-unknown-linux-gnueabi`.
- **Native baseline:** `cargo build --manifest-path rust/arm-run/Cargo.toml`,
  then `printf 'q\n' > /tmp/quit.txt` and
  `arm-run --baremetal web/game-appliance.elf --input /tmp/quit.txt` exits 0
  and prints the menu. The same `--baremetal` path can run the GPU demo.
- **ELF layout:** `web/game-appliance.elf` has text/data at
  `0x0001_0000..0x0004_1764` and BSS at `0x0005_EA6C..0x0016_0004`; the 1 MiB
  guest heap is inside that BSS. The budget in §"Memory budget" is derived from
  these headers.
- **Host renderer:** a throwaway crate depending on the vendored
  `lodolite-gles` created a 128×128 `Context`, cleared it, drew a solid quad,
  called `read_pixels`, and hashed the result. Three runs produced the same
  `0x780f892a73f1c325` (spike scene, not the demo scene); counters were
  identical.
- **Wasm:** the same spike compiled for `wasm32-unknown-unknown` with a static
  bump allocator to a 20,411-byte `.wasm` (`opt-level="s"`, LTO,
  `panic="abort"`). This is the evidence for the browser verdict, not a
  commitment to stage 4.
- **Workspace:** the arm-rs root has no `Cargo.toml`; crates are standalone.
  `rust/game-guest` opts out with `[workspace]`. No lockfile or workspace
  surgery is needed beyond updating the two consuming crates.
- **ABI:** `arm-core` reports `SVC` as `Trap::Syscall(imm)` without committing
  state; `arm-run` already dispatches on `r7` and resumes at `PC+4`. `r0..r5`
  are free for a six-argument call; `r6` is unused.

## Risks and mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| Docker image or ARM target missing | `gpu-check` cannot build the appliance | Fail with the exact install command; keep host tests in `ci-local`; mark `blocked-external` only if the environment is truly unavailable. Both were verified present on 2026-12-08. |
| Guest BSS growth collides with the stack | Guest fault | 128×128 + 16 KiB cmd is ≤ 86 KiB; assert BSS end < stack top in the result doc; ABI caps dims at 256×256. |
| lodolite f32 differences across architectures | Hash mismatch in CI | No FMA; hash RGBA8; run 3× and on CI; pin per-arch only with a documented result. |
| Vendored code drift | Silent renderer change | `VENDORED.md` pins `f64a596`; stage 0 freezes `src/`; refresh is a separate change with a hash re-pin. |
| `gpu-protocol` and device diverge | Bad commands / wrong errno | Single shared crate; parser tests cover every op, truncation, bounds, duplicate/missing `PRESENT`. |
| Browser scope creep | Delays the user gate | Native first; stage 4 is explicitly deferred. The wasm spike in the browser verdict proves it is feasible, not required. |
| Guest instruction subset | `arm-core` trap | Guest demo is integer-only and reuses patterns from the existing games; `make gpu-check` runs on `arm-core` and fails loudly on a trap. |

## Browser verdict (stage 4)

**Feasible, deferred — not blocked.** Validation performed on 2026-12-08:

- `lodolite-gles` (`no_std` + `alloc`) compiles for `wasm32-unknown-unknown` with
  a static bump allocator.
- A 128×128 clear + solid quad + `read_pixels` + FNV-1a probe built to a
  **20,411-byte** `.wasm` with `opt-level="s"`, LTO, `panic="abort"` (dead-code
  elimination drops the unused compute/debug modules).
- Host rendering of the same scene produced the same hash on three consecutive
  runs.

Integration work for stage 4: add `extern crate alloc` + a 2 MiB static bump
allocator to `rust/arm-wasm`, depend on `gpu-device`/`gpu-protocol`, service
syscall 400 with `ram_read`/`ram_write`, and add a Node check. Because the bump
allocator does not reclaim, create one device for the first `(width, height)`
and return `-EINVAL` on a later dimension change (the demo is fixed at 128×128).
The wasm heap adds ~2 MiB to the current ~4.5 MiB static footprint; still well
within browser limits. Because the guest prints its own ANSI preview, no JS
renderer is needed.

## Recommendation

Accept ADR 0015 and start with **stage 0 + stage 1 (host)** and **stage 2
(guest menu/C)** in parallel after stage 0. Gate on `make gpu-check` at 128×128
with a pinned hash. Land the browser follow-up only after the native gate is
green and the user has exercised the appliance.
