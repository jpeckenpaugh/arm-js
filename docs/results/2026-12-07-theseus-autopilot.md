# Theseus autopilot and memory view — 2026-12-07

**Status:** implemented. The relay brain is now reachable from GAP/1.

## What changed

- `TheseusGame` has an `autopilot` mode.
- Manual mode:
  `n|North`, `e|East`, `s|South`, `w|West`, `auto|Autopilot`, `h|Help`, `q|Menu`.
- Autopilot mode:
  `step|Step`, `manual|Take control`, `h|Help`, `q|Menu`.
- `step` calls the vendored `Theseus::autopilot_step()`; it is not reimplemented
  in the adapter.
- Activating **Autopilot** starts host-paced auto-stepping (700 ms); it keeps
  advancing while the autopilot `step` action remains. **Step** also starts or
  advances the pacing, and **Take control** (or any other non-step action, a
  solved screen, or exit) stops it.
- The mouse is rendered as a heading glyph: `^` north, `>` east, `v` south,
  `<` west, instead of the ambiguous `@`.
- `auto` / `autopilot` emits `AUTO ON`; `manual` emits `AUTO OFF`; both are
  folded into the match hash.
- Manual directions are rejected while autopilot is active; the UI does not
  offer them. `manual` returns control immediately.
- `reset` returns to manual mode and a fresh maze.
- The view now includes:
  - `AUTO manual|autopilot`,
  - a 5×5 `MEM` grid of relay directions (`N/E/S/W`) per cell, row-aligned
    **to the right of the maze** rather than stacked below it,
  - the existing position, heading, goal, mode, status, moves, and hash.
- Contract fingerprint: **`0x137826ed39e5a08f`**.

## Verification

- `cargo test --manifest-path rust/game-core/Cargo.toml`: **82 passed**.
- `cargo build --manifest-path rust/referee-cli/Cargo.toml`: green.
- `sh misc/build-game-app.sh`: green; ELF updated.
- `node scripts/game-app-check.mjs`: exit 0.
- `make web-check`: PASS.
- Scripted transcript: `4`, `auto`, `step`, `manual`, `e`, `q`, `q`:
  - `AUTO ON`
  - step moves the mouse from `(0,0)` to `(0,1)`
  - `AUTO OFF`
  - manual `e` moves to `(0,2)`
- Action manifests observed:
  - manual: `n|North;e|East;s|South;w|West;auto|Autopilot;h|Help;q|Menu`
  - autopilot: `step|Step;manual|Take control;h|Help;q|Menu`
  - over: `new|New match;q|Menu`

## Caveats

- `step` is the primary autopilot action. Entering Autopilot starts browser
  auto-stepping; a continuous guest-side tick for the raw ARM terminal is a
  later transport/UI increment.
- `autopilot_step` in pure explore mode can cycle on a fully open maze; the
  historical `video1` maze reaches the goal. This matches upstream behavior.
- `TIMEOUT` is projected and hashed, but reaching it naturally needs a crafted
  relay bank; the projection is covered by a synthetic test.
- Snapshot/restore for Theseus is still trait-default; replay the canonical
  transcript.
