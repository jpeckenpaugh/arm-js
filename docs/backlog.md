# Backlog and sprint plan

**Owner:** Project Manager (agent)
**Last updated:** 2026-12-08
**Base:** upstream `5afce12` + committed local work on `main`

## Objectives (ordered)

1. Make evaluation deterministic, machine-readable, and fast enough to gate
   every turn.
2. Remove the three hard blockers: `sleep`/timer, ~2 KiB 9P writes, ~10 KiB
   9P writes.
3. Restore browser 9P/save-restore on a modern storage API (OPFS).
4. Port the CPU/MMU/devices to Rust `no_std`, validated by differential traces
   against the JS oracle.
5. Publish durable metrics: coverage, differential pass rate, performance.

## Operating model

- **5 sprints × 4 turns.** One turn = one agent session working one backlog
  item.
- Every turn must add or extend automated tests. Manual checks are evidence,
  not acceptance.
- Every turn ends with:
  - `./eval.sh --fast` green,
  - targeted/full `./eval.sh` green (or documented skip for a known blocker),
  - `docs/status.md` and `docs/results/YYYY-MM-DD-*.md` updated,
  - this file's status column updated.
- **No human-in-the-loop** for normal turns. Agents make decisions consistent
  with `docs/decisions/`; new decisions get a new ADR.
- **Blocker policy:** if a P0 item (B05–B07) cannot be fixed within its turn,
  stop, write a blocked-result artifact with exact repro/output, mark the item
  `blocked`, and leave the suite green via a documented skip. Do not bypass
  the failing path or delete tests.
- **External-tool policy:** Docker/network/browser automation may be
  unavailable. If required and missing, mark the item `blocked-external` with
  install/run instructions; continue only with items that do not depend on it.
- **Timeboxing:** if an item is clearly larger than one turn, split it in this
  file and finish the smaller slice with tests. Do not leave the tree red.

### Definition of Ready

- The item has a goal, deliverables, validation command, and dependencies.
- Any known blocker is linked in `docs/known-issues.md`.

### Definition of Done

- Code and tests merged in the working tree.
- New behavior covered by an automated test (Rust, Node, or guest script).
- No new skipped tests without a `known-issues.md` entry.
- Fast eval < 5 s; full eval < 2 min (current full eval ~80 s).
- Docs updated as above.

## Backlog (20 turns + post-review additions)

