# Theseus port — first GAP/1 reference game

**Date:** 2026-12-07
**Status:** ported and playable in the ARM appliance.

## Source

- Upstream: `theseus-sm` (`github.com/jpeckenpaugh/theseus`), MIT OR
  Apache-2.0.
- Vendored: `rust/game-core/src/theseus_sm.rs` with attribution.
- Default maze: `rust/game-core/src/theseus_maze.txt` (the upstream
  `video1.maze` fixture), start `(0,0)`, goal `(4,4)`.

## What shipped

- `TheseusGame` adapter in `rust/game-core/src/theseus.rs`.
- Contract: game `theseus`, variant `solo`, 1 seat, alternating, open,
  5×5 board. Initial fingerprint `0x931322517614babf`; the autopilot follow-up
  extended the action table to `0x137826ed39e5a08f`.
- Actions:
  - active: `n|North`, `e|East`, `s|South`, `w|West`, `h|Help`, `q|Menu`;
  - solved: `new|New match`, `q|Menu`.
- Text view: wall/board rendering with `@` (mouse), `G` (goal), position,
  heading, mode (`explore`/`goal`), status, move count, hash.
- Hash: FNV-1a over seed + accepted `MOVE` lines + terminal `SOLVED` line.
- `GameKind` / `RefereeKind` registry entries.
- One-seat referee activation fix in `referee.rs` (activation now considers the
  contract’s seat count, not the fixed two-slot array).
- ARM appliance: menu option `4) Theseus — maze mouse`; same clear/OSC action
  manifest and action-driven prompts.
- `web/game-appliance.elf` regenerated.

## Verification

| Check | Result |
|---|---|
| `cargo test --manifest-path rust/game-core/Cargo.toml` | 75 passed |
| `cargo build --manifest-path rust/referee-cli/Cargo.toml` | green |
| UMPIRE + Checkers selftests | PASS |
| `arm-run` Theseus transcript (`4`, `n`, `e`, `q`, `q`) | board/status/hash, exit 0 |
| `node scripts/game-app-check.mjs` | menu + 1P + Checkers + Theseus, exit 0 |
| `make web-check` | PASS |

Sample appliance view:

```text
+--+--+--+--+--+
|@             |
+  +--+--+  +  +
|     |     |  |
+--+  +--+  +  +
|     |  |  |  |
+  +--+  +--+  +
|  |        |  |
+  +--+  +--+--+
|            G |
+--+--+--+--+--+
POS (0,0)  HEAD E  GOAL (4,4)
MODE explore  STATUS running  MOVES 0
HASH 47e0d79d139a1e49
```

## Caveats

- `snapshot` / `restore` remain trait defaults: the upstream machine has private
  strategy latches with no public setters, so replaying the canonical transcript
  is the supported route today.
- The referee core now activates a 1-seat match after its only join, but the
  TCP `referee-cli` server is still written around two accepted clients; the
  appliance drives Theseus directly and the socket 1P host is a later transport
  task.
- Wall bumps are valid and rotate relay memory, matching the upstream machine.
