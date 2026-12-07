# Byte-Y-Mice port (2026-12-07)

## What landed

- **Engine (submodule):** `vendor/bym-livive-net` (`bym-core`, `no_std`,
  `forbid(unsafe_code)`, deterministic, no deps). 15×19 tick-driven maze chase:
  mouse eats crumbs/cheese to clear the level; cats/dogs/squirrels/snakes/hawks/owls
  have distinct behaviors. Power-ups: bite-back cheese, shield, speed boost,
  jumpy boots. Explicit friendly rules: dog is friendly when `shield_ticks > 0`;
  owl is friendly when the last action was `Wait`. 21 unit tests in the core.
- **arm-js integration (commit `3feb52d`):** vendored `bym-core` into
  `rust/game-core` via a single-player GAP/1 adapter (`byte_y_mice.rs`):
  direction/wait/jump actions, a repeatable `step` action for browser
  auto-stepping, canonical events, text board, and hash. Wired into the
  registry/appliance menu.
- **CPU support note:** `arm-core` gained `SMLABB/SMLABT/SMLATB/SMLATT` support
  (the bym-core indexing emits these; the Rust CPU previously handled only
  `SMULxy`).

## How to test

```sh
# engine (submodule)
cd vendor/bym-livive-net && make check

# arm-js integration
make game-core-test
make game-app-check
```

## Limits / next

- Single-level demo; no real-time loop/rendering in the core (caller drives `step`).
- Single-player only.
- Future: more levels, C ABI/wasm wrapper, richer creature interactions, and
  deeper arm-js/browser appliance polish.