| ID | Turn | Sprint | Item | Size | Depends | Primary validation | Status |
|---|---|---|---|---|---|---|---|
| B01 | 1 | 0 Instrument | Machine-readable eval report + CLI modes | S | — | `./eval.sh --json` parses | done |
| B02 | 2 | 0 Instrument | Crash forensics + fail-fast artifact | S | B01 | injected KI-2 run writes `last_failure.md` | done |
| B03 | 3 | 0 Instrument | Deterministic golden boot/instruction trace | M | B01 | two runs byte-identical after normalization | done |
| B04 | 4 | 0 Instrument | Instruction coverage + unimplemented report | M | B01 | `--coverage` artifact, no silent `abort_not_impl` | done |
| B05 | 5 | 1 Unblock | Fix `sleep`/`MCR p1` (KI-1) | M | B03,B04 | guest `sleep 1` completes; eval unskip | **done** |
| B06 | 6 | 1 Unblock | Fix ~2 KiB `/v9fs` write `EFAULT` (KI-2) | M | B04 | guest writes 64B/512B/2K/4K, host matches | done |
| B07 | 7 | 1 Unblock | Fix ~10 KiB `/v9fs` write/oops (KI-3) | M | B06 | 10K/256K/1M writes, no oops, host matches | done |
| B08 | 8 | 1 Unblock | 9P fuzz/robustness (frames + wasm boundary) | M | B07 | fuzz timebox, no panics | done |
| B09 | 9 | 2 Capability | Executable 9P files (mode bits, KI-7) | S | B07 | run script/binary from `/v9fs` | done |
| B10 | 10 | 2 Capability | Cross-compiled ARM test payload corpus | L | B09 | payloads pass in emulator | done (15) |
| B11 | 11 | 2 Capability | QEMU differential oracle (payloads; boot if feasible) | M | B10 | outputs/exit codes match | done (qemu-arm) |
| B12 | 12 | 2 Capability | Guest workload suite expansion | M | B05–B07 | expanded eval passes under timeouts | done |
| B13 | 13 | 3 Browser/async | Async `HostFs` `Step`/`resume` wrapper | M | B08 | mock async host tests; sync path unchanged | ready (browser lane) |
| B14 | 14 | 3 Browser/async | OPFS HostFs backend (Worker) | L | B13 | browser mounts `/v9fs`, reads/writes | queued |
| B15 | 15 | 3 Browser/async | Save/restore on OPFS | M | B14 | save → reload → restore matches | queued |
| B16 | 16 | 4 Rust core | `arm-core` skeleton: Bus/Trap/Host/memory/step | M | B03 | micro-program traces vs JS | **done** (`make arm-core-diff` 12/12 at B16; 22/22 after B17a) |
| B17 | 17 | 4 Rust core | Data-processing/branch/load-store port | L | B16 | randomized traces match JS | sufficient for 3.10/3.19 boot; broader A32 coverage remains |
| B18 | 18 | 4 Rust core | MMU/CP15 port | L | B17 | page-table/fault traces match JS | done for the boot paths |
| B19 | 19 | 4 Rust core | Devices + boot same image with Rust core | L | B18 | UART diff vs JS golden | done (Rust virtio-9p; 3.10 + 3.19 boots) |
| B20 | 20 | 4 Rust core | Performance + differential release gate | M | B19 | thresholds + published report | partial (3.19 gate exists; parity/performance open) |
| B21 | 13 | 4 Gated Core | Reproducible gate: CI, pinned toolchains, image digest, fork-delta manifest | M | — | clean clone green; `make ci-local`; delta check | **done** |
| B22 | 14 | 4 Gated Core | CPU corpus in the default gate + mutation negative control | M | B21 | ≥18/20 mutants killed; payload subset gated | **done** (18/20) |
| B23 | 15 | 4 Gated Core | Determinism envelope + injected-leak negative control + full-boot replay | M | B03 | 3 runs identical; leak injected → red | **done** |
| B24 | 17 | 5 Hardening | Host seam: `realpath` containment, bounded `ShareFs` I/O, wasm malformed-input tests | M | B08 | symlink escape rejected; RSS bounded | queued |
| B25 | 18 | 5 Hardening | Close rot vectors: generated guest-check list, time-boxed skip, blob provenance | S | B12 | set equality; hashes recorded | queued |
| B26 | 16.5 | 4.5 Preconditions | Fix KI-12, require the 15-payload gate, add `arm-run` loader | M | B16 | `make arm-core-diff` 15/15; `make payload-gate`; `make arm-run-check` | **done** |
| B27 | 16.6 | 4.6 Bare-metal | Run `share/umpire-play` on `arm-core` via ELF loader + SVC shim | M | B16 | `make umpire-core-check` 8/8 vs qemu-arm | **done** |
| B28 | 21 | 6 GPU | GPU appliance: `syscall 400` hypercall + `ldlt-gles` device + guest demo | L | B27 | `make gpu-check` and `make gpu-frame-check` pin the 128×128 frame hash; `make game-app-check` stays green | **done** (native + B28d browser) |

## Sprint gates

### Sprint 0 — Instrument (B01–B04)

Gate: `./eval.sh --fast` < 5 s; `./eval.sh --json` produces per-test/per-check
results; deterministic trace and coverage artifacts exist. No emulator
behavior changes.

### Sprint 1 — Unblock (B05–B08)

Gate: `sleep 1` works; guest writes 64 B–4 KiB and 1 MiB to `/v9fs` with
byte-identical host content; no oops. B05/B06/B07 checks pass; only the
expensive large-seek scenario remains skipped.

Status (2026-12-06): **B05, B06, B07, B08 done.** B05 was a CPU-coprocessor
trap issue (FPA/NWFPE) plus an `LDRT` writeback bug, not a frozen clocksource;
`sleep` returns and the skip is removed. The SP804 now derives a free-running
counter from `System.now_ns()` and supports `HEADLESS_DETERMINISTIC_TIME=1`;
see `results/2026-12-06-b05-free-running-clock.md`.

### Sprint 2 — Capability (B09–B12)

Gate: executable payloads from `/v9fs`; ARM test corpus passes; QEMU
differential (at least payload-level) passes; expanded guest workloads pass.

Status (2026-12-06): **B09 and B12 done** (host scripts execute; 46 guest
checks). **B10/B11 are done** — 15 static ARM payloads pass against the
`qemu-arm` user-mode differential oracle. B13 remains the next browser/async
item.

### Sprint 3 — Browser/async (B13–B15)

