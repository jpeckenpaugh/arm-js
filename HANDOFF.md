# HANDOFF — 2026-12-06

> **Update (2026-12-06, later session): B05 / KI-1 is RESOLVED.** The `sleep`
> failure was not the timer: guest busybox is an FPA build, and arm-js killed
> the host loop on the guest's CP1 trap instead of taking the undefined-
> instruction vector. `ldrt_a1` also dropped the post-indexed writeback NWFPE
> depends on. `sleep` now returns; `test_sleep` is unskipped. See
> `docs/results/2026-12-06-ki1-sleep-fixed.md` and
> `docs/results/2026-12-06-b05-timer-probe.md`. B10/B11 are also unblocked
> (Docker + `gcc-arm-linux-gnueabi` + `qemu-user` verified). The B05 guidance
> below is historical; the remaining time debt is the deterministic SP804
> virtual clock, not `sleep` itself.

This is the “last day on the job” manual. The chat is disposable; this file and
`docs/` are the durable memory. If you only have ten minutes, read this and
`docs/frontier/README.md`.

## If you remember only three things

1. **Ground truth lives in the repo, not in the conversation.** Run the tests,
   read `docs/status.md`, `docs/backlog.md`, `docs/known-issues.md`, and
   `git log`. Research notes are probes, not claims.
2. **The load-bearing blocker is B05: `sleep`/timer.** Timer IRQs are delivered
   and EOI’d, but the guest’s sleep clock never expires. Do not start a second
   emulator to avoid it.
3. **The ARMv6/3.10 initiative is a proposal, not a project.** The M0 oracle
   gate comes first; QEMU likely has no PB1176. Read
   `docs/initiatives/2026-12-06-armv6-linux310-rust.md` and
   `docs/research/2026-12-06-armv6-review-synthesis.md` before touching it.

## What is close to the ground (verified)

- **Repo/fork:** `origin` = `git@github.com:jpeckenpaugh/arm-js.git`;
  `upstream` = `git@github.com:ozaki-r/arm-js.git`; branch `master`.
- **Checkpoint:** tag `checkpoint-2026-12-06` marks the pre-handoff snapshot;
  this file is committed on top (see `git log -1`).
- **Eval state:** `./eval.sh` → 21 unittest tests (20 pass, 1 skipped),
  15 Rust tests (11 protocol + 4 fuzz), 15 wasm 9P checks, 46/46 guest checks.
- **Fast check:** `./eval.sh --fast`.
- **Working fixes:**
  - virtio descriptor-chain fix: 2 KiB, 10 KiB, and 1 MiB guest writes are
    byte-correct (`js/virtio.js`);
  - virtio used-ring index wraps modulo `QueueNum`; multi-MiB reads/`tail` no
    longer corrupt the guest tty (`misc/virtio-usedring-test.js`);
  - executable mode bits through 9P (`p9_exec`);
  - 9P fuzz/msize/name guards (`rust/arm9p`);
  - SP804 `TIMCLK` corrected to 1 MHz (`js/vexpress.js`);
  - coprocessor exceptions report cp/instruction/address (`js/armv7-cpu.js`).
- **Known blockers:** browser 9P/save-restore dead (Chrome FS API); guest ash
  has no `$((...))` arithmetic; PB1176 has no virtio-9P; QEMU likely has no
  PB1176. (KI-8 large-file read/`tail` is fixed; `sleep`/B05 is resolved;
  SP804 time is coarse/nondeterministic, not broken.)
- **Submodules:** pinned in `.gitmodules` and `.git/` gitlinks. A fresh clone
  needs `git submodule update --init --recursive`.

## What is up in the air (proposal, analogy, experiment)

- **ARMv6 + Linux 3.10 armel + Rust `no_std` + side-cars:** proposal only. The
  claimed reduction is real along CPU/MMU, but it also changes board, boot
  protocol, ABI, toolchain, and possibly the oracle. Do not claim it isolates
  only the ISA.
- **PB1176/QEMU:** the conservative review’s specific claim is that QEMU has
  no PB1176 (`realview-eb` ARM926; `realview-eb-mpcore` ARM11MPCore;
  `pb-a8`/`pbx-a9` ARMv7; only `raspi0/1` for ARM1176). Verify before any work;
  if true, M0 fails without real hardware or a re-scope.
