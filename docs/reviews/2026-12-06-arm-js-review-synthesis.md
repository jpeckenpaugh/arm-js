# Third-party review synthesis — arm-js fork, 2026-12-06

**Author:** Orchestrator (synthesis of two independent reviewer subagents)
**Scope:** repository `main` at `6895e13`, docs, eval suite, Rust 9P engine,
virtio repairs, Makefile, UMPIRE submodule
**Inputs:**

- [`2026-12-06-arm-js-review-traditional-engineer.md`](2026-12-06-arm-js-review-traditional-engineer.md)
  — "Traditional Engineer": 20+ years enterprise/safety-critical, lifecycle and
  process lens.
- [`2026-12-06-arm-js-review-experimental-academic.md`](2026-12-06-arm-js-review-experimental-academic.md)
  — "Experimental Academic": modern AI/tooling, differential design and
  measurement lens.

**Method:** the two reviewers worked in parallel from the same reading list and
were not shown each other's output. Both ran cheap gates (`./eval.sh --fast`,
`cargo test --manifest-path rust/arm9p/Cargo.toml`); neither ran the full boot
suite or `make external`. This document merges their findings and records where
they converged, where they diverged, and a sequenced plan. It is not a fourth
independent review.

---

## 1. Why the convergence matters

Two reviewers with very different priors — one asking "can I maintain and
certify this for five years?", the other asking "what can I measure and
falsify?" — named the same eight risks without coordinating. That overlap is
the lowest-noise signal in this exercise. Treat the items in §2 as near-certain
rather than as one opinion.

The split in §3 is mostly about emphasis and sequencing, not about facts.

---

## 2. Shared findings (near-certain)

| # | Finding | Traditional framing | Academic framing |
|---|---|---|---|
| 1 | CPU correctness is not in the default gate | "A green `make check` is not a CPU-correctness statement" | "15/15 lives behind Docker in `make external`" |
| 2 | The builder image is mutable | Pin `armjs-payload-builder:py312` by digest | Reproducibility can drift silently |
| 3 | Determinism is scoped | Opt-in; default is wall-clock | Proven at 2M instructions, not full boot |
| 4 | Headline counts overstate coverage | Unconditional `ok` lines, indefinite skip | "46/46 is not coverage" |
| 5 | Nothing enforces the gate | No CI, no branch protection, unpinned toolchains | "`--fast` is not the gate" |
| 6 | The JS core is no longer an untouched oracle | Edits protected by prose, not a patch series | The core is both subject and oracle |
| 7 | Submodule/guest-client coupling is unowned | A bump can break the client silently | Guest client gated by Docker, not 28/28 |
| 8 | There is no performance baseline before the Rust port | "Rust isn't slower" is unfalsifiable | Needs p50/p95 table with a regression threshold |

The shared one-line warning, in each reviewer's words:

> "A green `make check` is not a CPU-correctness statement." — Traditional
>
> "15/15 is a closed world — it measures known classes, not the ISA." — Academic

Together: the project's confidence is narrower than its summary numbers imply,
and the cheapest fix is not more features — it is pinning the environment and
adding falsification (mutants, fuzz, negative controls) to the gates that
already exist.

---

## 3. Where they diverge

### Traditional Engineer — make the claims durable

Center of gravity: lifecycle, process, operational risk. Recommendations:

- CI with pinned toolchains and branch protection; fork-delta manifest mapping
  every `js/` deviation to a covering test.
- `realpath`-based containment for the 9P share (`misc/rust9p.js` blocks `..`
  textually, but `statSync`/`readFileSync` follow symlinks; `TAUTH` is
  unsupported).
- Replace `ShareFs` whole-file read-modify-write (O(size) per 9P call,
  unbounded memory) or cap it explicitly.
- Adversarial tests for the wasm `unsafe` boundary
  (`rust/arm9p-wasm/src/lib.rs`).
- Generate the guest-check list from one source instead of maintaining
  `EXPECTED` and `RESULT` emissions by hand.
- Provenance/checksums for committed `Image-3.10.29`, `initramfs.cpio.lzo`,
  `vexpress-armjs.dtb`.

Reviewer position: **would refuse to certify** "the emulator is correct,"
"the CPU fixes are regression-protected," or that `/v9fs` is a security
boundary, until CI, pins, and a delta inventory exist.

### Experimental Academic — attack the claim and publish rates

Center of gravity: measurement, epistemics, differential design. Recommendations:

- Mutation-test the CPU gate (seed 20 semantic mutations; require ≥18 killed).
- A randomized instruction-encoding differential fuzzer vs `qemu-arm`.
- Corpus diversity across `-O0/-O2/-Os` with per-binary code-sequence hashes.
- Full-boot deterministic replay and an explicit determinism envelope
  (instruction budgets × host load × Node versions).