Gate: async host wrapper tested; browser `/v9fs` and save/restore work via
OPFS; no `webkitStorageInfo` dependency.

### Sprint 4 — Rust core (B16–B20)

Gate: Rust core boots the stock image to `~ #`; UART/instruction traces match
the JS golden within defined tolerances; performance report published.

### Sprint 4 (executed 2026-12-06) — Gated Core (B21, B22, B23, B16)

Revised from the straight-to-B16 plan after the 2026-12-06 third-party review
(`docs/reviews/`). Four turns make the gate trustworthy, then land the first
Rust core artifact:

- **T1 / B21** — reproducible gate: CI workflow, `rust-toolchain.toml`, Node
  pin, payload image pinned by digest, `docs/fork-delta.md` + checker,
  `make ci-local`.
- **T2 / B22** — CPU corpus enforced by default plus a mutation negative
  control.
- **T3 / B23** — determinism envelope, injected time-leak negative control,
  full-boot deterministic replay.
- **T4 / B16** — `rust/arm-core` skeleton and first differential micro-programs.

Gate: `make ci-local` and `make check` green on a clean tree; CPU subset
enforced; mutation kill rate ≥18/20; determinism envelope published; injected
leak turns the check red; `arm-core` micro-traces match the JS oracle.
SOW: [`sprints/2026-12-06-sprint4-sow.md`](sprints/2026-12-06-sprint4-sow.md).

### Sprint 4.5 — Preconditions (B26)

Gate: the JS oracle agrees with ARM on `MULS`/`MLAS` Z; the full 15-payload
lane is required on push; `arm-run --check` validates the real boot inputs and
refuses to fake a boot. Status: **done (2026-12-06)**.

### Sprint 4.6 — Bare-metal UMPIRE (B27)

Gate: the freestanding UMPIRE menu client executes on `arm-core` with a flat
ELF loader and `read`/`write`/`exit_group` shim; 8 scripted transcripts match
`qemu-arm` byte-for-byte; the five-round game reports hash
`0x48f2082f6ae60e09`. Status: **done (2026-12-06)**.

### Sprint 6 — GPU appliance (B28)

Gate: the ARM appliance renders a deterministic 128×128 frame through
`syscall 400` on `arm-run --baremetal`; the guest previews it as ANSI truecolor
and prints a pinned frame hash; `make gpu-check` fails on a hash mismatch and
`make game-app-check` remains green. The browser path is deferred, not blocked
(see the wasm feasibility spike in the SOW). Design:
[`sprints/2026-12-08-gpu-appliance-sow.md`](sprints/2026-12-08-gpu-appliance-sow.md),
[`decisions/0015-gpu-hypercall.md`](decisions/0015-gpu-hypercall.md).
Status: **ready (native)**.

## Item specs

### B01 — Machine-readable eval report + CLI modes

- **Goal:** one command produces durable, parseable results.
- **Work:** add `eval/runner.py` (custom `unittest` result → JSON), `eval.sh
  --json PATH`, `--fast`, `--boot`, `--timeout`; include commit, tool
  versions, durations, skips, guest `RESULT` map.
- **Validation:** `./eval.sh --json /tmp/report.json`; parse with Python;
  `--fast` < 5 s.
- **Exit:** JSON schema documented in `docs/eval.md`; status/docs updated.

### B02 — Crash forensics + fail-fast artifact

- **Goal:** a failed boot/guest run leaves actionable evidence.
- **Work:** on crash, write `eval/last_failure.md` with last `RESULT`, crash
  marker, PC/line, output tail, and command; exit nonzero immediately.
- **Validation:** a slow/opt-in test triggers KI-2 in a separate session and
  asserts the artifact. Default suite remains green.
- **Exit:** artifact reproducible; docs updated.

### B03 — Deterministic golden boot/instruction trace

- **Goal:** regression-detect boot behavior without wall-clock noise.
- **Work:** harness env for `enable_stopper`/`stop_counter` and instruction
  count; normalize timing lines; store a golden trace with
  `n_instructions`, PC, and UART bytes.
- **Validation:** two runs byte-identical after normalization; golden diff
  command.
- **Exit:** golden check wired into eval (short trace) + full-boot golden.

### B04 — Instruction coverage + unimplemented report

- **Goal:** know which ARM instructions the workloads exercise and where the
  emulator aborts.
- **Work:** enable `enable_instruction_counting`; dump `inst_counter` sorted;
  collect exceptions/`abort_not_impl`; emit JSON/MD.
