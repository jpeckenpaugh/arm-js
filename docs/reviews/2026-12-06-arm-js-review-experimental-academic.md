# arm-js as an experimental artifact — third-party review

**Date:** 2026-12-06
**Reviewer stance:** experimental academic (measurement-first, differential design, agentic harnesses)
**Scope:** read-only review of `main` at `6895e13`; I ran `./eval.sh --fast` (measured: 0.29 s wall, green) and inspected the eval, payload, timer, and UMPIRE artifacts. I did not run the full boot suite or Docker.

## 1. Assessment

This fork is more interesting as a **measurement instrument** than as an emulator. The upstream JS core is deliberately left intact and used as an oracle (`docs/architecture.md`: “The harness is intentionally the *oracle*”), while the fork adds three observation surfaces: UART/boot traces, a `qemu-arm` user-mode payload diff, and the UMPIRE event hash. That is a genuine differential ladder: it turns “it boots” into localizable evidence.

The epistemics are strongest where failures were archaeologized. KI-1 is traced to a specific FPA instruction (`ee010190`) and a missing `LDRT` writeback (`docs/results/2026-12-06-ki1-sleep-fixed.md`); KI-8 is traced to a physical address (`0xd63cc0`, immediately past the used ring) and a `tty_struct` magic overwrite (`docs/known-issues.md`); MOVT is traced per instruction with `qemu -one-insn-per-tb -d in_asm,cpu` (`docs/journal/2026-12-06-movt-and-cpu-diff.md`). The free-running-clock result is also measured, not asserted: guest/host rate 1.0010–1.0021× over three runs, and 0 consecutive repeats in 50 `Value2` reads (`docs/results/2026-12-06-b05-free-running-clock.md`). I like that the docs repeatedly separate “ground” from “air” (`HANDOFF.md`) and label research notes as probes rather than claims.

The epistemics weaken at the boundary of the green gate. The headline CPU result — 15/15 payloads vs `qemu-arm` — is a **closed-world, author-curated corpus**, not ISA coverage. It is not in `./eval.sh` or `make check`; it lives behind Docker in `make external`. The determinism evidence is byte-identical at a fixed instruction budget (2,000,000), not full-boot determinism. And “46/46 guest checks” includes `ok fork_kill` (unconditional), `[ -n "$(dmesg)" ]`, and an empty `for` loop (`eval/guest_eval.sh`), so the count overstates behavioral coverage. None of this is fatal; the claims should be cited with their scope, which the best docs already do.

## 2. Ten positive things (specific, evidenced)

