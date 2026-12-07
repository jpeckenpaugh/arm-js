# Byte-Y-Mice port — 2026-12-07

**Status:** playable in the ARM appliance as menu option **8**.

## Source

- `vendor/bym-livive-net/core` (`bym-core`), a `no_std`, zero-dependency,
  deterministic 15×19 tick-driven maze-chase engine.
- The arm-rs checkout already has it as a pinned submodule; `game-core` now
  depends on it by path rather than copying the source.
- Upstream suite: **21 passing tests**.

## What shipped

- `ByteYMiceGame` adapter in `rust/game-core/src/byte_y_mice.rs`.
- One seat, `solo`, alternating, open visibility.
- Actions: four directions, Wait, four conditional Jump directions, and a
  host-repeatable **Step** that advances one tick in the last direction.
- The vendored engine owns movement, creatures, pickups, lives, friendly rules,
  and win/loss. The adapter owns parsing, canonical event lines, the text view,
  and the hash.
- Events: move, jump, blocked, crumb, cheese, shield, speed, boots, bite, hit,
  absorb, friend nudge, life lost, cleared, and game over.
- View: full 15×19 board plus score/lives/crumbs/tick/effect/friendly/status
  lines; the mouse is drawn as a heading arrow (`^`, `>`, `v`, `<`), matching
  Theseus, rather than `@`. Walls use Theseus-style `+`/`-`/`|` runs instead
  of a field of `#` glyphs. Creatures are `C/D/Q/N/H/O`.
- Presentation animation: the guest publishes a hidden `_frame` action. The
  browser sends it about every 260 ms without advancing the game tick. Over a
  six-frame player cycle the arrow is on for three frames and off for three;
  enemies change case every four frames; power-ups (cheese, shield, speed,
  boots) shimmer for five frames and hide for two, then loop.
- Demo auto-play: a deterministic, guest-owned crumb-seeking policy. The menu
  offers `1P maze chase` and `Demo auto-play`; demo mode publishes a one-shot
  `demo` action, then a `step` stream. The browser auto-starts the demo and
  takes control when **Take control** is selected. The policy avoids planning
  through hostile-occupied cells, locks onto a target until it is consumed,
  and prefers first steps away from hostile neighbours. It is intentionally
  simple, not an optimal solver. A deterministic 85-tick simulation of the
  demo level consumed 35 pickups (score 430) before the third life was lost;
  it moves across the maze rather than cycling in place.
- Contract `byte-y-mice / solo`, 1 seat, alternating, open.
  Fingerprint **`0xf4b671eb229f6985`**.
- Seeded boards: seed 42 remains the hand-built demo; other seeds generate a deterministic 15×19 maze with a fresh pickup/creature layout. The `seed` action opens a seed prompt (decimal or `0x` hex), and the seed is shown in the HUD.
- Menu option `8) Byte-Y-Mice`, modes `1P maze chase` and `Demo auto-play`.
- `scripts/game-app-check.mjs` now smokes `8 → 2 → demo → step → seed 43 → manual → q`.

## Auto-step

The adapter publishes `step|Step`, so the existing browser auto-step driver can
send it every ~700 ms. `step` repeats the last direction; clicking any direction
stops auto-step and returns to manual ticks. No game logic was added to
JavaScript.

## CPU/link fix

`bym-core`'s indexing let LLVM emit `SMLABB` (signed halfword
multiply-accumulate). The Rust A32 core supported `SMULBB` but not the
accumulate form, so the guest faulted at `try_step_mouse`.

Added `SMLABB`/`SMLABT`/`SMLATB`/`SMLATT` decode and execution to
`rust/arm-core/src/cpu.rs`, with tests for bottom and top halfword forms. The
ARM appliance now runs the maze-chase code without a DSP workaround.

## Verification

| Check | Result |
|---|---|
| `cargo test --manifest-path rust/game-core/Cargo.toml` | **181 passed** |
| `cargo test --manifest-path vendor/bym-livive-net/Cargo.toml` | **21 passed** |
| `cargo test --manifest-path rust/arm-core/Cargo.toml` | **30 passed** |
| `cargo build --manifest-path rust/referee-cli/Cargo.toml` | green |
| `make game-app` | ARM ELF linked (~366 KiB with all games/art) |
| `make game-app-check` | exit 0 |
| `make web-check` | PASS |
| `make ci-local` | PASS (boot eval skipped; `CI_LOCAL_BOOT` not set) |

Observed action manifest:

```text
up|Up;down|Down;left|Left;right|Right;wait|Wait;step|Step;h|Help;q|Menu
```

Jumps are added when boots charges are available and the cooldown is clear.

Demo opening move `right`:

```text
MOVE 1 2
CRUMB 1 2 +10
```

## Caveats

- Single-player only; there is no 2P or network mode.
- The board is fully open/visible; hidden-information variants need a new
  contract.
- `step` hashes the resolved engine action (`ACTION right`), not the literal
  `step` token.
- Snapshot/restore remains trait-default; replay the accepted transcript.