- **Validation:** `./eval.sh --coverage` artifact; boot workload has no
  silent unimplemented instructions (or a documented allowlist).
- **Exit:** coverage artifact in `docs/results/`.

### B05 — Fix `sleep`/`MCR p1` (KI-1) — P0

- **Goal:** timers/scheduler/sleep work.
- **Work:** trace last instructions, decode `mcr p1` (`ee010190`), check
  CPSR.T/Thumb, SWP/VFP, and `coproc_accepted`; fix decode/CP handling.
- **Validation:** guest `sleep 1` returns; date delta ~1 s; unskip
  `test_sleep`; add timer checks.
- **Exit:** blocker removed; `docs/known-issues.md` updated.
- **Status:** done (2026-12-06). Root cause was two CPU bugs, not the clock:
  `mcr_a1`/`mrc_a1` killed the host loop on the guest's FPA (CP1) instruction
  instead of taking the undefined-instruction vector, and `ldrt_a1` omitted the
  post-indexed writeback that NWFPE's look-ahead loop depends on. `sleep 1/2/
  0.2/1s` now return; `test_sleep` skip removed and `RESULT sleep` added.
  Evidence in `results/2026-12-06-ki1-sleep-fixed.md`.
- **Follow-up:** resolved. The SP804 is now a free-running counter from
  `System.now_ns()` with a deterministic mode; the old 10 ms `setTimeout`
  staircase is gone. See `results/2026-12-06-b05-free-running-clock.md`.
- **Research:** `research/2026-12-06-wasm-fb-time-model.md` — inject time as
  state, compute guest-requested deadlines in virtual cycles, avoid
  wall-clock `setTimeout` as the guest time source.
- **Research:** `research/2026-12-06-entangled-time-random.md` — Start/tick +
  entropy service; entangled streams share a key, diverging streams do not.

### B06 — Fix ~2 KiB `/v9fs` write `EFAULT` (KI-2) — P0

- **Goal:** normal guest writes work.
- **Work:** instrument virtio descriptor chain and request `size` vs
  `desc.len`; check TWRITE request scatter; fix `Virtio9P`/adapter; test sizes
  64 B, 512 B, 2 KiB, 4 KiB.
- **Validation:** host content matches; unskip `test_2k_9p_write`.
- **Exit:** blocker removed; history documented.
- **Status:** done. Root cause was virtio descriptor `flags`/`next` layout and
  missing chain traversal, not the Rust engine. 2 KiB writes verified.

### B07 — Fix ~10 KiB `/v9fs` write/oops (KI-3) — P0

- **Goal:** large guest writes work without corruption.
- **Work:** follow descriptor `next`, validate total writable capacity before
  writing, bound `_write_reply`; test 10 KiB, 256 KiB, 1 MiB.
- **Validation:** host content matches; no tty corruption/oops; unskip
  `test_large_9p_write`.
- **Exit:** blocker removed; stress test in eval (bounded).
- **Status:** done. 10 KiB and 1 MiB host files match. The separate large-file
  read/`tail` oops was KI-8: `consume_desc` did not wrap the used-ring index
  modulo `QueueNum`. Fixed and covered by `misc/virtio-usedring-test.js`.

### B08 — 9P fuzz/robustness

- **Goal:** malformed frames cannot panic the engine or wasm boundary.
- **Work:** proptest/fuzz arbitrary frames in Rust; validate header/size;
  fuzz wasm `handle_request` lengths; assert `Rerror` not trap.
- **Validation:** time-boxed fuzz target; `cargo test`; no panics.
- **Exit:** fuzz harness documented.
- **Status:** done. 4 deterministic fuzz tests + msize/count/walk-name guards;
  no panics.

### B09 — Executable 9P files (KI-7)

- **Goal:** run payloads directly from `/v9fs`.
- **Work:** add mode to `Meta`/`HostFs`; propagate to `build_stat` in Rust and
  JS; preserve executable bit from host; tests.
- **Validation:** execute a static ARM test binary and a shell script from
  `/v9fs`.
- **Exit:** KI-7 closed.
- **Status:** done. `Meta.mode` propagated through wasm/HostFs/stat; host
  `exec.sh` runs directly from `/v9fs` (`p9_exec`).

### B10 — Cross-compiled ARM test payload corpus

- **Goal:** CPU/ISA coverage beyond busybox.
- **Work:** Docker-based static ARM build; tests for ALU, shifts, multiply,
  load/store, condition codes, bitfield, SWP, alignment, exceptions.
- **Validation:** runner copies binaries to `./share`, asserts exit codes and
  stdout.
- **Exit:** corpus integrated into eval; report.
- **Status:** done (phase 1, 2026-12-06). `eval/payloads/` has 15 freestanding
  static ARM payloads (Docker `gcc-arm-linux-gnueabi`) and
  `eval/payload_diff.py`; 15/15 match the `qemu-arm` oracle. Payload 13 also
  proves user faults (`SIGSEGV`/`SIGILL`) stay in the guest. See
  `results/2026-12-06-b10-payload-corpus.md`.

### B11 — QEMU differential oracle

- **Goal:** independent reference for CPU/guest behavior.
- **Work:** Docker QEMU (`vexpress-a9`) for payloads and, if feasible, boot;
  compare output/exit/instruction counts.
- **Validation:** diff report; allow known QEMU/DTB differences with documented
  normalization.
- **Exit:** differential gate for B10 payloads.
- **Status:** done (phase 1, 2026-12-06). `qemu-arm` user mode is the oracle and
  matches all 12 payloads. A full `vexpress-a9` system boot remains optional
  (QEMU needs an external DTB); see `results/2026-12-06-b10-payload-corpus.md`.

### B12 — Guest workload suite expansion

- **Goal:** broader functional coverage after blockers are fixed.
- **Work:** add process, pipe, file-size, memory, terminal, and timeout checks;
  use applets only for the stock 3.10 guest; no `$((...))` there.
- **Validation:** expanded `guest_eval.sh` passes; bounded runtime.
- **Exit:** coverage matrix in `docs/eval.md`.
- **Status:** done (slice). 45 guest checks: 200 KB pipe, busybox list, dmesg,
  ulimit, proc maps, touch, 9P→ramfs copy.

### B13 — Async `HostFs` `Step`/`resume` wrapper

- **Goal:** support async browser storage without blocking.
- **Work:** add `Step::Reply`/`Step::Call { token, op }` and `resume`; pending
  queue; flush/cancel semantics; mock async host.
- **Validation:** Rust unit tests for pending/out-of-order; sync API unchanged.
- **Exit:** adapter ready for OPFS.

### B14 — OPFS HostFs backend (Worker)

- **Goal:** browser `/v9fs` works on a modern API.
- **Work:** Worker + `FileSystemSyncAccessHandle`; map entry ids; wire to
  `Rust9p`; Playwright/browser self-test; no `webkitStorageInfo`.
- **Validation:** automated browser test mounts, reads, writes, deletes.
- **Risk:** browser automation/network may be unavailable → mark
  `blocked-external`.

### B15 — Save/restore on OPFS

- **Goal:** restore browser save/restore.
- **Work:** versioned state + memory blob; atomic write; load/validate;
  round-trip tests (Node mock then browser).
- **Validation:** save → reload page → restore → UART/state matches.
- **Exit:** browser feature parity for save/restore.

### B16 — `arm-core` skeleton

- **Goal:** start the real Rust emulator core.
- **Work:** `rust/arm-core` (`no_std`): `Bus`, `Trap`, `Host`, CPU state,
  memory, step loop, panic/alloc policy; micro-tests.
- **Validation:** micro-program traces match JS oracle **and** the
  `eval/payload_diff.py` corpus subset runs under the Rust core.
- **Exit:** core runs synthetic instruction sequences.

### B17 — Data-processing/branch/load-store port

- **Goal:** first real instruction coverage.
- **Work:** port classes; randomized instruction sequences; compare registers,
  flags, memory, PC with JS.
- **Validation:** differential harness with seed corpus **and** the qemu-arm
  payload corpus.
- **Exit:** no diffs in covered classes.

### B18 — MMU/CP15 port

- **Goal:** address translation and faults.
- **Work:** page tables, permissions, aborts; synthetic page-table tests;
  differential against JS MMU.
- **Validation:** translation/fault traces match.
- **Exit:** matches JS through MMU enable/boot phase.

### B19 — Devices + boot with Rust core

- **Goal:** Rust core boots the stock image.
- **Work:** UART, GIC, timers, memory controller, system registers; `arm-cli`
  boot; compare UART to JS golden.
- **Validation:** reaches `~ #`; normalized UART diff.
- **Exit:** Rust boot works; known deltas documented.