- **Side-car architecture:** clock/console/loader/trace are plausible; the
  interfaces (`advance(n) ≡ n·step`, WFI stutter equivalence, IRQ sampling,
  ownership of time/SP804/GIC, mailbox trace) are not yet specified.
- **LLM determinism / entangled randomness:** conceptual probes. Useful as a
  vocabulary and a test-design template, not as proof about Gemma/Mac Mini.
- **Dimensional reduction / frontier map:** a coordinate system, not a truth
  claim. Use it to ask “which axis?” and then delete or revise what evidence
  contradicts.
- **Performance/productization/timelines:** not established. Treat estimates as
  guesses.

## What the human is trying to do

- Build durable, agent-readable artifacts; prefer local git commits and push to
  the fork; keep the tree clean.
- Move quickly and autonomously; unblock what is possible, defer what is not,
  and document blockers.
- Explore dimensional reduction across emulators, LLMs, deterministic
  appliances, and ports; do not confuse a surrogate with a reduced copy.
- Keep time and randomness explicit; treat outputs as the oracle.
- The human will do manual testing after implementation turns; do not leave the
  tree in a red or half-committed state.

## First hour

1. `git status -sb`; `git remote -v`; `git log --oneline -10`.
2. Read `HANDOFF.md`, `docs/frontier/README.md`, `docs/status.md`,
   `docs/backlog.md`, `docs/known-issues.md`.
3. Run `./eval.sh --fast`; run `./eval.sh` if changing behavior.
4. If touching the emulator: start with B05 (virtual clock/timer deadlines),
   not a new target.
5. If touching ARMv6: do **M0 only** — establish a reference PB1176/3.10 armel
   boot or explicitly re-scope. Do not write the Rust core before M0 passes.

## Traps

- Don’t treat research notes, analogies, or reviews as facts; they are scaffolds.
- Don’t use `setTimeout`/`Date.now()` as guest time; model time as
  `Start + ticks` and deadlines.
- Don’t start a second emulator because B05 is hard.
- Don’t delete skipped tests; they are documented defects (KI-1).
- Don’t revert the virtio chain fix, the 9P mode bits, or port 8181 in
  `misc/simple-http-server.rb` without a reason.
- Don’t claim determinism from `no_std`, a seed, or temperature 0.
- Don’t assume QEMU PB1176, 9P on PB1176, or that “same kernel” means same
  binary.
- Don’t add side-cars before a requirement exists; each one is another system
  to debug.

## Where truth lives

| Question | Artifact |
|---|---|
| What is the current state? | `docs/status.md` |
| What is next / what is blocked? | `docs/backlog.md` |
| What is broken and how? | `docs/known-issues.md` |
| How do I run/interpret tests? | `docs/eval.md`, `eval/README.md` |
| How does the emulator/9P/eval work? | `docs/architecture.md` |
| What is the cross-project map? | `docs/frontier/README.md` |
| Why did we choose this? | `docs/decisions/` |
| What happened on a date? | `docs/journal/`, `docs/results/` |
| What is the ARMv6 proposal? | `docs/initiatives/`, `docs/research/*armv6*` |
| What is the Python→Rust parity method? | `docs/research/2026-12-06-output-parity-python-rust.md` |

## What is actually next

1. **Deterministic virtual time (B05 follow-up)** — the SP804 still advances in
   a host-`setTimeout`-driven 10 ms staircase (0.64-0.96x wall). Replace with
   `now_cycles` + `deadline_cycles`, IRQ at deadline, WFI fast-forward, and a
   deterministic trace. This no longer blocks `sleep`, but it is the highest
   value shared piece for evals.
2. **B10/B11** — build the static ARM payload corpus and `qemu-arm` user-mode
   differential oracle (Docker/toolchain verified ready).
3. **B13** — async `HostFs` or OPFS/Worker; browser parity.
4. **B16–B20** — Rust core on vexpress first; ARMv6 only after the core is
   factored and M0 is proven.

The ground is smaller than it looks, but it is real: a pushed fork, a green eval
suite, a fixed 9P write path, and a clear blocker. Keep those. Everything else
is allowed to change.
