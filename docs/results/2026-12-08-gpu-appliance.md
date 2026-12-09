# 2026-12-08 — GPU appliance (B28 native)

**Status:** done (native). B28d browser renderer deferred-feasible.
**Branch:** `feature/gpu-appliance`
**Design:** [SOW](../sprints/2026-12-08-gpu-appliance-sow.md),
[ADR 0015](../decisions/0015-gpu-hypercall.md).
**Source renderer:** lodolite GLES profile `f64a596`, vendored under
`rust/lodolite-gles/` with `VENDORED.md`.

## What changed

- `SYS_GPU_SUBMIT = 400` in `rust/arm-run`: the guest passes six arguments in
  `r0..r5`; the host validates them, reads the command stream through the
  bounds-checked `FlatBus`, renders with `gpu-device`, and copies the RGBA8
  framebuffer back. Success returns `65536`; failures return a negative errno.
- `rust/gpu-protocol`: the single source of truth for the ABI, caps, opcodes,
  the fixed-capacity writer and the pull parser. `no_std`, no allocator.
- `rust/gpu-device`: one `lodolite-gles` context, solid/textured programs, an
  8×8 gem texture, command execution and readback. `no_std` + alloc, no
  `unsafe`.
- `rust/game-guest`: menu item **10) GPU demo**, a `sys6` C shim in
  `misc/game-app.c`, a 128×128 reference scene, a 32×16 ANSI truecolor
  preview, and an FNV-1a 64 frame hash. `ENOSYS` degrades cleanly.
- `Makefile`: `gpu-protocol-test`, `gpu-device-test`, `gpu-selftest`,
  `gpu-selftest-negative`, `gpu-app`, `gpu-check`, `gpu-check-negative`.
  `ci-local` runs the Docker-free host tests; `check` runs `gpu-check`.
- `rust/arm-wasm`: returns `-ENOSYS` for syscall 400 until B28d, so the
  browser menu item does not fault.

## Frozen frame

128×128, reference scene from `gpu_protocol::write_reference_scene`:

```text
CLEAR      (8, 10, 18, 255)
RECT       (0, 0, 128, 16, 24, 120, 128, 255)
RECT       (8, 24, 52, 88, 32, 40, 56, 255)
RECT       (68, 24, 52, 88, 32, 40, 56, 255)
ALPHA_RECT (16, 36, 36, 36, 220, 40, 180, 128)
SPRITE     (48, 48, 32, 32, 255, 220, 120, 255)
RECT       (8, 104, 112, 8, 80, 90, 110, 255)
PRESENT
```

Pinned hash: **`0x09bf7db223e17525`** (FNV-1a 64 over 65,536 RGBA8 bytes).
Host and guest produce it identically.

## Evidence

```sh
cargo test --manifest-path rust/gpu-protocol/Cargo.toml      # 13 passed
cargo test --manifest-path rust/gpu-device/Cargo.toml        # 6 passed
cargo run --quiet --manifest-path rust/arm-run/Cargo.toml -- --gpu-selftest
cargo run --quiet --manifest-path rust/arm-run/Cargo.toml -- --gpu-selftest-negative
make gpu-check                                                # PASS
make gpu-check-negative                                       # PASS, exit 2
make game-app-check                                           # PASS, unchanged 1-8 transcript
make ci-local                                                 # PASS (Docker-free)
```

`make gpu-check` output includes:

```text
GPU bytes=65536 frame hash 0x09bf7db223e17525
GPU OK
```

Three scripted `9\n\nq\n` runs produced the same hash; the ARM ELF SHA-256 is
`1247df83abc47f768a0b4947c3f0a45b4c2b8764b16796524dd196ece8097c9f`.

## Limits

- Native `arm-run` only. `arm-wasm` needs a static allocator and the same
  hypercall; this is B28d and not required for the native gate.
- The renderer is the lodolite M0 2D subset: clear, solid/alpha rects, one
  textured sprite, present. No GLSL, compute, depth/stencil, or multi-frame
  queue.
- One device context per `(width, height)`; a dimension change recreates it
  and accumulates counters.
- No instancing: each rect is a separate draw. Correctness first.
- The vendored renderer must be refreshed from lodolite when the upstream
  branch is pushed; see `rust/lodolite-gles/VENDORED.md`.
