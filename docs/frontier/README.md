# Frontier map: dimensional reduction for time, determinism, and ports

**Status:** living map. This is a coordinate system for discussion, not a claim
of truth. It should be revised when evidence changes.
**Purpose:** when the conversation sprawls across emulators, LLMs, appliances,
and ports, reduce it to a few axes: *which system, which dimension, which
observation, which fidelity?*

## One-sentence frame

Most projects here are **surrogates**: they reduce a large problem along
explicit axes (scale, time, entropy, observation) so behavior becomes
inspectable and comparable. The recurring mistake is to treat a surrogate as a
reduced copy of the original.

## Axes (the coordinate system)

| Axis | Questions to ask | Typical values |
|---|---|---|
| **Boundary** | Model, OS, runtime, or hardware? | LLM inference / Linux guest / appliance / emulator |
| **Scale / fidelity** | What is shrunk or removed? What invariant is preserved? | tiny model / old kernel / reduced ISA / fixed fixture |
| **Time** | Where does time come from? | wall clock / host-injected / virtual ticks / start + deadline |
| **Entropy / random** | Where does randomness come from? | ambient / fixed fixture / external stream / replay vs independent |
| **Observation** | How is behavior judged? | internal state / output capture / differential oracle / R0–R4 |
| **Inputs / manifest** | What must be pinned for the comparison to mean anything? | weights, prompt, seed, kernel, DTB, cmdline, clock, fixtures |
| **Verification** | What is the pass criterion? | hash / span / class map / exact glyph / token ID / UART trace |
| **Fidelity target** | What is explicitly *not* claimed? | semantics / performance / bitwise equality / full feature parity |

## Artifact matrix

