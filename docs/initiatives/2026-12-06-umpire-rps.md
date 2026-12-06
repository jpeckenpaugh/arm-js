# UMPIRE — deterministic RPS authority (RPS-0)

**Status:** RPS-0 implemented (M0–M5), ABI v2 with an event journal.
**Submodule:** `vendor/umpire-livive-net` at `5637e18`
**Canonical design:** [umpire-livive-net/docs/DESIGN.md](https://github.com/jpeckenpaugh/umpire-livive-net/blob/main/docs/DESIGN.md)
**Context/lineage:** [umpire-livive-net/docs/CONTEXT.md](https://github.com/jpeckenpaugh/umpire-livive-net/blob/main/docs/CONTEXT.md)

## What it is

**UMPIRE — Unified Model for Playable Intent, Replay, and Evaluation.**

A contained Rust `no_std` state machine that is the single authority for a
deterministic five-round Rock/Paper/Scissors game: rules, scoring, seeded AI,
replay, canonical events, and hashes. Native, wasm/Node, browser, Python, and
shell clients submit intents and render events; they do not own the rules.

Tagline: **the rules own the game; clients only play.**

## Why it is relevant here

- It is a **Tier-0 authority/adapter fixture** for the frontier: tiny state,
  explicit inputs, deterministic output, multiple clients.
- It borrows LodaLiteWeb’s **self-describing contract** pattern
  (manifest/help/manual/provenance generated from the same contract) without
  copying its runtime.
- It separates **authority** (`umpire-core`) from **wasm/native builds** and
  **host clients**, so we can test the core natively and the ABI through wasm.
- It demonstrates **replay vs entangled vs diverging** with seeds/stream keys,
  without needing the ARM guest or the emulator timer path.
- It is a clean place to develop client examples, golden transcripts, and
  conformance tests before applying them to the emulator/LLM work.

## First proof (RPS-0) — implemented

- Five rounds; seeded AI:
  `ai = splitmix64(seed ^ round ^ purpose) % 3`.
- `umpire-core`: fixed-capacity `no_std` state/events; `apply`, snapshot,
  restore, hash.
- `umpire-cli`: native text/JSONL host and golden scenario.
- `umpire-wasm`: no_std ABI adapter with static buffers, generated
  manifest/help/manual/report, and `build.rs` provenance.
- Clients: native Rust, Node/wasm, browser `<pre>`, Python (JSONL), shell.
- Conformance: same intent transcript + seed ⇒ same event log/hash across
  clients; entangled pair agrees; diverging pair has distinct commitments.
- Negative tests: invalid move, out-of-turn, duplicate, contract/ABI mismatch.
- Journal: bounded ordered event history with `seq`/levels; persisted in
  snapshot v2; never folded into the match hash.

Validation: `cargo test` → 44 core tests, 1 CLI golden, 6 journal/stream tests;
`./scripts/conformance.sh` → **28/28** checks across native, wasm/Node, Python,
replay, entangled/diverging, negative transcripts, snapshots, streams, and
journal.

## Non-goals for RPS-0

- Signed sandbox/witness.
- ARM guest/Linux integration, 9P, side-cars.
- Animation/timers (RPS-0 is input/event only).
- Remote broker/anticheat.
- Performance claims.

Signing and the signed-sandbox witness role are later trust layers; do them
after the contract/ABI is stable.

## Relationship to the frontier map

The frontier map’s dimensions apply directly:

| Axis | UMPIRE-0 |
|---|---|
| Authority | `umpire-core` |
| Time | none for game logic; presentation ticks are adapter-only |
| Entropy | seeded PRF, coordinate-addressed by round |
| Observation | canonical events + hash; text is a secondary adapter |
| Fidelity | rules/score/replay, not UI/performance |
| Clients | native, wasm/Node, browser, Python, shell |

The design is intentionally a **surrogate**: it tests the authority/adapter
boundary and conformance discipline, not the emulator or the LLM.
