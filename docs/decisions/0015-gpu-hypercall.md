# 0015 — GPU hypercall (`syscall 400`) with a vendored deterministic GLES device

**Status:** accepted (native scope implemented 2026-12-08; B28d browser
renderer deferred-feasible)
**Date:** 2026-12-08
**Update (2026-12-11):** the renderer is now the published `ldlt-gles` 0.1.0
crate, consumed through the `lodolite-gles` package alias; the vendored tree
was removed. The decision below records the original vendoring rationale.
**Related:** [`../sprints/2026-12-08-gpu-appliance-sow.md`](../sprints/2026-12-08-gpu-appliance-sow.md),
B28, ADR 0014 (bare-metal UMPIRE), lodolite GLES profile `f64a596`.

## Context

The arm-rs appliance is a freestanding ARM ELF (`game-guest`) run by
`arm-run --baremetal` natively and by `arm-wasm` in the browser. The bare-metal
machine is flat 4 MiB RAM, a stack at `0x0020_0000`, and exactly three syscalls:
`read`, `write`, and `exit_group`. It has no MMU, no device tree, no MMIO
devices, and no interrupts. The accepted lodolite GLES profile (`f64a596`,
`poc/gles`) is a `no_std` + `alloc`, `#![forbid(unsafe_code)]` 2D capability
implementation with deterministic counters, `clear`, `draw_arrays`, textures,
framebuffers, and `read_pixels`.

The user wants to exercise that GPU inside the appliance and see a deterministic
result. We must choose a submission mechanism, a vendoring strategy, and an
order (native vs browser) without adding a device model or weakening the
existing gates.

## Decision

### 1. Submit through `SVC` as a hypercall, not MMIO

Add `SYS_GPU_SUBMIT = 400` to the existing bare-metal syscall seam. The guest
passes `cmd_ptr/cmd_len/fb_ptr/fb_len/width/height` in `r0..r5`; `arm-run`
validates the buffers, reads the command bytes from `FlatBus`, renders with
`lodolite-gles`, and writes the RGBA8 framebuffer back. Return `fb_len` or a
negative errno.

**Why:** the machine already traps every `SVC` to the host (`Trap::Syscall`),
and the host already owns guest memory access through bounds-checked
`read_bytes`/`write_bytes`. A hypercall is a deterministic request/response with
no new bus region, no interrupt or DMA semantics, and no MMU. It is testable as
a pure function and does not disturb the existing UMPIRE/game transcripts.

### 2. Vendor `lodolite-gles` source-only at `f64a596`

Copy `poc/gles/Cargo.toml` (minus dev-deps/examples) and `poc/gles/src/*.rs`
into `rust/lodolite-gles/`, with `VENDORED.md` recording the upstream commit,
MIT license, omitted files, local manifest edits, and refresh procedure.

**Why:** the source is available as a frozen tarball and at `f64a596`, while the
lodolite branch is not pushed to a remote we can pin as a submodule. Vendoring
gives a hermetic, Docker-free host build now. A later change can replace it with
a submodule once the branch is pushed; the `VENDORED.md` pin makes that a
mechanical swap.

### 3. Split the implementation into three small crates

- `rust/gpu-protocol` — `no_std`, no allocator: opcodes, caps, a fixed-capacity
  command writer (guest), and a pull parser (host). Single source of truth.
- `rust/gpu-device` — `no_std` + `alloc`: wraps `lodolite-gles`, validates and
  executes the stream, reads back RGBA8, maintains counters. No `std`, so the
  browser can reuse it.
- `rust/game-guest` — consumes `gpu-protocol` only; never links the renderer.

**Why:** the guest must not pull `lodolite-gles` into the ARM ELF, and the host
device must not be duplicated between `arm-run` and `arm-wasm`. A shared
protocol crate prevents opcode drift between the two implementation agents.

### 4. Native first; browser is a deferred, feasible follow-up