| Artifact | What it is | Time model | Entropy model | Observation | Durable lesson |
|---|---|---|---|---|---|
| **arm-js / this repo** | ARMv7 emulator + Rust 9P + Rust CPU skeleton + eval | free-running SP804 from `System.now_ns()`; optional deterministic mode | none/external not yet modeled | UART, eval, traces, JS/Rust lockstep, qemu-arm | time is explicit; CPU is a separate differential axis; bare-metal UMPIRE is the first real app on the Rust core |
| [`wasm-fb` time model](../research/2026-12-06-wasm-fb-time-model.md) | deterministic `no_std` appliance | host-injected `app_set_time`; trajectory virtual time | host `Date` vs pinned trajectory | framebuffer/ABI; state fields | time is input; avoid `pumpClock` wall-clock for guest time |
| [`lodolite`](../research/2026-12-06-tiny-rs-dimensional-reduction.md) | virtual NPU, cycle-accurate | `step()` = one virtual cycle; no wall clock inside | fixed-seed test fixtures | counters, state, waves | time as tick count; wall clock only for benchmarks |
| [`tiny-rs`](../research/2026-12-06-tiny-rs-dimensional-reduction.md) | TINY 2.1 model organism | none/static; greedy | DOS `rand()` for creativity; Rust argmax | terminal output, state, confidence, layers | model-organism reduction; differential oracle |
| [`jpeckenpaugh.github.io`](../research/2026-12-06-output-parity-python-rust.md) | Python TUI → Rust slice | freeze clock; actor warmup; no-blink | parity fixtures (`--parity`) | PTY + pyte frames; class/span/bbox diffs | output parity; pin time/random; isolate layers |
| [`LodaLiteWeb`](https://github.com/jpeckenpaugh/llw-livive-net) | self-describing browser TTY appliance | logical clock/ticks | no ambient entropy in core | manifest, help, manual, screen, report, provenance | the machine emits its own contract/manual; hosts adapt, not invent |
| [`UMPIRE`](https://github.com/jpeckenpaugh/umpire-livive-net) | deterministic RPS authority (implemented) | none for rules; ticks are adapter-only | seeded PRF by round | contract/manual/events/journal/hash | authority vs clients; 28/28 conformance; replay |
| [`LLM determinism probe`](../research/2026-12-06-llm-determinism.md) | problem-space framing | run manifest + replay | seed/stream key; replay vs independent | R0–R4 levels; logits/tokens/text | bisect state → compute → sampling → harness |
| [`entangled time/random`](../research/2026-12-06-entangled-time-random.md) | design note | Start + ticks | shared stream key vs distinct keys | trace/commitment | entangled = must agree; diverging = independence policy |

## Recurring patterns (the durable distillate)

1. **Reduce, then add back one axis at a time.** Start with a controllable
   fixture; reintroduce scale, GPU, batching, tokenizer, etc. only after the
   small system is verified.
2. **Start + ticks beat ambient time.** A run has an explicit start and a
   monotonic tick/cycle counter. Wall time is a pacing adapter, not the source
   of guest state.
3. **Pin the manifest.** Weights/prompt/seed for a model; kernel/DTB/cmdline/
   devices/timer config for an emulator; fixtures/layouts for a renderer.
4. **Prefer coordinate-addressed entropy over `next_random()`.** Same
   coordinates + same stream key ⇒ same draw, independent of call order.
5. **Replay and independent instances are different requirements.** Replay
   shares a stream key and must agree; independent instances use distinct keys
   and may diverge. Do not call “diverging” a determinism test.
6. **Outputs are the oracle; internal state is supporting evidence.** Captured
   frames, tokens, UART traces, or timers matter more than “the code looks the
   same.”
7. **Compare at the right abstraction.** Class maps/spans/bboxes before exact
   glyphs; top-k/margin before bitwise logits; event traces before
   pixel-perfect animation.
8. **Isolate layers/axes.** Terrain vs horizon vs actors; timer vs
   clocksource vs scheduler; state vs compute vs sampling vs harness.
9. **Use a differential oracle and a negative control.** Two implementations
   of the same small model, or a deliberate perturbation, prove the harness can
   see the difference.
10. **Record gaps and before/after evidence.** “Still open” is a first-class
    result, not a failure to hide.

## Category errors to avoid

- Smaller ≠ reduced copy; older ≠ subset.
- Emulator ≠ model of the modern target; a different platform ≠ a downscaled
  one.
- Output parity ≠ internal-state equivalence.
- Passing unit tests ≠ output acceptance.
- A seed ≠ compute determinism; temperature 0 ≠ determinism.
- “Same prompt string” ≠ same tokenized prompt.
- `no_std`/zero dependencies ≠ runtime determinism.
- Entangled ≠ “outputs must never collide”; diverging is a stream-separation
  policy, not a probabilistic guarantee.
- Wall-clock `setTimeout`/`Date.now()` ≠ guest time.
- Thermal/power is a performance variable until evidence says otherwise.

## Reading paths

- **“How does arm-js time work?”**
  [`results/2026-12-06-b05-free-running-clock.md`](../results/2026-12-06-b05-free-running-clock.md)
  → [`wasm-fb` time](../research/2026-12-06-wasm-fb-time-model.md)
  → this map → [`known-issues.md`](../known-issues.md) KI-1.
- **“How should random/entropy work?”**
  [`entangled time/random`](../research/2026-12-06-entangled-time-random.md)
  → [`LLM determinism`](../research/2026-12-06-llm-determinism.md).
- **“How do I judge two implementations?”**
  [`output parity`](../research/2026-12-06-output-parity-python-rust.md)
  → [`tiny-rs`](../research/2026-12-06-tiny-rs-dimensional-reduction.md).
- **“How do I judge an LLM?”**
  [`LLM determinism`](../research/2026-12-06-llm-determinism.md)
  → [`tiny-rs`](../research/2026-12-06-tiny-rs-dimensional-reduction.md).
- **“What is the emulator/port status?”**
  [`status.md`](../status.md) → [`backlog.md`](../backlog.md) →
  [`architecture.md`](../architecture.md).

## Submodule inventory (recorded 2026-12-06)

Refresh with `git submodule status`; this is a snapshot, not a live pin.

| Path | Commit | Role |
|---|---|---|
| `vendor/wasm-fb-livive-net` | `f9bdfa3` | host-injected time, deterministic appliance, trajectory replay |
| `vendor/lodolite-livive-net` | `273399f` | virtual-cycle NPU; time = `step()` count |
| `vendor/tiny-rs-livive-net` | `29f259a` | TINY 2.1 model organism; DOS vs Rust greedy A/B |
| `vendor/jpeckenpaugh.github.io` | `1b676e5` | Python TUI → Rust output-parity capture/diff method |
| `vendor/llw-livive-net` | `460efb6` | LodaLiteWeb: generated contract, help/manual, report, provenance |
| `vendor/umpire-livive-net` | `5637e18` | UMPIRE: RPS-0 implemented; ABI v2 journal; 28/28 conformance |
| `js/simpleterm` | `a60b96c` | terminal front-end submodule (not a research artifact) |

## Open questions that would revise this map

- What invariant must each surrogate preserve for the question at hand?
- Can arm-js fully virtualize time (start + cycle deadlines) without changing
  interactive behavior?
- What entropy service (if any) should arm-js expose to the guest, and how is
  its transcript recorded?
- What is the minimal output oracle for arm-js: UART trace, instruction count,
  timer event trace, or all three?
- Does the tiny-rs Tier-0 ladder actually predict anything about Gemma/Mac
  Mini, or only calibrate the harness?
- When is a divergence a defect, a deliberate simplification, or a different
  requirement?

## Update protocol

- Keep this file a **map**, not a diary. Details go in dated `research/` notes.
- Add a row when a new artifact contributes a reusable method.
- Remove or correct claims when evidence contradicts them.
- Link to evidence, not memory.
