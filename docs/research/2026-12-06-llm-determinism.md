# Local LLM determinism — a problem-space probe

**Audience:** a future agent or engineer probing “can this local LLM answer the
same question the same way twice?”
**Illustrative setup:** a local model (e.g. Gemma 4 e2b) on an Apple Silicon Mac
Mini; same quantization, runtime, versions, and hardware. Replace the example
with the actual chip family and runtime before drawing conclusions.
**Status:** groundwork. This is **not an output, hypothesis, or claim of truth**.
It is an attempt at *“Reducing Dimensional Complexity of a problem space”*: a
provisional map of axes, levels, and vocabulary so a discussion can be precise.
Expect the map to be revised, narrowed, or discarded as experiments produce
evidence.

## Why this note exists

The question sounds simple: same prompt, same model, same machine, same answer.
It is not a single switch. It is a bundle of separable questions about state,
computation, sampling, and observation. This note does not claim to answer them;
it tries to reduce the dimensional complexity enough that the next experiment
can distinguish them.

The useful output of this stage is not a verdict (“deterministic” or “not
deterministic”) but a **coordinate system**: which axis, at which level, first
diverges.

## Method: reducing dimensional complexity

This is an exercise in reducing the dimensional complexity of the problem space,
not a report on an endpoint. The axes below are offered as a starting
decomposition:

- **Run identity** — what must be equal for the question to be meaningful.
- **Levels R0–R4** — where equality or divergence is observed.
- **Candidate failure layers** — state/prompt, compute/logits, sampling,
  harness/text.
- **Entropy policy** — replay (must agree) vs independent instances (may
  diverge).

The dimensions are provisional. The value is that two people can now ask “which
axis, which level?” instead of “is it deterministic?” The map is expected to
change; it is not a hypothesis about the final architecture.

A concrete reduced fixture for this method is TINY 2.1
(`vendor/tiny-rs-livive-net`): a 367K-parameter, letter-level transformer with
DOS and Rust/Wasm implementations, compared under greedy decoding. See
[`2026-12-06-tiny-rs-dimensional-reduction.md`](2026-12-06-tiny-rs-dimensional-reduction.md).
It is a Tier-0 harness calibration, not evidence about Gemma/Mac Mini.

## Working levels (a diagnostic partition, not a hierarchy)

“Same” is not one thing. These are **probes**, not a total order:

| Level | Working name | What is compared | Notes |
|---|---|---|---|
| R0 | Environment | model/quant/runtime/backend/flags/hardware manifest | necessary, not sufficient |
| R1 | Prompt | tokenized prompt, template, system prompt, tools, context | rename from “State” to avoid overloading with KV/RNG |
| R2 | Logits | pre-sampling scores, canonically | may be unobservable; define per backend |
| R3 | Sampling | token IDs from logits + sampler + RNG stream | strong practical goal |
| R4 | Text | detokenized/streamed output bytes | depends on harness |

These levels are **not monotone**. R3 can match while R2 differs (different
logits, same argmax); a max-abs-diff bound does not bound token-flip
probability. R2 is a *diagnostic* checkpoint, not a prerequisite claim.

For R2, prefer an operational criterion over “bitwise logits”:

- a canonical logit/top-k hash where the runtime exposes it, **or**
- identical top-k set **and** top-1 margin greater than the observed drift.

The criterion is backend-specific. Do not assume Metal, CPU, and CoreML agree.

## Run identity: manifest + prompt state

A **run manifest** is the working identity of a run. A candidate field list:

| Group | Fields to pin (at least) |
|---|---|
| Model | file hash, architecture, quantization scheme/group size, tokenizer hash |
| Runtime | name/version/build, backend, kernel set, raw argv + relevant env vars |
| Execution | thread counts (`n_threads`, `n_threads_batch`), CPU ISA dispatch, flash-attention on/off, KV-cache dtype/quantization, GPU layer offload, speculative decoding, grammar/GBNF |
| Hardware | chip family/core counts, OS, driver/firmware, power/thermal mode (performance-only caveat) |
| Scheduling | context length, batch size, concurrency, offload settings, cache policy |
| Sampler | algorithm/version, seed/stream key, temperature, top-k/top-p/min-p, penalties, chain order, tie-breaking |
| Prompt | raw text, chat template + version, system prompt, special tokens, BOS/EOS policy, tool definitions, attachments, timestamp/date injection, stop sequences, truncation policy |

**Prompt state** is the tokenized result of all prompt inputs. “Same prompt
string” is not the same prompt state if the template, tokenizer, tools,
truncation, or hidden context changed.

## Candidate divergence axes

These are candidate axes, not a causal claim. They can interact.

1. **Prompt/state** — chat template, tokenizer normalization, BOS/EOS,
   system prompt, tool serialization, timestamps, RAG context, history,
   context truncation/shift, stop sequences.
2. **Compute/logits** — order-dependent floating-point reductions, atomics,
   split-K, algorithm/kernel selection by shape, CPU/ANE fallback, fast-math
   or approximate transcendentals, dynamic shapes/batching, quantize/dequantize
   kernels, KV/prefix cache. “Threadgroup scheduling” alone does not change a
   deterministic kernel’s result; the order-dependent accumulation does.
3. **Sampling** — RNG algorithm/version, draw granularity and order, `seed=-1`
   semantics, per-sequence vs global streams, temperature, top-k/top-p/min-p,
   penalty order, tie-breaking at argmax and at the k-th boundary, speculative
   decoding.