`arm-run` services syscall 400 with a lazy `GpuDevice`. The guest demo is menu
item 10: a 128×128 RGBA8 frame, a fixed scene (`CLEAR`, `RECT`, `ALPHA_RECT`,
`SPRITE`, `PRESENT`), a 32×16 ANSI truecolor preview, and an FNV-1a 64 frame
hash. `make gpu-check` builds the appliance, runs the scripted demo on
`arm-run --baremetal`, and asserts the pinned hash.

The browser path adds a static bump allocator to `arm-wasm`, reuses
`gpu-device`, and implements the same syscall. A 2026-12-08 spike compiled
`lodolite-gles` for `wasm32-unknown-unknown` with a bump allocator; the 128×128
probe produced a 20,411-byte `.wasm`. It is feasible, but it is not the
user-test gate and is scheduled as B28d.

### 5. Strict ABI and caps

`cmd_len` is 4..16 KiB and a multiple of 4; `width`/`height` are 1..256;
`fb_len` must equal `width*height*4`; the stream must end in exactly one
`PRESENT`. Errors are `-EFAULT`, `-EINVAL`, `-E2BIG`, `-EIO`, or `-ENOSYS` in
the existing ARM return register. 128×128 leaves ~556 KiB between the guest BSS
and the stack top.

## Consequences

- **Positive:** a real GPU demo on the Rust core with no new device model; a
  deterministic, hash-pinned gate; host-only tests are Docker-free; the browser
  path is unblocked by evidence rather than assumption; no `unsafe` in the host
  crates; the existing text games are untouched.
- **Cost:** a vendored copy to refresh; one new syscall and two new crates; a
  Docker/ARM-toolchain dependency for `make gpu-check` (same as `game-app`);
  the pinned hash must be re-pinned if the scene, sprite texture, or renderer
  changes.
- **Limits:** only the lodolite M0 2D subset; no GLSL, depth/stencil demo,
  multi-frame queue, or compute; one context per `(width, height)`; browser
  integration remains follow-up work.
- **Gate placement:** `gpu-device-test`/`gpu-protocol-test` go in `ci-local`
  (Docker-free); `gpu-check` goes in `check` (Docker). `make game-app-check`
  must stay green.
- **Not an MMU/device precedent:** this hypercall is an appliance seam, not a
  claim that the Rust core has a GPU device model. A future MMIO GPU would be a
  separate ADR and would need bus/IRQ semantics.

## Alternatives considered

1. **MMIO framebuffer/command registers.** Rejected: needs a new bus region,
   device state, and eventually interrupt/DMA semantics; the guest/host
   boundary becomes timing- and ordering-sensitive; harder to unit-test than a
   syscall. It also does not fit the current "flat RAM + SVC" machine.
2. **Submodule now.** Rejected: the lodolite branch is not pushed to a remote
   that can be pinned; a submodule would make the host build depend on network
   availability and a second repository. Vendoring is reversible.
3. **Browser-first (`arm-wasm`).** Rejected for sequencing: it needs an
   allocator and wasm integration before the user can see anything. The spike
   shows it is feasible, so it is deferred, not blocked.
4. **Host-side JS rendering.** Rejected: duplicates the renderer, bypasses the
   Rust device, and makes the native and browser paths diverge.
5. **Duplicate opcode constants in guest and device.** Rejected: two agents
   editing two constant tables invites drift; a tiny shared `gpu-protocol`
   crate is cheaper.

## Artifacts

- `rust/lodolite-gles/**` (vendored at `f64a596`, `VENDORED.md`)
- `rust/gpu-protocol/**`
- `rust/gpu-device/**`
- `rust/arm-run/src/main.rs` (syscall 400)
- `rust/game-guest/src/gpu_demo.rs`, `rust/game-guest/src/lib.rs`
- `misc/game-app.c` (`guest_gpu_submit`)
- `scripts/gpu-check.py`, `Makefile` (`gpu-check`, `gpu-device-test`)
- `docs/sprints/2026-12-08-gpu-appliance-sow.md`
- `docs/results/2026-12-08-gpu-appliance.md` (implementation wave)
