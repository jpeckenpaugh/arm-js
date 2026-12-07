# SOW — Action contracts and state-conditioned UI

**Date:** 2026-12-07
**Owner:** PM
**Base:** `main` after the two-player referee + appliance menu
**Status:** implemented. See
[`../results/2026-12-07-action-contract-ui.md`](../results/2026-12-07-action-contract-ui.md).

## Objective

Apply the LodaLiteWeb self-describing-contract lesson to the arm-rs games:

1. Declare each game’s action vocabulary once, with stable IDs, labels, keys,
   and presentation hints.
2. Generate the manifest/help/manual and fingerprint from that declaration.
3. Add a runtime `ActionSet` projection: the valid actions for the current
   seat/phase/screen.
4. Make the text client and browser render that set. The browser shows only
   valid buttons; free text is a hidden debug path.
5. Keep the guest as the authority; JS gets no game rules.

## Static layer (`rust/game-core`)

- `ActionId` enum: `NewMatch`, `PlayMove`, `Reset`, `ShowMoves`, `ShowHelp`,
  `Menu`, `Quit`, `SelectGame`.
- `ActionSpec { id, name, label, key, control }` and `ControlKind`.
- `ActionInstance { id, token, label }` and fixed-capacity `ActionSet`.
- `Contract` gains `actions: &'static [ActionSpec]`; `fingerprint()` includes
  the action table; `write_manifest` / `write_help` / `write_manual` project the
  contract.
- UMPIRE and Checkers each declare `ACTIONS`.
- `Game::actions(seat, &mut ActionSet)` returns the currently valid actions:
  - UMPIRE: R/P/S/Help/Menu while active; New/Menu when over; no move actions
    for a seat that has already submitted.
  - Checkers: one `PlayMove` per legal hop (token `1..N`, label `a3–b4`);
    Moves/Help/Menu; New/Menu when over.

## Runtime/UI layer

### Text client (`rust/game-guest`)

- Build the menu action set (`1,2,3,q`) and game action sets from
  `Game::actions`.
- Render prompts/lists from the action set; no hardcoded valid-choice lists.
- Emit a hidden OSC action manifest after each clear:
  `ESC ] 777 ; <token>|<label> ; ... BEL`.
- Native terminals ignore OSC 777; the browser consumes it.

### Browser (`web/`)

- Replace static buttons with an action row rebuilt from the OSC manifest.
- Show only valid buttons for the current screen.
- Hide the free-text form by default; a small `debug` toggle reveals it as the
  escape hatch. `Esc` hides it.
- Keyboard shortcuts map only to visible action tokens.
- Disable the action row while the guest is running; enable it on
  `NeedInput`.
- Strip OSC from the visible terminal.

### Checks

- `game-app-check.mjs` strips OSC/ANSI for assertions.
- Headless transcript still reaches the known hashes.
- New tests for action IDs, generated docs/fingerprint, UMPIRE action sets,
  and Checkers legal-move action sets.

## Acceptance

| Check | Result |
|---|---|
| `cargo test --manifest-path rust/game-core/Cargo.toml` | green |
| `make game-app-check` | green; menu + 1P + Checkers |
| `make web-check` | green |
| Browser menu | buttons 1P/2P/Checkers/Quit only |
| 1P active | Rock/Paper/Scissors/Help/Menu only |
| Checkers active | numbered legal moves + Moves/Help/Menu only |
| Match over | New match/Menu only |
| Debug input | hidden by default; toggle works |
| Contract/manual | generated from declarations; fingerprint changes consistently |

## Work packages

- **A:** `game-core` action contract, generated docs, `Game::actions`, tests.
- **B:** `game-guest` action-driven text prompts + OSC manifest; rebuild ELF.
- **C:** browser OSC parser, dynamic buttons, hidden debug form, CSS.
- **PM:** SOW/result docs, Makefile/CI, integration, deploy.