4. **Harness/text** — detokenizer, streaming chunk sizes, stop-string handling,
   retries, caching, post-processing.

Thermal/power state is expected to affect performance; do not list it as a
floating-point-result cause without evidence.

## Provisional vocabulary

- **Run manifest** — the pinned identity of a run (above).
- **Logits** — pre-sampling scores from the compute layer.
- **Sampler** — the policy that turns logits into a token, including its chain
  order and RNG.
- **Seed / stream key** — the identifier of a sampler RNG stream. A seed is not
  an entropy source and does not make the forward pass deterministic.
- **Temperature** — a distribution-shaping parameter, not randomness itself.
  Record the concrete greedy policy (e.g. “argmax, ties → lowest id”), not just
  “temperature 0”.
- **KV/prefix cache** — per-run state; record and control it.
- **Prefill/decode** — phases with potentially different shape/batch behavior.
- **Batch invariance** — results independent of batch composition/size. This is
  conditional: standard samplers may consume one RNG stream in batch order;
  invariance requires per-sequence, coordinate-addressed streams.
- **Replay vs independent vs correlated** — see below.

For the entropy design, see
[`2026-12-06-entangled-time-random.md`](2026-12-06-entangled-time-random.md).
This note uses the terms; the design note owns the mechanism.

### Replay vs independent instances

For “same response twice,” the relevant mode is **replay**: same manifest,
same prompt state, and a **shared** entropy stream key. The runs are expected to
agree. **Independent instances** deliberately use distinct stream keys and may
diverge; that is a different requirement. **Correlated** is a declared partial
relationship.

Do not default to “diverging” when the question is replay. State the requirement
explicitly. The design note’s entangled/diverging distinction maps to this, but
the LLM artifact should not restate the policy loosely.

## Diagnostic protocol (a probe, not a proof)

1. Freeze the manifest. Use an explicit greedy policy (not merely “T=0”), then a
   separate fixed-seed temperature > 0 case. Batch 1; no tools/time/RAG; fresh
   process; cleared KV/prefix cache.
2. Add a **negative control**: inject a known perturbation (swap one prompt
   token, change thread count, change KV dtype) and confirm the probe detects
   it. If the probe cannot see a deliberate change, it cannot certify
   sameness.
3. Hash the tokenized prompt. Different → prompt/state axis.
4. Capture logits or top-k + scores. Different under the operational R2
   criterion → compute/logits axis.
5. Capture token IDs. Different → sampling axis.
6. Compare final text. Different → harness/text axis.

Repeat the axes you actually care about: process restart, cold vs warm start,
thread counts, flash-attention/KV-quantization on/off, context-length and
truncation boundary, concurrency/server slots, streaming chunk sizes, model
reload, and runtime/OS updates (the latter should change the manifest hash; that
is a detection test, not a pass/fail invariance test).

## Working acceptance probes

These are candidate checks, not final acceptance criteria:

| Probe | Working pass criterion |
|---|---|
| Repeated runs, greedy policy, fixed manifest | identical token IDs |
| Across process restart | identical token IDs |
| Logit/top-k comparison | equal canonical hash, or identical top-k set with margin |
| Batch 1 vs batch N | identical tokens **only with per-sequence streams**; otherwise record |
| KV/prefix cache on vs off | identical tokens, or a documented difference |
| Fixed-seed T>0 | identical token IDs |
| Replay pair | shared stream key; identical draws at same coordinates |
| Streamed vs non-streamed | identical final text |
| Positive/negative control | known perturbation is detected at the expected axis |

**Audit/policy note:** an *independent* pair with distinct stream commitments is
an audit check, not a determinism test. Do not assert “outputs never collide” on
a small domain; verify distinct stream keys/commitments and domain separation.

## Pitfalls / anti-assumptions

- “Temperature 0” is not synonymous with determinism.
- A seed controls the sampler, not GPU/CPU reduction order.
- Same prompt string ≠ same tokenized prompt.
- Wall-clock/date/RAG/tool state are hidden inputs.
- Dynamic batching and cache reuse can change numerics.
- CPU and GPU are not expected to be bitwise identical.
- `no_std`, zero dependencies, or a fixed-seed fixture do not imply runtime
  determinism.
- Don’t conflate **entangled/replay** (must agree) with **correlated** (declared
  statistical relationship).
- Don’t conflate a display clock or test fixture with a runtime time/entropy
  service.

## Open questions that would revise this map

- Is R2 observable at all in the chosen runtime, or only R3?
- Which axis dominates divergence on this specific Mac Mini/runtime?
- Can the Metal path be pinned to deterministic kernels, or must the target be
  CPU-only for R2?
- Does batch invariance hold with per-sequence streams, and does the runtime
  support them?
- What is the achieved reproducibility level, and which inputs must be
  entangled to replay it?
- Where should the entropy transcript live: manifest, trace, or both?

These are questions, not claims. The correct next step is to run the probe and
replace parts of this map with measured behavior.

## What this artifact should trigger next

1. Write a **manifest schema** and a canonical hash for it.
2. Build a **two-run comparison harness** that reports the first divergent axis
   and level.
3. Run the negative control and the axis sweep; record the achieved level
   (R0–R4) explicitly.
4. Update this note with measurements; delete or replace any axis the evidence
   does not support.
