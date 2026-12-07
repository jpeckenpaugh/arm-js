# Remaining cores and game/mode menu — sprint slice

**Date:** 2026-12-07
**Status:** implementing

## Objective

Wire the remaining `no_std` Rust cores into the appliance:

- **Chess** (`wasm-fb` `chess_sm`)
- **Minesweeper** (`mine-sm` / `mine_sm`)
- **Colour Cube** (`cc-livive-net` `color-cube`)

Then replace the flat game menu with **game selection → play mode**.

## Menu

Top level:

```text
1) Rock, Paper, Scissors
2) Checkers
3) Theseus
4) Lokarta
5) Chess
6) Minesweeper
7) Colour Cube
Q) Quit
```

Mode selection only where there is more than one real mode:

- RPS: 1P vs computer, 2P hot-seat
- Chess: 1P vs computer, 2P hot-seat
- Checkers: 2P hot-seat (direct)
- Theseus, Lokarta, Minesweeper, Colour Cube: 1P direct (or a single-mode
  screen if the UI needs it)

Network play is **not** advertised until a browser/guest transport exists; the
referee CLI remains a separate host tool.

## Chess

- Vendor `vendor/wasm-fb-livive-net/v2/src/chess_sm.rs`.
- Piece-first selection: legal `from` squares first, then destinations for the
  selected piece; default promotion to queen, UCI/coordinate debug accepted.
- `Game` adapter with seats 2, open/alternating; host 1P uses `ai_step`.
- `ACTION_CAP` is 32 (raised for Colour Cube/queen destinations).

## Minesweeper

- Vendor `mine-sm` (8×8 bitboard, Seed/SplitMix64, reveal/flag).
- 1P cursor UI: up/down/left/right, reveal, flag; masked board; hash seed +
  accepted actions.
- No 2P hidden wrapper yet; that remains a later protocol step.

## Colour Cube

- Vendor `color-cube` as a path crate/module.
- 1P puzzle: 18 face turns, seeded scramble, facelet text, solved detection,
  reset.
- 18 actions fit `ACTION_CAP=32`.

## Acceptance

- `cargo test` for each core + adapter green.
- Menu/game/mode action manifests emitted over OSC; buttons mutate.
- `game-app-check` covers the new menu and a smoke path for each new game.
- `web-check`/`ci-local` green.
- Contract fingerprints recorded.
- Docs/status/result updated.

## Work split

- One sub-agent per core (Chess, Minesweeper, Colour Cube), each producing its
  vendored source, adapter, contract/actions, tests, and registry entry.
- PM integrates the menu/mode flow, host loops, scripted checks, docs, and
  deployment.
