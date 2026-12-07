# Lokarta / textcore port — 2026-12-07

**Status:** ported and playable in the ARM appliance as menu option 4.
The presentation follow-up is in
[`2026-12-07-lokarta-render.md`](2026-12-07-lokarta-render.md).

## Source

- `~/git/jpeckenpaugh.github.io/textcore` (`src/lib.rs`): deterministic
  `no_std` + `alloc` RPG core.
- `src/bin/play.rs`: std host (not vendored); the ASCII sidecar art is
  host-side and intentionally omitted from the ARM text appliance.

## What shipped

- Vendored `textcore_sm` in `rust/game-core/src/textcore_sm.rs` with attribution.
- `TextcoreGame` adapter in `rust/game-core/src/textcore.rs`:
  - `Game::new(seed)`, `step(Input)`, `Output` screen/text/log/actions/state.
  - Dynamic `ActionSet` from `Output.actions` (token = action id, label = desc),
    plus Help/Menu.
  - `name_custom` + raw debug lines route to `Input::Text`; normal actions route
    to `Input::Action`; keys route to `Input::Key`.
  - FNV match hash over seed + accepted tokens.
  - Phase Over on `victory`/`game_over`; victory is a win.
- Contract: `lokarta / crow-curse`, 1 seat, alternating, open.
  Fingerprint **`0x13ebadc7116a878c`**.
- Menu option `5) Lokarta — Crow's Curse`; same clear/OSC/action-driven UI.
- `scripts/game-app-check.mjs` covers a Lokarta smoke leg.

## Allocator

`textcore` uses `String`/`Vec`, so `game-guest` now has a fixed **1 MiB bump
allocator** (`GlobalAlloc`, no-op dealloc). `reset_allocator()` runs when
entering Lokarta. The ELF RW/BSS ends near `0x140004`, leaving ~768 KiB below
the 2 MiB stack; the link succeeded without reducing to 512 KiB.

The bump allocator does not free during a session; a free-list allocator or
fixed-buffer core is later hardening.

## CPU/link correction

The vendored core originally used `format!`; the precompiled
`alloc::fmt::format_inner` contains an ARMv6 `UXTAB`, which the arm-rs Rust CPU
does not implement, causing an undefined-instruction trap. The vendored core now
uses a local `fmt!` macro built on `core::fmt::write`/`String`; output is
byte-identical and the binary contains no `UXTAB`/`SXTAB`.

## Verification

| Check | Result |
|---|---|
| `cargo test --manifest-path rust/game-core/Cargo.toml` | **99 passed** |
| `cargo build --manifest-path rust/referee-cli/Cargo.toml` | green |
| `sh misc/build-game-app.sh` | ARM ELF linked |
| `arm-run` `5, confirm, 1, 1, 1, q, q` | title → adventurer → name → fortune → confirm → menu |
| `node scripts/game-app-check.mjs` | exit 0 |
| `make web-check` | PASS |

Observed action manifests:

```text
confirm|Start / New Game;start_seed|Restart with seed (text/JSON cmd=start);h|Help;q|Menu
choose_guy|Choose Guy;choose_gal|Choose Gal;back|Back to title;h|Help;q|Menu
name_1|Choose name Arin;…;name_8|Choose name Lior;name_custom|Enter a custom name;back|Back;h|Help;q|Menu
fortune_1|Penniless (0 GP);fortune_2|Well-Off (100 GP);fortune_3|Wealthy (200 GP);back|Back;h|Help;q|Menu
```

## Caveats

- ASCII art is now embedded from the sidecar; see the render follow-up.
- Bump allocator does not free; reset on entering Lokarta. Long sessions may
  need a real allocator or fixed-buffer core.
- `start <seed>` is not wired into the adapter; the appliance uses seed 42.
- No hidden information or 2P; this is a Tier B solo content port.
- `TextcoreGame` snapshot/restore remains trait-default; replay the transcript.