- A determinism **negative control**: inject `Date.now()` on a guest-visible
  path and prove the check fails.
- JS-vs-Rust 9P differential fuzz on identical frames.
- Strengthen weak guest predicates (real `wait` status, specific `dmesg`
  substrings, falsifiable loop output).
- Publish a performance baseline before the Rust core (boot time,
  instr/sec, 9P MiB/s, p50/p95).

Reviewer position: the single highest-information next experiment is the
randomized encoding fuzzer; the falsifiable prediction is that a
register-specified shift type 3 divergence appears within the first 100,000
generated data-processing encodings, because no payload exercises
`decode_reg_shift` → `SRType_RRX`.

### The tension, stated plainly

The traditionalist wants to **freeze and gate** what exists; the academic wants
to **attack and measure** it. These are complements: fuzzing and mutation only
mean something once the environment is pinned and the gate is enforced. The
traditionalist's first two recommendations are the prerequisite for the
academic's experiments.

---

## 4. Merged priority plan

Sequenced so each step makes the next trustworthy.

1. **Pin the build world.** CI running fast checks + boot eval;
   `rust-toolchain.toml`; Node/Python pins; Docker image by `@sha256:`.
   _(Traditional #1/#2/#4.)_
2. **Bring CPU correctness into the gate.** Promote 3–5 payloads (or a cached
   result) into `make check` / CI. _(Traditional #2, Academic #7.)_
3. **Add negative controls.** Mutation suite for the corpus; determinism
   perturbation test. Turns "green" into "sensitive to breakage."
   _(Academic #1/#5.)_
4. **Inventory the fork delta.** Manifest every `js/` patch → covering test,
   making the oracle-vs-subject tension explicit. _(Traditional #3.)_
5. **Fuzz the gap.** Instruction-encoding differential fuzz; `-O0/-O2/-Os`
   corpus diversity; JS-vs-Rust 9P frame fuzz.
   _(Academic #2/#3/#9.)_
6. **Harden the host seam.** Symlink containment/`realpath`, bounded
   `ShareFs` I/O, wasm `unsafe` malformed-input tests.
   _(Traditional #5/#6/#10.)_
7. **Establish the baseline.** Boot time, instr/sec, 9P MiB/s, peak RSS,
   p50/p95 in `docs/results/`; full-boot deterministic replay and a
   determinism envelope. _(Both; Academic #4/#6/#10.)_
8. **Close the rot vectors.** Generate the guest-check list; time-box or
   nightly-run `test_large_9p_seek`; provenance manifest for committed guest
   blobs. _(Traditional #7/#8/#9; Academic #8/#9.)_

Steps 1–2 are prerequisites. Step 3 is the highest leverage per unit effort:
it makes every existing gate honest without adding new test surface.

---

## 5. What both would not sign off on

- "The emulator is correct" — the broad CPU oracle is outside the default gate.
- The current counts as a durable release criterion — they are not produced by
  an automated, pinned, clean-room run.
- `/v9fs` as an isolated boundary, given the symlink behaviour and absent
  authentication.
- Reproducibility while toolchains are unpinned and the payload image is a
  mutable tag.

What both *would* sign off on is narrower and real: the 9P engine and its
error handling, the used-ring and descriptor-chain repairs with their targeted
tests, the defect-record discipline, and the deterministic-time design as a
well-reasoned, honestly bounded mechanism.

---

## 6. Meta-note

Neither reviewer disputed the engineering *record*; both disputed only what the
record is allowed to certify. The documentation was strong enough that two
outside lenses found the same seams without being pointed at them. That is
consistent with the "ground vs air" discipline in `HANDOFF.md`: the durable
artifact is the habit of turning conversation into commits, tests, and goldens,
and the honest boundary is the one drawn between verified and proposed.

The gap to "a gated, reproducible product" is mostly process work — CI, pins,
and a fork-delta inventory — worth doing before the Rust core port multiplies
the surface area.

---

## Provenance

- Reviewer subagents: `ses_db22d81f8ffeCE0zlrcYbglg0U` (Traditional Engineer),
  `ses_db22d81f8ffdaoQB5cM9wyAqNa` (Experimental Academic).
- Model family: DeepSeek V4.1 Flash 1017 (`opencode-go` /
  `deepseek-v4.1-flash`), same family for both reviewers and this synthesis.
- Harness: OpenCode, parallel subagents, read-only review.
- This synthesis is derived from the two files in this folder; if it conflicts
  with a pushed commit, test, or golden transcript, believe those instead.
