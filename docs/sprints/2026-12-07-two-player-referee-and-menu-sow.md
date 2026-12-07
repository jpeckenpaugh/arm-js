# SOW — Two-player referee and the arm-rs game appliance menu

**Date:** 2026-12-07
**Owner:** PM (agent)
**Base:** `main` after the wasm32 browser machine (`5637e18` / `01bd478`)
**Status:** implemented (v0). See
[`../results/2026-12-07-two-player-referee-and-menu.md`](../results/2026-12-07-two-player-referee-and-menu.md).

## Objective

Add a **two-clients, one-server** game path without building a networking
subsystem, and make the arm-rs appliance boot into a **text game menu**.

The server is a `no_std` referee state machine. It uses the same game logic as
the clients, owns seats/phases/log/hash, and is transport-agnostic. The first
build proves the pattern with UMPIRE and Checkers, then lowers both into the ARM
appliance as text-only clients.

## Non-goals

- Peer-to-peer play.
- A general HTTP/REST framework or a socket “networking subsystem”.
- Browser-side multiplayer over the network.
- Signed transcripts, anticheat, or commit/reveal in v0 (the referee is
  trusted; secrecy is enforced by not broadcasting pending moves).
- Linux boot on the Rust CPU (B19).
- Framebuffer rendering; this sprint is text-first.

## Architecture

```text
                 game-core (no_std)
     contracts + Game trait + Referee + games + text
        │                    │                     │
        │                    │                     └─ arm appliance (staticlib)
        │                    │                          menu + hot-seat clients
        │                    │                          C _start + raw syscalls
        │                    │
        │                    └─ referee-cli (std / later ARM)
        │                         socket or maildir transport
        │                         two clients, one authority
        │
        └─ native tests / golden transcripts
```

Two contracts:

1. **Server contract** — join/submit/tick/view/snapshot, seat model, error
   reasons, transcript format.
2. **Game contract** — game id, version, fingerprint, seats, turn mode
   (`Alternating`/`Simultaneous`), visibility (`Open`/`Hidden`), intent/event
   names, hash policy.

The server validates the game contract at join and embeds its fingerprint in
every transcript and snapshot.

## Work packages

### WP1 — `game-core` seam and referee

- `rust/game-core`: `#![no_std]`, no allocator.
- `Contract`, `TurnMode`, `Visibility`, `fingerprint()`.
- `Game` trait: reset, can_submit, submit, view, hash, phase, winner,
  snapshot/restore.
- `Referee<G>`: Lobby → Active → Over, two seats, submit routing, fixed log,
  transcript hash, snapshot/restore.
- Registry: `UmpireGame`, `CheckersGame`, `GameKind`/`RefereeKind`.
- Unit tests: seat assignment, contract mismatch, wrong seat/turn, duplicate
  submit, reset, snapshot/restore, deterministic hash.

**Owner:** A. **Acceptance:** `cargo test --manifest-path rust/game-core/Cargo.toml`.
**Files:** `rust/game-core/**`.

### WP2 — UMPIRE 2P

- `UmpireGame`: two seats, simultaneous moves, trusted referee holds both moves
  until resolved, rounds/score/hash.
- Text view: score, round, submitted flags, resolved round, final hash.
- Contract: seats 2, `Simultaneous`, `Hidden`, default 5 rounds.
- Tests: both submit, duplicate submit rejected, no move leak in views,
  five-round hash, replay.

**Owner:** A. **Files:** `rust/game-core/src/umpire.rs`.

### WP3 — Checkers 2P (lowered from `wasm-fb`)

- Vendor `checkers_sm.rs` (MIT) into `rust/game-core/src/checkers_sm.rs` with
  attribution.
- `CheckersGame`: alternating seats, `MOVE <from> <to>` (0..31), mandatory
  jumps/multi-jump via the SM, per-seat text board, winner/draw.
- Contract: seats 2, `Alternating`, `Open`.
- Tests: legal/illegal, jump chain, turn enforcement, win/draw, state hash.

**Owner:** B. **Files:** `rust/game-core/src/checkers*.rs`.

### WP4 — Referee + two clients

- `rust/referee-cli`: `--game umpire|checkers`, `--listen`, `--seed`,
  `--transcript`. TCP line protocol. One authority, two seats.
- `rust/player-cli`: connect, receive seat, interactive text.
- Protocol (line-oriented):
  `WELCOME`, `READY`, `SUBMIT <line>`, `EVENT <line>`, `VIEW`, `REJECT`.
- Tests: in-process referee golden for both games; socket integration with two
  clients; deterministic transcript.
- Maildir/9P adapter is a **should** (WP6).

**Owner:** A. **Files:** `rust/referee-cli/**`, `rust/player-cli/**`.

