# Third-Party Review — arm-js fork, 2026-12-06

**Reviewer:** Traditional Engineer (embedded / safety-critical / long-lived maintenance)
**Scope:** repository at `6895e13`, docs, eval suite, Rust 9P engine, virtio repairs, Makefile
**Method:** read the listed docs and sources; ran `./eval.sh --fast` (green) and
`cargo test --manifest-path rust/arm9p/Cargo.toml` (15/15 green). The full boot eval and
`make external` were not run; claims about them rest on docs and source.

## 1. Engineering maturity and risk posture

This is an unusually well-documented research fork. The defect records are the strongest
part: `docs/known-issues.md` and `docs/journal/2026-12-06-ki8-used-ring-wrap.md` state
symptom, repro, root cause, and — importantly — the hypothesis that was *disproved*.
ADRs 0001–0008 are short and decision-shaped, and the "ground vs air" split in
`HANDOFF.md` is exactly the honesty that prevents a project from eating its own press
release.

The risk posture is that of a well-run laboratory, not a release gate. There is no CI
configuration (no `.github/` workflow), no pinned Rust/Node toolchain, and the CPU work
repaired this week (`js/armv7-cpu.js`: shifts, `SMULL`, `MOVT`, DSP multiply, `PKH`,
`Number64.sub`) is validated only by the opt-in Docker corpus, outside `make check`. A
green `make check` says "the emulator still boots and 9P works"; it does not say "the
CPU is correct". The docs say this in places, but the top-line counts invite a stronger
reading.

Second structural risk: the "unchanged upstream oracle" is no longer unchanged. The
patches are individually justified, but they are edits to ES5 globals protected by
prose ("do not revert") rather than a tracked patch series — the highest-cost decision
in the tree for a five-year horizon.

## 2. Ten positive findings

1. **ADRs carry consequences, not just intent.** ADR 0006 records the wrong descriptor
   offsets (`flags` at 14, `next` at 12), the resulting guest-memory corruption, and the
   sizes now working (2 KiB/10 KiB/1 MiB). ADR 0007 records the `setTimeout` staircase
   and why virtual-only time was rejected. Reviewable rationale.

2. **The used-ring test is a genuine negative control.** `misc/virtio-usedring-test.js`
   drives 20 completions through an 8-slot ring and asserts slot reuse, "no writes past
   the used-ring array (first leak at -1)", and `0xffff -> 0` wrap; the journal says it
   fails on the old code. That is the right shape for a KI-8 regression.

3. **Fast checks are actually fast.** I ran `./eval.sh --fast`; roughly two seconds,
   covering cargo, the wasm self-test, and the virtio ring test. `cargo test` reports 11
   protocol and 4 fuzz tests passing. A sub-five-second local gate is a durable asset.

4. **The 9P engine is properly bounded.** `rust/arm9p/src/machine.rs` is a pure
   `handle(frame) -> Vec<u8>` machine; malformed frames return `Rerror`
   (`malformed_frame_is_rerror`, `unknown_fid_is_rerror_not_panic`). No I/O, timers, or
   JS leak into the protocol crate.

5. **The differential oracle guards its own drift.** `eval/payload_diff.py` verifies
   `oracle == manifest` before comparing the guest, so stale expectations fail loudly.
   The corpus found real defects (D1 shifts ≥32, D2 `SMULL` high word, D3 64-bit
   division), fixed and re-run to 15/15 (`results/2026-12-06-b10-payload-corpus.md` §8).

6. **Time was reduced to one source, and the reduction is documented.** ADR 0007 and
   `results/2026-12-06-b05-free-running-clock.md` describe `System.now_ns()`, the
   deterministic mode (`n_instructions × 1000 ns`), the `CLOCK_24MHZ` leak found by
   byte-comparing four runs, and the resulting `PC=0xc00a83f8`.

7. **The eval checks host state, not only guest chatter.** `eval/test_boot.py` asserts
   the host sentinel survives and that guest-created files are removed from the share,
   catching "guest printed PASS but did nothing".

8. **The Makefile is a real entry point.** `make help` enumerates `check`, `scenarios`,
   `external`, `determinism`, `ki8`, and the Docker targets; `make check` is the
   documented gate. Preferring this over `/tmp` drivers is the right lifecycle call.

9. **Corrections are recorded, not quietly overwritten.** `known-issues.md` explicitly
   corrects an earlier misattribution: static glibc fails because the stock kernel has
   `CONFIG_KUSER_HELPERS=n`, not an MMU bug. Self-correction with evidence is rare.

10. **Research claims are quarantined.** `docs/frontier/README.md` calls itself "a
    coordinate system, not a claim of truth"; `HANDOFF.md` separates ground from analogy,
    and the ARMv6 initiative is proposal-only with a failed M0 gate.

## 3. Ten recommendations, in priority order

1. **Put `make check` under CI with a pinned toolchain.** There is no workflow file. Add
   `.github/workflows/ci.yml` running fast checks, the trace test, and the boot eval,
   with `rust-toolchain.toml` and pinned Node/Python. *Acceptance:* reverting the
   used-ring modulo turns CI red; a fresh clone is green.

2. **Make the qemu payload corpus a required or nightly gate, image pinned by digest.**
   CPU correctness currently rests on `make external`. Pin
   `armjs-payload-builder:py312` by `@sha256:` and run `payload_diff.py` in CI.
   *Acceptance:* a one-line shift regression fails the job.

3. **Create a fork-delta manifest for `js/` with a covering test per deviation.**
   Enumerate every intentional edit (virtio chain, used-ring wrap, CP1/UND, LDRT, MOVT,
   DSP multiply, PKH, Number64 borrow, SP804), each mapped to a test or payload.
   *Acceptance:* a script fails if a hunk is absent or a patched function is untested.

