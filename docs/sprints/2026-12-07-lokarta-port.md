# Lokarta / textcore port — sprint slice

**Date:** 2026-12-07
**Source:** `~/git/jpeckenpaugh.github.io/textcore` (`src/lib.rs`, no_std + alloc;
`src/bin/play.rs`, std host)
**Status:** implemented. See
[`../results/2026-12-07-lokarta-port.md`](../results/2026-12-07-lokarta-port.md).

## Objective

Add **Lokarta: Crow's Curse** as the next 1P appliance game, using the existing
GAP/1 contract/action/OSC path.

The game core is already a functioning deterministic state machine:
`Game::new(seed)`, `start_output()`, `step(Input) -> Output`, `Action` manifests,
seeded xorshift, and screen/text/log/state. We need an adapter and a small
allocator, not a rules rewrite.

## Port shape

- Vendor `textcore/src/lib.rs` as `rust/game-core/src/textcore_sm.rs` with
  attribution; remove the inner `#![no_std]`/`extern crate alloc` since
  `game-core` owns those.
- Add `extern crate alloc;` to `game-core` and prove the tests still run.
- Add `TextcoreGame` in `rust/game-core/src/textcore.rs`:
  - `Game::new(seed)` → textcore game; hold the latest `Output`.
  - `actions(seat)` → map `Output.actions` to `ActionSet` (token = action id,
    label = description), plus `Menu`.
  - `submit` → `Input::Action(id)` when the token matches an action; in
    `name_input`, arbitrary lines become `Input::Text`; otherwise `Input::Key`.
  - `view` → title/text/log/state (title, HP/MP/Gold, location).
  - `hash` → FNV over seed + accepted tokens; replayable.
  - `phase` → Over on `victory`/`game_over`; `winner` only on victory.
  - Contract `lokarta`, solo, 1 seat, alternating, open.
  - Actions table: `PlayMove` (Choose), `ShowHelp`, `Menu`, `NewMatch`.
- Add menu option `5) Lokarta — Crow's Curse` to `game-guest`, with the same
  clear/OSC action manifest and action-driven prompt.
- Custom names use the existing debug raw-line input.
- ASCII sidecar art is host-side and optional; the ARM appliance uses the core
  text.

## Allocator

`textcore` is `no_std` + `alloc` (String/Vec). Add a fixed global allocator to
`rust/game-guest` for the ARM appliance:

- 1 MiB static heap, aligned bump allocator, `GlobalAlloc`; `dealloc` is a no-op.
- `reset_allocator()` exposed and called at the start of `run_lokarta` (no
  textcore allocations are live then).
- Keep the heap below `arm-run`'s 2 MiB stack; if it overlaps, use 512 KiB.
- Document the leak/no-free limitation and the reset point; a free-list
  allocator is a later hardening step.

## Acceptance

- `cargo test --manifest-path rust/game-core/Cargo.toml` green.
- `sh misc/build-game-app.sh` links the ARM ELF with `alloc`.
- `arm-run` transcript: `5`, `confirm`, `1`, `1`, `1`, `q`, `q` reaches the
  title → adventurer → name → fortune flow and returns.
- `node scripts/game-app-check.mjs` covers a `5`/`q` Lokarta smoke.
- Browser action row shows Lokarta actions and the debug path accepts a custom
  name.
- `make web-check` and `make ci-local` green.
- Contract fingerprint recorded.

## Caveats

- The ASCII art sidecar is not part of the no_std core; the appliance is text.
- The bump allocator does not free; reset on entering Lokarta. Long sessions may
  need a free-list or fixed-buffer core later.
- No hidden information or 2P; this is a Tier B solo content port.
