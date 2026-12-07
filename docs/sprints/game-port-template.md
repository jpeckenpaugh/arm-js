# General SOW — porting an existing Rust `no_std` game

Use for each game before touching code. The goal is an adapter, not a rewrite:
the rules core stays pure; `game-core` adds the contract, text projection, and
state-conditioned actions.

## P0 — Triage (1 turn)

- Locate the core; confirm `#![no_std]`, no deps, no allocator, no OS/time/RNG.
- Classify:
  - **Tier A**: turn-based, small action set, open information.
  - **Tier B**: larger/dynamic move set or grid.
  - **Tier C**: hidden information / two-seat hidden state.
  - **Tier D**: real-time/graphics/JS/Python rewrite, not a port.
- Record action count, hidden information, state size, text-renderability,
  existing tests, license/provenance.
- Decide: vendor the core, path-depend, or rewrite only the adapter.

## P1 — Contract

- Add `ActionId` / `ActionSpec` / `StateSpec` / `OutputSpec` as needed.
- Declare seats, turn mode, visibility, score/hash policy.
- Generate manifest/help/manual and fingerprint from declarations.
- Tests: unique IDs, dispatch round-trip, fingerprint stability, doc content.

## P2 — Game adapter

- Implement `Game`:
  `contract`, `reset`, `can_submit`, `submit`, `view`, `actions`, `hash`,
  `phase`, `winner`, `snapshot`, `restore`.
- Fixed-capacity buffers; reject rather than allocate/overflow.
- Hidden games: per-seat views, no leakage.
- Vendor the rules core with attribution if needed.
- Tests: opening, illegal, turn/seat, terminal, hash, snapshot.

## P3 — Text + action UI

- Renderer for board/grid/facelets.
- `ActionSet` per seat/phase.
- Large sets: piece-first selection, paging, or action arguments.
- Wire into `referee-cli` (if 2P), `game-guest` menu, browser OSC/buttons, and
  the debug path.

## P4 — Conformance

- Golden transcript + hash.
- Contract mismatch/join rejection.
- Wrong seat / out-of-turn / duplicate.
- Hidden-move leakage test.
- Snapshot/restore replay.
- Transport tests (stdio/socket/mailbox).
- Differential test against the original core if available.

## P5 — Hardening / docs

- Document action-cap/paging behavior.
- Commit/reveal if hidden 2P is in scope.
- Document 9P append/locking caveats.
- Update status/architecture/results; add CI gates.

## Definition of Done

- `cargo test` for core + adapter.
- `make referee-check` includes the game if 2P.
- `make game-app-check` boots it in the ARM menu.
- Browser shows only valid actions and works with debug fallback.
- Contract fingerprint and golden hash recorded.
- No raw rejects, no hidden game rules in JS, no new warnings.

## Tiering and order

| Tier | Game | Notes |
|---|---|---|
| A | Theseus | 4 actions, 5×5 text maze, no hidden info. |
| A/B | Colour Cube | 18 actions; action cap ≥18; six-face text. |
| B | Chess | 2P open; up to 128 legal moves; piece-first/paging + UCI debug. |
| B | Minesweeper 1P | 64-cell grid, Reveal/Flag, hidden state. |
| C | Minesweeper 2P | Per-seat views, seed/board commitment, scoring. |
| D | Lumentera, Seekdepth, Gem Miner, JS TTTs | Rewrite, not port. |

Recommended order: **Theseus → Colour Cube → Chess → Minesweeper 1P →
Minesweeper 2P**.

## Per-game notes

- **Theseus**: `theseus-sm`, 5×5 maze, 4 directions. Direct 1P adapter. Render
  walls, mouse, goal; action set `North/East/South/West`; solved → New/Menu.
  **Done:** `docs/results/2026-12-07-theseus-port.md`.
- **Colour Cube**: `color-cube`, 18 moves (U/U'/U2…), facelets, solved check.
  Raise action cap; no hidden info; solvers optional.
- **Chess**: `chess_sm`, 2P open, legal moves up to 128. Use piece-first
  selection or paging; UCI/coordinate debug; promotion.
- **Minesweeper 1P**: `mine-sm`/`mine_sm`, 64 cells, Reveal/Flag; use grid
  actions/coordinate selection rather than flat buttons.
- **Minesweeper 2P**: extract the `wasm-fb/v2/src/mines.rs` wrapper; per-seat
  views; seed/board commitment; scoring/turn wrapper.

## Reusable checklist

- [ ] Core vendored/path with license.
- [ ] Contract + generated docs + fingerprint.
- [ ] `Game` adapter with `actions`.
- [ ] Text renderer.
- [ ] Menu/referee/browser registration.
- [ ] Golden transcript + hash.
- [ ] Action-set tests per phase.
- [ ] Snapshot/replay (or documented limitation).
- [ ] Hidden-info leakage test (if applicable).
- [ ] Docs/status/result updated.