4. **Pin and record build inputs, not just source.** Add `rust-toolchain.toml`, an
   `engines` field or `.nvmrc`, a Python version note, and the Docker image digest.
   `eval.sh --json` already records versions; make those the contract. *Acceptance:*
   a clean-container rebuild reproduces the same version block and trace.

5. **Define the HostFs trust boundary and close the symlink escape.** `misc/rust9p.js`
   blocks `..` textually, but `statSync`/`readFileSync` follow symlinks; `TAUTH` is
   unsupported. Resolve with `realpath` and reject escapes, or document "never point
   this at `$HOME`". *Acceptance:* a symlink to a host file outside the share returns
   `EACCES` in a test.

6. **Replace whole-file read-modify-write in `ShareFs` or cap it explicitly.**
   `read`/`write` load the entire file per request, which is O(size) per 9P call and
   unbounded in memory. Use ranged handles or enforce a documented maximum.
   *Acceptance:* a 64 MiB read/write keeps RSS bounded and passes.

7. **Resolve the permanently skipped test.** `test_large_9p_seek` is skipped with a
   justification; better than hiding it, but a skip can rot. Run it nightly (it is the
   end-to-end form of `make ki8`) or delete it. *Acceptance:* no indefinite skip without
   an owner and a scheduled job.

8. **Generate the guest check list rather than duplicating it.** `EXPECTED` in
   `test_boot.py` and the `RESULT` emissions in `guest_eval.sh` are two hand-maintained
   lists; a mismatch can silently pass or disappear. Emit a manifest or assert set
   equality. *Acceptance:* an unmatched check fails in both directions.

9. **Add a performance and resource baseline before the Rust port.** Without a JS
   baseline, "Rust is faster" and "no regression" are unfalsifiable. Record boot time,
   instructions/sec, 9P throughput, and peak RSS. *Acceptance:* `make perf` writes JSON
   into `docs/results/`, compared with tolerances.

10. **Exercise the wasm unsafe boundary adversarially.** `rust/arm9p-wasm/src/lib.rs`
    uses `unsafe`, `from_raw_parts`, and `unwrap` on host replies. Test truncated or
    oversized `host_meta`/`host_readdir` payloads. *Acceptance:* malformed host responses
    yield an error code, never a trap; keep `#![forbid(unsafe_code)]` on the core.

## 4. Ten warnings and gotchas

1. **A green `make check` is not a CPU-correctness statement.** The payload corpus is
   opt-in and Docker-gated; the default gate boots one image. Different assurance levels.

2. **"Unchanged JS core" is now historical.** `js/armv7-cpu.js`, `js/virtio.js`, and
   `js/vexpress.js` carry substantial local patches; upstream merges will conflict,
   protected only by prose in `AGENTS.md` plus tests of varying coverage.

3. **Determinism is opt-in.** The default is wall-clock realtime; only
   `HEADLESS_DETERMINISTIC_TIME=1` is instruction-derived. The README row "Deterministic
   guest time | Works" is true but easy to over-read, and it does not make host duration
   reproducible.

4. **The container tag is mutable.** `armjs-payload-builder:py312` can be rebuilt from a
   different apt snapshot; "15/15 vs qemu-arm" is not reproducible from source alone.
   Pin the digest and record toolchain hashes.

5. **Nothing enforces the "green gate".** No CI, branch protection, or signed commits.
   The process depends on the current agent/human remembering to run it.

6. **Skipped tests are a leading indicator of rot.** A "documented skip" becomes
   "forgotten coverage" after two maintainers; keep the skip count visible and
   time-bounded.

7. **The share is not a sandbox.** Path containment is textual; symlinks can escape;
   `TAUTH` is unimplemented. Do not expose credentials or keys, and do not describe
   `/v9fs` as isolated.

8. **Committed guest blobs have no provenance manifest.** `Image-3.10.29`,
   `initramfs.cpio.lzo`, and `vexpress-armjs.dtb` have no checksum file or build recipe;
   claims like `CONFIG_KUSER_HELPERS=n` rest on documentation alone.

9. **The eval is tightly coupled to one 34-applet busybox.** `guest_eval.sh` depends on
   exact counts (`busybox --list | wc -l` = 34) and no `$((...))`. An image refresh will
   produce a broad red run; pin the initramfs hash.

10. **Vendor research submodules are unowned production dependencies.**
    `rust/umpire-guest` links `vendor/umpire-livive-net/core` and is built only under
    Docker. A submodule bump can break the guest client without touching this repo;
    assign ownership and a bump test.

## 5. What I would refuse to sign off on today

I would refuse any statement of the form "the emulator is correct" or "the CPU fixes are
regression-protected", because the only broad CPU oracle is outside the default gate and
no CI enforces it. I would refuse to call the counts (21 tests, 46/46 guest checks, 15/15
payloads) a durable release criterion until they come from an automated, pinned,
clean-room run. I would refuse to describe `/v9fs` as a security boundary, given the
symlink behaviour and absent authentication. And I would refuse to certify reproducibility
while the Rust/Node toolchains are unpinned and the payload image is referenced by a
mutable tag.

What I *would* sign off on is narrower and real: the 9P engine and its error handling,
the used-ring and descriptor-chain repairs with their targeted tests, the defect-record
discipline, and the deterministic-time design as a well-reasoned, honestly bounded
mechanism. The gap to "a gated, reproducible product" is mostly process work — CI, pins,
and a fork-delta inventory — worth doing before the Rust core port multiplies the
surface area.
