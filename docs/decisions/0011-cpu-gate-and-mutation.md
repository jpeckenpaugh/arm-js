# 0011 — CPU payload gate + mutation negative control

**Status:** accepted (2026-12-06)
**Turn:** Sprint 4 / B22
**Related:** ADR 0008 (CPU differential corpus), ADR 0009 (reproducible gate)

## Context

The 2026-12-06 review synthesis named the same first finding from both
reviewers: CPU correctness was not in the default gate. All 15 payloads in
`eval/payload_diff.py` lived behind Docker in `make external`, so a green
`make check` was not a CPU-correctness statement. Two other findings mattered
for the fix:

- **The gate was not sensitive to breakage.** Passing payloads prove known
  classes work; they do not prove the gate would notice a semantic regression
  in an ALU, shift, load/store, or flag path.
- **The JS core is both subject and oracle** (`docs/fork-delta.md`). Pinning
  the fork delta records *what* changed, not whether the trace still detects
  a change.

The cheapest honest fix is to promote a fast payload subset into `make check`
and add a negative control that deliberately breaks the JS core and requires
the trace to notice.

## Decision

1. **Promote a CPU subset into the default gate.**
   - `eval/payload_diff.py --only ID[,ID...]` selects by payload name or
     prefix (`01,02,03,04,15`); an unknown id is a setup error (exit 2). With
     no `--only`, all 15 payloads still run exactly as before.
   - `make cpu-gate` runs payloads `01,02,03,04,15` (ALU/conditions, shifts,
     multiply, division, MOVT) with `--no-build --image $(PAYLOAD_IMAGE)`. It
     prints the selected ids and exits nonzero on any diff.
   - `make check` is now `fast eval cpu-gate`. `make fast`, `make eval`, and
     `make boot` remain Docker-free. `make check` therefore requires Docker
     and prebuilt `eval/payloads/build/` artifacts (`make payload-build` on a
     clean clone).
   - CI adds the same gate to the `boot` job, after building the corpus.
2. **Add a mutation negative control.**
   - `scripts/mutation_test.py` copies `js/*.js` to a temp dir, runs a
     deterministic early-boot trace (`ARMJS_JS_DIR`, deterministic time,
     300000-instruction stop, bounded `HEADLESS_MAX_SECONDS`), and requires
     two byte-identical baseline runs before mutating anything.
   - Twenty curated semantic mutations (file + exact substring) cover ALU
     add/sub/cmp, condition codes/flags, branches, LDR/STR, LSL/LSR/ASR/ROR,
     multiply, and `number64`. Each is applied to a fresh copy and the trace
     is compared with the baseline.
   - A mutation is killed when the normalized stdout+stderr differs or the
     process exits nonzero. The threshold is 18/20 (90%); survivors are
     reported with their first diff. `--list`, `--keep`, `--stop`,
     `--max-seconds`, and `--threshold` are supported.
   - `make mutation` runs it; it is deliberately **not** in `check` (runtime
     is ~28 s and it is diagnostic, not a correctness gate).
3. **Support an alternate JS directory.** `misc/headless.js` loads
   `js/*.js` from `ARMJS_JS_DIR` when set; all asset paths (image, initrd,
   dtb, wasm) still resolve from `ROOT`. Unset behavior is byte-identical to
   before (verified against a pre-change trace).

## Consequences

- `make check` now makes a narrow CPU statement: five payload classes agree
  with the `qemu-arm` oracle. It still does not cover the whole ISA; the
  mutation control makes the limited claim falsifiable rather than absolute.
- Docker is now a requirement of the green gate. Developers without Docker
  use `make fast` and `make eval`; `make ci-local` mirrors the Docker-free
  `fast` CI job. This is an intentional trade: correctness in the gate beats
  a gate that never boots a payload.
- The mutation baseline is environment-relative, not a committed golden. It
  compares the current tree against copies of itself in one process
  environment, so Node/macOS/Linux differences do not create false kills.
- The 300k-instruction window stops before much of the kernel; ASR by 32 or
  more with a negative value and ROR are not observed there (`asr_imm`
  executes twice, both non-negative; no ROR instruction executes). Those two mutants
  survive and are recorded as a coverage finding, not hidden by replacing
  them. A wider `--stop` can be used when investigating that gap.
- A mutant that hangs is bounded by `--max-seconds` (default 5); the missing
  stop metrics are themselves a diff, so the mutant is still killed.
- The CI job builds the corpus by tag (`armjs-payload-builder:py312`) and
  overrides `PAYLOAD_IMAGE` for the gate, because a locally built image has
  no `RepoDigest` to resolve by `@sha256:`. The digest remains the reproducible
  local reference; see `docs/fork-delta.md`.
- Mutations are copies; `js/` is never edited by the harness.