### B20 — Performance + differential release gate

- **Goal:** prove the port is correct and not slower without cause.
- **Work:** benchmark boot time, instructions/sec, command latency, 9P
  throughput; JS vs Rust; thresholds; report.
- **Validation:** `./eval.sh --perf` (or equivalent) passes thresholds and
  trace checks.
- **Exit:** published `docs/results` report; gate in CI.

### B28 — GPU appliance (`syscall 400` + `ldlt-gles`)

- **Goal:** exercise the accepted lodolite GLES profile from the bare-metal ARM
  appliance, natively first, with a deterministic hash-pinned gate.
- **Design:** [`sprints/2026-12-08-gpu-appliance-sow.md`](sprints/2026-12-08-gpu-appliance-sow.md),
  [`decisions/0015-gpu-hypercall.md`](decisions/0015-gpu-hypercall.md).
- **Work (stages):**
  - **B28a foundation:** extract `ldlt-gles` 0.1.0 (upstream lodolite
    `f64a596` profile) and consume it through the `lodolite-gles` package
    alias; add the `ldlt-gpu-protocol` crate (opcodes, fixed writer, parser)
    and the `rust/gpu-device` skeleton.
  - **B28b host:** `gpu-device` validates/renders `CLEAR`, `RECT`,
    `ALPHA_RECT`, `SPRITE`, `PRESENT`; `arm-run` adds lazy syscall 400,
    bounds-checked guest buffers, errno mapping, counters.
  - **B28c guest:** menu item 10, `sys6` C shim, 128×128 RGBA8 framebuffer,
    32×16 ANSI truecolor preview, FNV-1a 64 frame hash; `make gpu-check` pins
    the hash.
  - **B28d browser:** `arm-wasm` static bump allocator + syscall 400 with the
    native validation/errno semantics, guest-RAM framebuffer copy, and
    additive `arm_gpu_fb_ptr/len/width/height`, `arm_gpu_present_seq`,
    `arm_gpu_fnv1a64`, and `arm_gpu_available` exports. The
    `scripts/arm-gpu-frame-check.mjs` gate runs the same reference frame and
    pinned hash headlessly.
