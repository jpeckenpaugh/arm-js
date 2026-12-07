# 0009 — Reproducible gate: CI, pinned toolchains, fork-delta manifest

**Status:** accepted (2026-12-06)
**Turn:** Sprint 4 / B21
**Related:** ADR 0005 (scatter replies), ADR 0006 (descriptor chains),
ADR 0007 (guest time), ADR 0008 (CPU differential corpus)

## Context

The 2026-12-06 third-party review converged on one prerequisite before the
Rust CPU port multiplies the surface area: the project's evidence was not
reproducible from a clean clone, and nothing enforced the existing gates. Both
reviewers independently named the same gaps:

- no CI, so a green local `make check` was an anecdote;
- unpinned Rust/Node toolchains and a mutable `armjs-payload-builder:py312`
  tag;
- the `js/` core is both the subject under test and the historical oracle, but
  its intentional local patches were protected only by prose in `AGENTS.md`.

The cost is asymmetric. Pinning and a manifest are cheap now; debugging a
"passed locally" Rust-port regression against an unknown toolchain later is
expensive.

## Decision

1. **Pin the build world.**
   - `rust-toolchain.toml` pins `channel = "1.99.1"`, components `rustfmt` and
     `clippy`, and target `wasm32-unknown-unknown`. Cargo and CI read it.
   - `.nvmrc` pins Node `26.12.0`.
   - Python stays the system `python3` (stdlib `unittest`; no third-party
     dependencies were added).
   - The payload image is pinned by digest
     (`armjs-payload-builder@sha256:94694772…`) and recorded as
     `PAYLOAD_IMAGE_DIGEST` in the `Makefile` and in `docs/fork-delta.md`.
     `make image-digest` resolves the local tag's `RepoDigests`.
2. **Run the gate in CI.** `.github/workflows/ci.yml` has three jobs:
   - `fast` on every push/PR: fork-delta check + `./eval.sh --fast`;
   - `boot` after `fast`: `./eval.sh --boot` with a job timeout;
   - `external` on `workflow_dispatch` and a weekly schedule: the Docker
     payload differential and UMPIRE guest clients (`make external`), never
     `continue-on-error`.
3. **Mirror CI locally.** `make ci-local` runs the fork-delta checker and
   `./eval.sh --fast`; `CI_LOCAL_BOOT=1 make ci-local` adds `./eval.sh --boot`
   so the full gate is runnable without GitHub. `make check` remains the
   broader developer gate.
4. **Make the fork delta explicit.** `docs/fork-delta.md` inventories every
   intentional `js/` patch with a stable marker and a covering test/artifact.
   `scripts/check_fork_delta.py` (stdlib only) fails if a marker disappears or
   its artifact is deleted or no longer contains the relevant check.

## Consequences

- A clean clone has one documented toolchain: Rust 1.99.1, Node 26.12.0,
  payload image by digest. Drift is visible as a diff to a small text file.
- CI runners and local runs execute the same commands (`make ci-local` mirrors
  the `fast` job); a CI-only failure should be a real environment difference,
  not a different command.
- The `js/` oracle is now visibly a fork. Removing a patch intentionally
  requires editing the manifest, the checker, and the covering test together —
  that friction is the point.
- The digest pin does not cover the Docker daemon/kernel or the host OS. It
  pins the toolchain image content only.
- `make external` remains slow and off the fast path. CI runs it on a schedule
  and on demand, not on every PR.
- The workflow cannot be executed from this checkout; it is validated
  syntactically and by mirroring its commands in `make ci-local`. GitHub-side
  branch protection is still a repository setting, not code.
