# Local LLM determinism — problem overview

**Audience:** a future agent or engineer picking up “make the same local LLM
answer the same question the same way twice.”
**Example setup:** Gemma 4 e2b on a Mac Mini; same quantization, runtime,
versions, hardware, prompt, and sampler settings.
**Status:** problem framing and diagnostic protocol; no implementation yet.

## Goal

Given the same **run manifest** and the same **prompt state**, repeated runs
should produce the same response. “Same” is a ladder, not a boolean:

| Level | Name | Meaning |
|---|---|---|
| R0 | Environment | same model/quant/runtime/backend/flags/hardware |
| R1 | State | same tokenized prompt, template, system prompt, tools, context |
| R2 | Logits | same pre-sampling scores (bitwise or within an agreed tolerance) |
| R3 | Sampling | same token IDs from the same logits + sampler + RNG stream |
| R4 | Text | same final text bytes (detokenizer/streaming included) |

The strong goal is **R3 (identical token IDs)**; R4 follows if detokenization is
deterministic. Semantic similarity is not determinism.

## One run = manifest + state

A **run manifest** records everything that can change the computation:

- model file hash, architecture, quantization scheme and group size
- runtime name/version/build, backend (Metal/CPU/MLX/llama.cpp/…), kernels
- hardware, OS, driver/firmware, power/thermal mode
- context length, batch size, concurrency, offload settings
- sampler: temperature, top-k, top-p, min-p, repetition penalties, seed
- prompt: raw text, chat template and version, system prompt, special tokens,
  tool definitions, attachments, timestamp/date injection

**Prompt state** is the tokenized result of all prompt inputs. A “same prompt
string” is not the same prompt state if the template, tokenizer, tools, or
hidden context changed.

## Why two runs diverge

The layers are independent; fix them in order.

1. **State/prompt layer** — chat template, tokenizer version, system prompt,
   tool calls, timestamps, RAG context, conversation history. Symptom:
   different tokenized prompt before the model runs.
2. **Compute/logit layer** — floating-point non-associativity, reduction order,
   Metal/GPU threadgroup scheduling, atomics, split-K, dynamic batching/shapes,
   quantize/dequantize kernels, KV/prefix cache, CPU-vs-GPU fallback. Symptom:
   same prompt tokens, different logits; near-ties flip argmax even at
   temperature 0.
3. **Sampling layer** — RNG algorithm/version, seed handling, draw order,
   temperature/top-k/top-p, tie-breaking. Symptom: same logits, different
   token IDs.
4. **Harness/text layer** — detokenizer, streaming chunks, stop sequences,
   retries, caching, post-processing. Symptom: same tokens, different text.

## Terminology

- **Run manifest** — the complete identity of a run (see above).
- **Logits** — pre-sampling scores; the output of the compute layer.
- **Sampler** — the policy that turns logits into a token.
- **Seed / stream key** — the identifier for a sampler RNG stream. A seed is
  not an entropy source and does not make the forward pass deterministic.
- **Temperature** — a distribution-shaping parameter (`logits / T`), not
  randomness itself. `T=0` usually means greedy, but is not a guarantee.
- **Top-k / top-p / min-p** — truncation rules applied before sampling.
- **KV cache / prefix cache** — per-run state that can change numerics or
  reuse; record and control it.
- **Prefill / decode** — the two inference phases; batch/shape behavior can
  differ between them.
- **Batch invariance** — results do not depend on batch composition or size.
- **Entangled vs diverging** — entangled runs share a manifest and entropy
  stream key and should agree; diverging runs use distinct stream keys and are
  intentionally independent. Default to diverging unless entanglement is a
  requirement.

## Diagnostic protocol (bisect the layers)

1. Freeze the manifest. Use temperature 0 (and separately a fixed-seed
   temperature > 0), batch 1, no tools, no time/date injection, no RAG, a fresh
   process, and a cleared KV/prefix cache.
2. Hash the **tokenized prompt**. If it differs, stop: state layer.
3. Run twice and capture **logits** (or top-k with scores). If they differ,
   stop: compute layer. Record where they first differ.
4. If logits match, capture **token IDs**. If they differ, stop: sampling layer.
5. If token IDs match, compare **text**. If it differs, stop: harness/text
   layer.

Repeat with the variables you actually care about: process restart,
cold/warm start, batch size, cache on/off, streamed vs non-streamed, and
temperature > 0 with a fixed seed.

## Acceptance matrix

| Test | Pass criterion |
|---|---|
| Repeated runs, T=0, fixed manifest | identical token IDs (R3) |
| Repeated runs across process restart | identical token IDs |
| Logit comparison, two runs | equal hash or max-abs-diff below an agreed bound |
| Batch 1 vs batch N | identical tokens (batch invariance) |
| KV/prefix cache on vs off | identical tokens, or documented difference |
| T>0 with fixed seed and sampler | identical token IDs |
| Entangled pair (same stream key) | identical draws/outputs at same coordinates |
| Diverging pair (distinct stream keys) | distinct stream commitments; no seed reuse |
| Streamed vs non-streamed | identical final text |

“Diverging” is an independence policy, not “outputs must never collide.” With
small domains, collisions happen; verify distinct stream keys/commitments
rather than asserting non-equality of one draw.

## Pitfalls

- “Temperature 0” is not synonymous with determinism; the logits can still
  move.
- A seed controls the sampler, not GPU/CPU reduction order.
- “Same prompt string” can still produce different tokens if the chat template,
  tokenizer, tools, or system prompt differ.
- Wall-clock/date injection and RAG context are hidden inputs; pin or remove
  them.
- Dynamic batching and KV/prefix cache reuse can change numerics; test them
  explicitly.
- CPU and GPU paths are not expected to be bitwise identical; don’t compare
  across backends unless the requirement says so.
- `no_std`, zero dependencies, or a fixed-seed test fixture do not imply
  runtime determinism.
- Do not mix “entangled” (must agree) with “correlated” (declared statistical
  relationship).

## What this artifact should trigger next

Pick the highest reproducibility level the runtime can actually guarantee, then
write the manifest schema and the two-run comparison harness. If compute
determinism is unattainable, document the achieved level (e.g. R1/R2) and make
the sampling/entropy policy explicit rather than claiming full determinism.
