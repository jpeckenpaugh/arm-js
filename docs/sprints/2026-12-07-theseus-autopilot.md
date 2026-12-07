# Theseus autopilot — sprint slice

**Date:** 2026-12-07
**Base:** Theseus 1P port (`4eba63f`)
**Status:** implemented (v0). See
[`../results/2026-12-07-theseus-autopilot.md`](../results/2026-12-07-theseus-autopilot.md).

## Objective

Expose the historical Theseus behavior that is already in `theseus-sm`:

- **Autopilot mode**: the mouse chooses directions from its relay memory and
  advances one decision at a time. Entering **Autopilot** starts browser
  auto-step; **Take control** stops it.
- **Take control**: the player can return to manual `N/E/S/W` at any moment.
- **Memory view**: show the relay bank and the current mode so autopilot is
  observable, not opaque.
- The mouse marker shows heading: `^ > v <`.

## Actions

Add `ActionId::Autopilot`, `AutoStep`, `Manual` and contract specs.

Manual mode:

```text
n|North  e|East  s|South  w|West
auto|Autopilot  h|Help  q|Menu
```

Autopilot mode:

```text
step|Step  manual|Take control  h|Help  q|Menu
```

Solved:

```text
new|New match  q|Menu
```

## Behavior

- `auto` / `autopilot` → `autopilot = true`; emit `AUTO ON`; hash it.
- `manual` → `autopilot = false`; emit `AUTO OFF`; hash it.
- `step` → only in autopilot; call `Theseus::autopilot_step()`.
  - `Some(StepResult)` → normal `MOVE ...` / `SOLVED ...` projection; timeout
    emits `TIMEOUT <mode>` and returns to exploration.
  - `None` → the goal is already reached; reject as over.
- Manual directions while autopilot is on are rejected; the UI does not offer
  them.
- The relay memory is preserved when switching modes.
- `reset` returns to manual mode and a fresh maze.
- View adds `AUTO manual|autopilot` and a 5×5 `MEM` grid of `N/E/S/W` per cell.

## Tests

- Manual action set has directions + Autopilot; autopilot set has Step + Take
  control.
- Toggle to autopilot, step, toggle back, manual direction works.
- Repeated `step` on a known maze reaches `Solved` (bounded loop).
- `AUTO ON/OFF`, `MOVE`, `TIMEOUT`, and `SOLVED` lines hash deterministically.
- View contains `AUTO`, `MEM`, and the mode.
- Contract/action tests updated; fingerprint recorded.

## UI / host

- `game-guest` help/error text mentions Autopilot/Step/Take control.
- The existing OSC action manifest automatically mutates the browser buttons.
- Rebuild `share/game-appliance` and `web/game-appliance.elf`.
- `game-app-check` still passes; add an autopilot smoke if practical.