### WP5 — ARM appliance menu

- `rust/game-guest`: `no_std` staticlib exposing `game_app_main()`.
- Menu: UMPIRE 1P, UMPIRE 2P hot-seat, Checkers 2P hot-seat, quit.
- Text-only clients using the same `game-core`; no framebuffer.
- `misc/game-app.c`: `_start` + raw read/write/exit; calls `game_app_main`.
- `misc/build-game-app.sh`: link with the pinned ARM Docker toolchain.
- `make game-app`, `make game-app-check` (native/arm-run + wasm transcript).
- Browser: `web/` loads `game-appliance.elf` by default; the ARM guest shows
  the menu.

**Owner:** C. **Files:** `rust/game-guest/**`, `misc/game-app.c`,
`misc/build-game-app.sh`, `web/**`.

### WP6 — Shared-folder transport (should)

- `referee-cli --mailbox DIR`: `A/in`, `B/in`, `A/out`, `B/out`, atomic
  rename + sequence. Works on a host directory and therefore on `/v9fs`.
- `player-cli --mailbox DIR --seat A|B`.
- Tests with a temp directory; two clients; no sockets.
- 9P guest demo is a stretch.

**Owner:** PM/A. **Files:** `rust/referee-cli/**`, `rust/player-cli/**`.

### WP7 — Integration, CI, docs

- Root `Makefile`: `game-core-test`, `referee-check`, `game-app`,
  `game-app-check`, `web-check`.
- CI: Docker-free game-core + referee + web gates.
- Docs: this SOW, `docs/results/2026-12-07-*.md`, `AGENTS.md`, `HANDOFF.md`,
  `README.md`, `docs/architecture.md`, `web/README.md`.
- No game rules in JS; no wall clock in the referee.

**Owner:** PM.

## Deliverables and acceptance

| # | Deliverable | Acceptance |
|---|---|---|
| 1 | `game-core` no_std crate | `cargo test` green; contract + referee tests |
| 2 | UMPIRE 2P | two submits resolve one round; five-round hash stable |
| 3 | Checkers 2P | legal/jump/win tests; text board |
| 4 | Referee + two clients | `make referee-check`: UMPIRE and Checkers transcripts pass |
| 5 | Contract enforcement | wrong fingerprint/seat/turn rejected |
| 6 | ARM appliance menu | `share/game-appliance` boots to menu; selects all three modes |
| 7 | Browser menu | `make web`; page loads appliance; menu usable |
| 8 | Deterministic transcript | same inputs → same events/hash across native and wasm |
| 9 | Maildir transport (should) | two clients over a temp directory; no sockets |
| 10 | Docs/CI | new gates in `make ci-local`; docs updated |

**Result (2026-12-07):** all must-haves and the maildir transport shipped.
See [`../results/2026-12-07-two-player-referee-and-menu.md`](../results/2026-12-07-two-player-referee-and-menu.md).

## Test plan

- **Core:** unit tests per game; referee lifecycle; snapshot/restore; contract
  mismatch; duplicate/wrong-seat submissions.
- **Referee:** in-process golden transcript for UMPIRE and Checkers; socket
  integration with two clients; deterministic replay.
- **Appliance:** scripted menu transcript under `arm-run` and the wasm machine;
  each game selected; hash matches native.
- **Transport:** mailbox round-trip with atomic rename; stale temp files
  ignored; two seats isolated.
- **Negative:** hidden-move leak test (views must not expose pending UMPIRE
  moves); wrong contract; out-of-turn Checkers; overflow policy.

## Risks / decisions

- **Trusted referee v0.** The server holds hidden moves; no commit/reveal.
  Commit/reveal needs a real hash and is a later hardening layer.
- **Compile-time registry.** No dynamic loading in `no_std`; one binary holds
  the games and selects by contract id. A wasm plugin host is later.
- **Fixed buffers.** Event/log/view capacities are explicit; overflow rejects,
  never silently corrupts.
- **Same SM on both sides.** Clients can validate locally, but the server’s
  event sequence is canonical; divergence triggers resync.
- **Hidden information.** Private audit log vs public/per-seat events; views
  never leak pending moves.
- **Checkers scope.** Vendored rules only; no AI required for 2P. If the
  vendor step blocks, fall back to TTT as the second game and keep the
  registry pattern.

## Sequence

1. PM: SOW + `game-core` seam (contract/trait/referee skeleton).
2. A: referee + UMPIRE 2P + socket clients + tests.
3. B: Checkers vendor + adapter + tests (parallel after seam).
4. C: ARM appliance menu + build + browser default (after A/B).
5. PM: integration, mailbox transport, CI, docs; report testable milestones.
