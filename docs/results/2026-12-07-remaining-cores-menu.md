# Remaining game cores + game/mode menu — 2026-12-07

**Status:** wired, checked, and playable in the ARM appliance.

## What shipped

The appliance now selects a game first, then a mode:

```text
1) Rock, Paper, Scissors   -> 1P vs computer / 2P hot-seat
2) Checkers                -> 2P hot-seat
3) Theseus                 -> 1P autopilot puzzle
4) Lokarta                 -> 1P story
5) Chess                   -> 1P vs computer / 2P hot-seat
6) Minesweeper             -> 1P classic
7) Colour Cube             -> 1P puzzle
Q) Quit
```

Network play is intentionally not advertised from the guest: the referee CLI
is still a host-side transport tool, with no browser/ARM guest socket path.

## Chess

- Vendored `vendor/wasm-fb-livive-net/v2/src/chess_sm.rs` as
  `rust/game-core/src/chess_sm.rs` (MIT).
- `ChessGame` adapter in `rust/game-core/src/chess.rs`:
  - piece-first `ActionSet`: legal origin squares, then destinations for the
    selected piece;
  - promotion default queen, with `e7e8q`/`r`/`b`/`n` accepted;
  - `back` clears a selection without hashing;
  - `ai_step(depth)` for the host's 1P pacing; the guest uses depth 2;
  - check/checkmate/stalemate/draw status; 2P alternating seats.
- Contract `chess / pvp`, 2 seats, alternating, open.
  Fingerprint **`0xcd0178b3de26453e`**.

## Minesweeper

- Vendored `vendor/wasm-fb-livive-net/v2/src/mine_sm.rs` as
  `rust/game-core/src/mine_sm.rs` (MIT).
- `MinesweeperGame` adapter in `rust/game-core/src/minesweeper.rs`:
  - 8×8, 10 bombs, classic one-strike rules;
  - cursor actions Up/Down/Left/Right, Reveal, Flag;
  - first reveal safe; flags and masked digits; no mine mask in the view;
  - deterministic seed/action hash; cursor movement is UI state and not hashed.
- Contract `minesweeper / solo`, 1 seat, hidden.
  Fingerprint **`0xef6321690fe068db`**.
- 2P hidden-information Minesweeper remains a later protocol step.

## Colour Cube

- Vendored `~/git/cc-livive-net/crates/color-cube` as the zero-dependency
  `rust/color-cube-core` path crate (MIT/Apache-2.0), with `VENDORED.md`.
- `ColorCubeGame` adapter in `rust/game-core/src/color_cube.rs`:
  - 18 face turns (`U U2 U' … B2 B'`);
  - seeded 25-turn scramble; six-face facelet text view;
  - solved detection ends the match; deterministic seed/move hash.
- Contract `colour-cube / solo`, 1 seat, open.
  Fingerprint **`0xb267f01739ae7605`**.

## Interface/infra changes

- `ACTION_CAP` raised **16 → 32** for Colour Cube's 18 moves and Chess queen
  destination lists.
- `arm-wasm` ELF staging raised **256 KiB → 512 KiB**; the seven-game ARM ELF is
  ~292 KiB with debug info. The real guest RAM and stack bounds are unchanged.
- `scripts/game-app-check.mjs` now walks the game→mode menu and smokes all seven
  games: UMPIRE 1P, Checkers, Theseus autopilot/manual, Lokarta, Chess
  (e2/e4 + AI), Minesweeper (first reveal), Colour Cube (U).

## Verification

| Check | Result |
|---|---|
| `cargo test --manifest-path rust/game-core/Cargo.toml` | **147 passed** |
| `cargo build --manifest-path rust/referee-cli/Cargo.toml` | green |
| `make game-app` | ARM ELF linked; `file` reports ELF32 ARM EABI5 |
| `make game-app-check` | exit 0 |
| `make web-check` | PASS |
| `make ci-local` | PASS (boot eval skipped; `CI_LOCAL_BOOT` not set) |

Observed menu action manifest:

```text
1|Rock, Paper, Scissors;2|Checkers;3|Theseus;4|Lokarta;5|Chess;6|Minesweeper;7|Colour Cube;q|Quit
```

Mode manifest examples:

```text
1|1P vs computer;2|2P hot-seat;q|Back        (RPS, Chess)
1|2P hot-seat;q|Back                         (Checkers)
1|1P autopilot puzzle;q|Back                 (Theseus)
1|1P story;q|Back                            (Lokarta)
1|1P classic;q|Back                          (Minesweeper)
1|1P puzzle;q|Back                           (Colour Cube)
```

## Caveats

- Chess 1P AI is deterministic depth-2 search in the guest; it is immediate, not
  browser-paced.
- Chess action labels are square tokens (e2, e4) rather than algebraic piece
  names; the board and `SELECTED` line carry the context.
- Minesweeper is 1P-only for now; a 2P hidden-information wrapper needs a
  separate contract design.
- Colour Cube's solved-state hash records moves, not the scramble list; the
  view shows the scramble length only.
- Module formatting changes from `cargo fmt` were not carried into the
  vendored `textcore_sm`/`theseus` files; only semantic diffs are in this
  change.