1. **The oracle boundary is real.** `misc/headless.js` loads the unmodified ES5 core with `vm.runInThisContext` and shims only browser edges; `docs/architecture.md` says the core is unchanged. Measured `./eval.sh --fast` is 0.29 s, so the cheap gate is genuinely cheap.
2. **The payload runner guards oracle drift.** `eval/payload_diff.py` loads `manifest.json`, computes `oracle_matches_manifest`, fails loudly if qemu and the manifest disagree, and exits nonzero on any mismatch. That is a better design than comparing guest output to a hand-edited golden.
3. **Per-instruction differential debugging exists.** `HEADLESS_PC_TRACE=LO:HI` plus qemu `-one-insn-per-tb -d in_asm,cpu` localized MOVT to `movt r1, #0x4149` giving `0x80005f1b` instead of `0x41495f1b` (`docs/journal/2026-12-06-movt-and-cpu-diff.md`). This is the highest-resolution evidence in the repo.
4. **Determinism is checked at multiple levels.** `misc/deterministic-check.py` compares stdout *and* the full host trace, and `eval/trace_test.py` also compares the terminal PC. That is how the remaining `CLOCK_24MHZ` wall-clock leak was found; four 2M-instruction runs ended at `PC=0xc00a83f8` byte-identically.
5. **The time model has measurements attached.** The 1.0010–1.0021× rate table and the 0/50 repeated-`Value2` claim (`results/2026-12-06-b05-free-running-clock.md`) are exactly the kind of numbers a reviewer can audit. The design also explicitly notes what it does *not* make reproducible: host wall duration.
6. **KI-8 has a fast synthetic regression.** `misc/virtio-usedring-test.js` wraps 20 completions through an 8-entry ring and asserts slot reuse, no overrun, and `0xffff -> 0` wrap; I saw it pass in the fast run. Root-cause evidence includes the physical address of the clobbered `tty_struct`.
7. **ADRs are short and decision-shaped.** `docs/decisions/0006` (descriptor chains), `0007` (guest time), and `0008` (payload corpus) each state context, alternatives, and consequences — including rejected alternatives. That is better than most project ADR hygiene I see in research repos.
8. **UMPIRE is a genuine contract-first authority.** The journal is observer state and never folded into the match hash (`vendor/umpire-livive-net/docs/ABI.md` §4), snapshots are versioned v2, and the guest client matches `0x48f2082f6ae60e09` (`docs/results/2026-12-06-umpire-guest-client.md`). The entangled/diverging distinction is operationalized, not just vocabulary.
9. **Guest faults are delivered, not fatal.** KI-9 converts MMU/`udf` faults into `SIGSEGV`/`SIGILL`; payload `13-faults.c` matches qemu’s raw wait status/signal (`0x0b`/`0x04`) and the shell survives. That is a real behavioral property, verified in the guest.
10. **Reproducibility is a first-class interface.** The root `Makefile` exposes `check`, `scenarios`, `external`, and `help`; `eval/runner.py` emits a versioned `armjs-eval-report/v1` with commit/versions/durations; `eval/forensics.py` writes `last_failure.md`.

## 3. Ten concrete recommendations (with acceptance metrics)

1. **Add mutation/negative controls to the CPU gate.** Seed 20 semantic mutations (e.g., swap ASR/LSR, invert carry, corrupt MOVT range) into a test build and confirm the corpus fails each expected payload. *Metric:* ≥18/20 mutants killed; 0 false passes; runtime < 30 s.
2. **Run a randomized instruction-encoding differential fuzzer.** Generate valid data-processing/load-store encodings, execute each in a freestanding harness under `qemu-arm` and in the guest, and compare R0–R15/CPSR/memory. *Metric:* 1,000,000 encodings, 0 unexplained diffs, with any diff classified by instruction class.
3. **Make corpus diversity explicit.** Build the 15 payloads at `-O0`, `-O2`, and `-Os` (and clang if available), record a code-sequence hash per binary, and diff all variants. *Metric:* 3×15 builds all match qemu; code-sequence hashes differ enough to prove the corpus is not one codegen path.
4. **Promote a full-boot deterministic replay.** Extend `misc/deterministic-check.py` to boot to `~ #`, run `sleep 1`, `wc -c`, and a 9P write under `HEADLESS_DETERMINISTIC_TIME=1`; compare UART, PC, and timer-event trace. *Metric:* 3 runs byte-identical; first-divergence PC recorded if not.
5. **Add a determinism negative control.** In a throwaway harness copy, inject a `Date.now()` read on a guest-visible path and verify the deterministic check fails at the expected trace line. *Metric:* 10/10 injected perturbations detected; 0/10 false passes on clean runs.
6. **Publish the determinism envelope.** Sweep instruction budgets (10k/300k/2M/10M), host load (idle/`yes >/dev/null`), and Node versions; report the first divergent axis/PC. *Metric:* a table with explicit “deterministic up to X under condition Y”; claims limited to that envelope.
7. **Put a cheap CPU subset in the default gate.** Wire 3–5 payloads (or a cached result) into `make check`, or add a CI job that pins the builder image by digest. *Metric:* `make check` exercises ≥3 payloads in < 20 s, or CI records the image `sha256`.
8. **Strengthen the weak guest predicates.** Replace unconditional `ok` lines with observable checks: `wait` status for `fork_kill`, actual loop output for `shell_for`, a specific `dmesg` substring, and a nonzero exit test for a failing command. *Metric:* each check has a falsifiable predicate; breaking one check makes the suite red.
9. **Differential-test the JS and Rust 9P engines on identical frames.** Feed 10k fuzzed request frames to both, normalize QID paths/timestamps, and compare reply bytes; enumerate mismatch classes. *Metric:* 10k frames, 0 unexplained byte diffs, mismatch taxonomy in `docs/results/`.
10. **Baseline performance now, before the Rust core.** Measure boot time, instructions/sec, 9P MiB/s, and `sleep` latency with 5 repeats; publish p50/p95 in `docs/results/`. *Metric:* a durable table and a ±10% regression threshold; this makes B20’s “not slower” claim testable rather than aspirational.

