# Vendored `lodolite-gles`

This directory is a source-only vendor of the deterministic lodolite GLES
capability profile used by the arm-rs GPU appliance (ADR 0015, B28).

## Pin

| Field | Value |
|---|---|
| Upstream repository | `jpeckenpaugh/lodolite-gpu-livive-net` |
| Upstream URL | <https://github.com/jpeckenpaugh/lodolite-gpu-livive-net> |
| Commit | `f64a596` |
| Upstream path | `poc/gles` |
| Vendored on | 2026-12-08 |
| License | MIT (upstream root `LICENSE` is governing) |

Frozen snapshot used for this vendor:
`/tmp/lodolite-gles-f64a596.tar.gz`.

## Copied files

- `Cargo.toml` (rewritten; see local manifest edits)
- `src/compute.rs`
- `src/debug.rs`
- `src/framebuffer.rs`
- `src/lib.rs`
- `src/object.rs`
- `src/pipeline.rs`
- `src/program.rs`
- `src/raster.rs`
- `src/texture.rs`

## Omitted files

These upstream files are deliberately not vendored:

- `tests/` (unit/integration coverage lives in the upstream repository)
- `examples/` (they reference `lodolite-raster` and report tooling)
- `[dev-dependencies]` and the `[[example]]` section in the upstream manifest
- any generated reports, `target/`, or lockfiles

## Local manifest edits

The copied `Cargo.toml` differs from upstream only by:

- removing `[dev-dependencies]` (`lodolite-raster` path);
- removing the `[[example]]` section;
- adding `license = "MIT"`.

The crate remains `#![no_std]`, `extern crate alloc`, and
`#![forbid(unsafe_code)]`. `src/` is treated as read-only after vendoring.

## Refresh procedure

1. Fetch the chosen lodolite commit and confirm it is the intended profile.
2. Compare the frozen source with the current copy:

   ```sh
   git -C <lodolite-checkout> archive <commit> poc/gles | tar -x -C /tmp/lodolite-refresh
   diff -ru /tmp/lodolite-refresh/poc/gles/src rust/lodolite-gles/src
   ```

3. Copy `poc/gles/src/*.rs` into `rust/lodolite-gles/src/` and re-apply the
   manifest edits above. Update the pin table in this file.
4. Run the host checks from the arm-rs root:

   ```sh
   cargo test --manifest-path rust/gpu-protocol/Cargo.toml
   cargo test --manifest-path rust/gpu-device/Cargo.toml
   cargo run --manifest-path rust/arm-run/Cargo.toml -- --gpu-selftest
   ```

5. If the refresh changes rendered bytes, re-pin the reference frame hash and
   record it in the result document. Do not silently update the gate.
