# Two-player referee and the arm-rs appliance menu — 2026-12-07

**Status:** v0 works. Two clients, one `no_std` referee; the ARM appliance boots
into a text game menu. No networking subsystem, no framebuffer.

## What shipped

### `rust/game-core` (`no_std`, fixed buffers)

- Published `Contract` (game id, variant, version, manifest, seats, turn mode,
  visibility, fingerprint) and a `Game` trait.
- `Referee<G>`: Lobby → Active → Over, two seats, contract enforcement, submit
  routing, append-only match log, transcript hash, snapshot/restore.
- `EventSink` / `EventBatch` / `MatchLog`: no allocator, overflow rejects.
- Compile-time registry: `GameKind` / `RefereeKind` for `umpire` and
  `checkers`.

### UMPIRE 2P

- Simultaneous, hidden moves. The referee holds both moves until resolution;
  the acknowledgement is only `ACK <seat> SUBMITTED <round>`, so the transcript
  never leaks a pending move.
- Five rounds, per-seat wins/losses/draws, final match hash.
- Contract fingerprint: `65f03398ce4640af` (updated with the action table).

### Checkers 2P

- Vendored MIT `checkers_sm` (attribution preserved) lowered into the same
  `Game` trait; no AI, no framebuffer.
- Alternating seats, mandatory jumps, multi-jump continuation, crowning, draw
  rule, 8×8 text board.
- Contract fingerprint: `64f7f8a84993bfe7` (updated with the action table).

### Referee transport

- `rust/referee-cli`: one authority, two clients.
  - TCP: `--listen 127.0.0.1:7878` (seat assignment by accept order).
  - Shared folder / 9P mailbox: `--mailbox DIR` with `A/in`, `A/out`,
    `B/in`, `B/out`; partial lines buffered; one writer per file.
  - `--game umpire|checkers`, `--selftest`, `--transcript`.
- `rust/player-cli`: matching TCP and mailbox clients; `--script` for
  deterministic runs.
- Shared command semantics (`SUBMIT`, `VIEW`, `HELLO`, `QUIT`) across both
  transports; no game rules in the CLI.

### ARM appliance menu

- `rust/game-guest` staticlib + `misc/game-app.c` `_start`.
- One ARM ELF, `share/game-appliance` / `web/game-appliance.elf` (~111 KiB):
  - 1) UMPIRE 1P vs AI
  - 2) UMPIRE 2P hot-seat
  - 3) Checkers 2P hot-seat
  - q) quit
- Text only; the guest owns the menu, rules, rendering, and hash.
- `rust/arm-wasm` runs the same ELF in the browser; `web/` now loads
  `game-appliance.elf` and boots to the menu. No auto-started match, no game
  logic in JS.

## UX pass (after first user test)

The first appliance build read like a library log; the second read like
reprinting the manual every turn. The guest UI now prints the full frame,
rules, and key legend **once per game**, then a compact status line per turn
(round, score, seat), with `help` on demand. It:

- spells out **Rock, Paper, Scissors** and the win rules;
- names the game once, then shows round, score, and whose turn compactly;
- lists the valid keys once and via `help`;
- accepts full words (`rock`, `paper`, `scissors`) as well as letters;
- never reveals a pending 2P choice before both seats submit;
- translates resolved rounds into sentences and updated scores;
- gives Checkers a numbered **legal-move menu** (flat list of `from–to` moves),
  turn owner, `moves`/`hint` to reprint it, `help` for the legend, and
  friendly invalid-selection messages;
- still accepts `c3 d4` coordinates or `20 16` indices for power users/scripts;
- clears the display between renders (`ESC[2J ESC[H`), so each menu/game
  screen is fresh; the browser hypervisor interprets the clear and the headless
  checks strip the control bytes;
- shows `Capture!`, `Kinged!`, and jump-continuation feedback.

The menu remains the first screen; the browser still loads
`game-appliance.elf` and runs it on the Rust CPU in wasm32.

## Verification

| Gate | Result |
|---|---|
| `cargo test --manifest-path rust/game-core/Cargo.toml` | 42 passed |
| `cargo test --manifest-path rust/referee-cli/Cargo.toml` | 12 passed (TCP + mailbox) |
| `make referee-check` | UMPIRE and Checkers selftests PASS |
| `make game-app-check` | menu + UMPIRE 1P + Checkers opening PASS |
| `make web-check` | old UMPIRE transcript + new appliance menu PASS |
| `make ci-local` | fast eval + game-core + referee + web checks pass |
| Browser | `web/game-appliance.elf` + `arm-machine.wasm`, menu on load |

Key values:

- UMPIRE 1P: `0x48f2082f6ae60e09` (seed 42, `R,P,S,R,P`).
- UMPIRE 2P selftest match hash: `22ab8124558099a9`.
- Checkers 2P selftest match hash: `57b53db01c5a867b`.
- Checkers opening state hash: `921c23e5d92da644`.
- Mailbox UMPIRE transcript SHA-256: `31ad8d28a6db4c05daa223d221c06a59235fbfe17db1465ebc9a021af67e5367`.

## Reproduce

```sh
make referee-check     # no Docker, no network
make referee-demo      # two real socket clients, UMPIRE (GAME=checkers)
make game-app          # Docker: build the ARM appliance menu
make web-check         # headless wasm machine + menu transcript
make web               # rebuild/copy browser assets
```

Two-terminal socket demo:

```sh
cargo run --manifest-path rust/referee-cli/Cargo.toml -- --game umpire --listen 127.0.0.1:7878
cargo run --manifest-path rust/player-cli/Cargo.toml -- --connect 127.0.0.1:7878
```

Shared-folder demo (also works over a 9P-backed directory):

```sh
cargo run --manifest-path rust/referee-cli/Cargo.toml -- --game checkers --mailbox /tmp/mb
cargo run --manifest-path rust/player-cli/Cargo.toml -- --mailbox /tmp/mb --seat A
cargo run --manifest-path rust/player-cli/Cargo.toml -- --mailbox /tmp/mb --seat B
```

## Design notes / caveats

- The referee is trusted: it sees both UMPIRE moves but never broadcasts them
  before resolution. Resolved `ROUND`/`MATCH_OVER` events are broadcast to both
  seats; only per-seat views are private.
- Commit/reveal is a later hardening layer.
- `no_std` has no dynamic loading; “one build, many games” is a compile-time
  registry selected by contract id.
- The mailbox uses one writer per file and complete-line appends. 9P does not
  guarantee atomic append across concurrent writers; the protocol forbids it.
- Start the mailbox referee before the players; startup truncates the mailbox.
- `--script` is fire-and-forget; for simultaneous UMPIRE rounds, use paced
  input or the in-process selftest. The socket/mailbox clients print responses.
- No wall clock or ambient RNG in the referee; seeds are configuration.