## 4. Ten words of warning / gotchas

1. **15/15 is a closed world.** The corpus was written by the same workflow that fixed the bugs; it measures known classes, not the ISA. The MOVT journal itself shows GCC and rustc emitted different sequences, and the bug hid until the Rust client ran.
2. **The JS core is both subject and oracle.** For B16–B20, “matches the JS oracle” can faithfully reproduce JS bugs. `qemu-arm` user mode covers no MMU, CP15, devices, timers, or boot path.
3. **“Deterministic” is scoped.** The default is realtime; deterministic mode fixes instruction count × 1000 ns, caps WFI fast-forward at one virtual second, and models periodic reload as `Load+1`. It is not full-system determinism.
4. **Byte-identical at 2M instructions ≠ deterministic full boot.** The evidence is an early/mid-boot budget, not a userspace workload with scheduler and timer races.
5. **46/46 is not coverage.** Several checks are unconditional or assert only non-empty output; the count is a smoke-test count, not a behavioral matrix.
6. **The 1.00× time result is n=3 on one host.** No error bars, no load sweep, no thermal control; treat 1.001–1.002 as a point estimate, not a guarantee.
7. **The Docker image is a mutable tag.** `armjs-payload-builder:py312` is required for the headline CPU result; the report records toolchain text but does not enforce an image digest. Reproducibility can drift silently.
8. **Stale numbers survive in historical docs.** Phase-1 says 7/11, another note says 13/13 and “12 payloads,” while status says 15/15. Addenda help, but a citation can cherry-pick the wrong snapshot.
9. **`--fast` is not the gate.** `./eval.sh --fast` skips Python/unittest, boot, determinism, and payloads; a green fast run is a cheap preflight, not acceptance.
10. **Agent-generated prose can outrun code.** “Ready” in `docs/backlog.md` (B13/B16) means planned, not implemented; deferred performance means there is currently no evidence for “not slower.”

## 5. Closing note — the highest-information experiment

If I could run one next experiment, it would be the **randomized instruction-encoding differential fuzzer** (recommendation 2), seeded with instruction words from `eval/payloads/build/*.bin` and then expanded to random data-processing, multiply, and load/store encodings. It is cheap (user-mode qemu plus one guest boot), it attacks the weakest epistemic link — corpus completeness — and it produces a *rate* (divergences per 10⁶ encodings), not another green checkmark.

**Falsifiable prediction:** within the first 100,000 generated data-processing encodings, the fuzzer will find at least one divergence in register-specified shift type 3, because `docs/results/2026-12-06-b10-payload-corpus.md` explicitly notes that `decode_reg_shift` returns `SRType_RRX` for that encoding and that “no payload exercises it.” Secondary prediction: a 20-mutant negative-control suite drawn from classes outside the 15 payloads will kill fewer than 10 mutants — quantifying coverage versus luck. If neither prediction holds at 10⁶ encodings, that is strong evidence the core is better than its corpus suggests — and the 15/15 claim can be upgraded from “curated pass” to “measured differential rate.”
