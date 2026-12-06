# tiny-rs as a dimensional reduction for LLM determinism

**Date:** 2026-12-06
**Submodule:** `vendor/tiny-rs-livive-net` at `29f259a` (`main`)
**Related:** `2026-12-06-llm-determinism.md`,
`2026-12-06-entangled-time-random.md`.

## What this repo actually contains

`tiny-rs-livive-net` is the **web/DOS A/B lab** for TINY 2.1, not the full Rust
source tree:

- `dos/TINY.C` — the original Turbo C 2.0 transformer, 367K parameters,
  4 layers, 96 wide, 8-bit row-scaled weights, ASCII letter in/out.
- `tiny.wasm` — a committed `#![no_std]` Rust/Wasm port. The README says the
  Rust source lives in the separate `tiny-rs` workspace
  (`tiny-rs/build-tiny-wasm.sh -> tiny.wasm`).
- `ab.js` / `index.html` — a side-by-side scenario driver: same prompt into
  DOS and Rust, records wall time, TTFT, letters/tokens per second, answer
  accuracy, per-layer activity, and confidence.
- `scenarios.json` — “Both engines run greedy (TINY 0 /P in DOS, `tiny_step`
  argmax in Rust).”

The Wasm exports expose a small state machine:
`tiny_boot`, `tiny_init`, `tiny_begin`, `tiny_step`, `tiny_reset`,
`tiny_state`, `tiny_token_count`, `tiny_confidence`, `tiny_layer_act`,
`tiny_model_bytes`, input/reply pointers and lengths.

## Why it is a dimensional reduction

It is a **model organism** for the LLM determinism problem: it collapses many
axes at once so that the remaining behavior can be inspected and compared.

| Axis | Gemma 4 e2b on a Mac Mini | TINY 2.1 |
|---|---|---|
| Model | billions of parameters, many layers | 367K parameters, 4 layers, 96 wide |
| Vocabulary | large BPE tokenizer | ASCII letters + newline (~96) |
| Numeric path | mixed precision, quantized GPU kernels | 8-bit row-scaled weights; CPU (C) and Wasm |
| Runtime | MLX/llama.cpp/Metal, OS/driver stack | Turbo C/DOS and Rust `#![no_std]`/Wasm |
| Sampling | temperature, top-k/p, seed, penalties | greedy (`creativity 0`, argmax) or `rand()` mode |
| Prompt state | chat template, system prompt, tools, RAG | ASCII cleaner; no template/tools |
| Scheduling | dynamic batch, KV/prefix cache, concurrency | one prompt at a time; scratchpad reset |
| Observation | logits often hidden | state, token count, confidence, layer activity, text |

Two independent implementations of the *same* weights and math can be compared
token-for-token. That is a **differential oracle** at the semantic/token level:
if DOS and Rust agree under greedy decoding, the model semantics are pinned and
divergence points at implementation, float behavior, or harness. If they
disagree, the first differing letter localizes the problem.

In the vocabulary of the determinism probe, the A/B pair is a **replay /
entangled** pair: same model, same prompt state, same greedy sampler, expected
to agree. The DOS `creativity > 0` mode (which calls `rand()` and seeds from
`time(NULL)`) is a **diverging/independent** sampling mode; the A/B lab pins
creativity 0 precisely because otherwise the two runtimes are not comparable.

## How it fits into the LLM determinism discussion

Use it as **Tier 0** in a dimensional-reduction ladder:

1. **Tier 0 — tiny-rs, greedy, DOS vs Rust.** Validate prompt hashing, token
   stream comparison, text comparison, state/confidence/layer observability,
   and the differential harness. This is R1/R3/R4 on a tractable model.
2. **Tier 1 — tiny-rs Rust repeated runs.** Same state machine, same prompt,
   same binary; check run-to-run token identity and process restart.
3. **Tier 2 — tiny-rs with a sampling mode.** Add/fix a seed and sampler
   (requires the `tiny-rs` source), then test temperature/top-k/seed behavior
   in isolation. The DOS `creativity` code is a useful negative example:
   `rand()` without a pinned seed is diverging by construction.
4. **Tier 3 — larger CPU model, greedy.** Add tokenizer/chat-template
   complexity while keeping the numeric path controlled.
5. **Tier 4 — GPU/Metal, then batching/cache.** Add the dimensions that
   dominate the Gemma/Mac Mini problem.
6. **Tier 5 — full Gemma 4 e2b on the Mac Mini.** Apply the same probe and
   manifest.

The point is not that tiny-rs proves anything about Gemma. It gives a **floor**
and a calibration fixture: if the harness cannot detect a one-letter change or
a DOS/Rust divergence on Tier 0, it is not ready for Tier 5.

## What it does not cover

tiny-rs **removes** the dimensions that make the Mac Mini case hard; it does not
control them:

- no GPU/Metal reductions, atomics, split-K, or kernel selection;
- no large BPE tokenizer, chat template, system prompt, tools, or RAG;
- no temperature/top-k/top-p/seed in the default greedy path;
- no dynamic batching, KV/prefix-cache reuse, or concurrency;
- no speculative decoding;
- no OS/driver/runtime-version variance;
- the Rust source is not in this repo, so modifying the state machine requires
  the separate `tiny-rs` workspace.

Its cross-runtime agreement is behavioral (letters/tokens), not a bitwise logits
proof; the A/B lab compares answers and metrics, not raw logits.

## What to learn

- **Hold the model fixed, shrink the surface, pin the sampler, and compare two
  independent implementations.** That is a practical way to reduce dimensional
  complexity before adding it back one axis at a time.
- **Expose state**: `tiny_state`, token count, confidence, layer activity, and
  text make divergence observable; a black-box “answer” does not.
- **Pin sampling for replay**: greedy/creativity 0 is the equivalent of a
  shared entropy stream; unpinned `rand()` is an independent/diverging stream.
- **Use the small system as a harness test**, not as evidence about the large
  system. The dimensional-reduction ladder is the transfer mechanism.

## What to avoid

- Claiming tiny-rs determinism implies Gemma/Mac Mini determinism.
- Comparing DOS and Rust under `creativity > 0` and calling the difference a
  bug; that mode is intentionally stochastic and unseeded.
- Treating a token-level match as a logits-level proof.
- Forgetting that the Rust source is external to this repo.
- Adding the Mac Mini/GPU dimensions without first preserving the Tier 0
  harness as a regression check.