- **Validation:** `make gpu-check` (Docker + ARM target) builds the appliance,
  runs the scripted demo on `arm-run --baremetal`, and asserts the pinned hash;
  `make gpu-frame-check` does the same through the wasm machine and its
  framebuffer exports; `make gpu-device-test` and `make gpu-protocol-test` are
  Docker-free and in `ci-local`; `make game-app-check` stays green; three runs
  produce the same hash; a wrong expected hash fails.
- **Exit:** native and browser GPU demos with a pinned frame hash; result
  snapshot in `docs/results/2026-12-08-gpu-appliance.md`.
- **Status:** **done** (B28a–d). The gates are `make gpu-check` and
  `make gpu-frame-check` (hash `0x09bf7db223e17525`); `make gpu-app` opens the
  appliance menu, where item 10 renders the demo. The browser machine exposes
  the presented frame for canvas blitting without changing ABI version 1.

## Prompt template for each turn

```text
You are implementing <ID> from docs/backlog.md.

1. Read AGENTS.md, docs/status.md, docs/backlog.md, docs/known-issues.md, and
   the relevant ADRs.
2. Implement only <ID>; keep scope tight and consistent with existing style.
3. Add/extend automated tests for the behavior.
4. Run ./eval.sh --fast and the targeted/full eval. All gates for <ID> must
   pass or be explicitly skipped with a known-issues entry.
5. Update docs/status.md, docs/results/YYYY-MM-DD-<id>.md, and the backlog
   status.
6. If blocked, stop and write docs/results/YYYY-MM-DD-<id>-blocked.md with
   exact repro, output, and next hypothesis. Do not bypass tests.
```

## Risks

- **Resolved blockers are regression-sensitive.** B05/B06/B07/B10/B11 now pass;
  keep their tests and payloads as gates rather than re-litigating them.
- **Wall-clock timers** still make traces nondeterministic unless
  `HEADLESS_DETERMINISTIC_TIME=1` or normalized.
- **Browser automation** may need network/Playwright; B14/B15 can become
  `blocked-external`. B10/B11 are done.
- **Rust CPU port scope** (B16–B19) is large; each item may need splitting.
  Keep the JS oracle and differential tests as the source of truth.
- **Guest test constraints**: the stock 3.10 guest has no `$((...))`, 34
  applets, and no RTC/network; design checks around that. The 3.19 guest has
  133 applets, POSIX `$((...))`, and no NIC (network applets present).
