# Lokarta presentation: sidecar art + player renderer — 2026-12-07

**Status:** playable in the ARM appliance; replaces the debug-style Lokarta view.

## Problem

The existing Lokarta adapter exposed a machine/debug view:

- raw `PLAYER … LOC …` state, including the default `Arin` before character
  creation;
- the complete accumulated log;
- a `HASH` line on every screen;
- long action ids as text hints (`[choose_guy]`, `[name_input]`, …);
- no sidecar art, despite the upstream `textcore` host having it.

The upgrade restores the upstream presentation layer without moving game rules
or rendering into JavaScript.

## What shipped

- `rust/game-core/art/lokarta-sidecar.json`: byte-identical vendored sidecar
  from `~/git/jpeckenpaugh.github.io/textcore/art/sidecar.json`.
- `rust/game-core/src/textcore_art.rs`: allocation-free static art tables and
  screen renderers, mirroring upstream:
  - title logo;
  - Guy/Gal portraits side by side;
  - town House ×3;
  - forest Tree ×5;
  - dialog Mushy;
  - battle Baby Crow repeated by enemy count, or Hawk;
  - `chars()`-based padding and the upstream 2/3-space gaps.
- `TextcoreGame::view` now composes:
  - art block;
  - 60-column friendly header and screen context;
  - character HUD only on gameplay screens;
  - body text;
  - last 6 log entries;
  - numbered action menu with player-facing descriptions.
- Normal view omits `HASH`, `LOC`, raw phase names, action ids, and key lists.
- The legacy title body (`textcore v2 slice`, `Title -> New Game -> …`) is
  suppressed; the logo/header replaces it.
- `run_lokarta` prints one prompt, supports empty-Enter defaults, and exposes
  the hash only through `H/help`.

## Verification

- `cargo test --manifest-path rust/game-core/Cargo.toml`: **174 passed**
  (163 prior + 7 art + 4 view tests).
- `cargo build --manifest-path rust/referee-cli/Cargo.toml`: green.
- `make game-app`: ARM ELF linked.
- `make game-app-check`: exit 0.
- Manual ARM transcript through title → choose → name → fortune → confirm →
  dialog → battle shows logo, portraits, Mushy, Baby Crow, numbered actions,
  and no normal-view hash.
- `make web-check`: PASS.
- `make ci-local`: PASS (boot eval skipped; `CI_LOCAL_BOOT` not set).

## Layout notes

- Art repeats follow upstream (`House ×3`, `Tree ×5`), so those screens can be
  wider than the 60-column header. The browser terminal scrolls horizontally;
  a narrower repeat policy can be added later if needed.
- `color_mask`/`color_map` from the sidecar are intentionally ignored; the
  appliance is monochrome text.
- `start_seed` and `name_custom` descriptions are presentation-overridden to
  remove implementation wording.
- The custom-name screen treats `h`/`q` as help/menu, matching the previous
  Lokarta escape behavior.

## Files

- `rust/game-core/src/textcore_art.rs`
- `rust/game-core/art/lokarta-sidecar.json`
- `rust/game-core/src/textcore.rs`
- `rust/game-core/src/lib.rs`
- `rust/game-guest/src/lib.rs`
- `scripts/game-app-check.mjs`
