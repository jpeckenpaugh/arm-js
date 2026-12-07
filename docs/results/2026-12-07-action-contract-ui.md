# Action contracts and state-conditioned UI — 2026-12-07

**Status:** implemented. The guest publishes the valid actions; the browser
renders only those as buttons; free text is a hidden debug path.

## What shipped

### `game-core` action contract

- `ActionId`, `ActionSpec`, `ActionInstance`, and fixed-capacity `ActionSet`.
- `Contract.actions` is part of the declared shape and the fingerprint.
- `Contract::write_manifest`, `write_help`, and `write_manual` project the
  declaration (LodaLiteWeb pattern).
- `Game::actions(seat, &mut ActionSet)` returns the state-conditioned actions.

UMPIRE active seat:

```text
r|Rock  p|Paper  s|Scissors  h|Help  q|Menu
```

UMPIRE match over:

```text
n|New match  q|Menu
```

Checkers active seat:

```text
1|a3–b4  2|c3–b4  3|c3–d4  …  7|g3–h4
moves|Moves  help|Help  q|Menu
```

Checkers over: `n|New match`, `q|Menu`.

New contract fingerprints:

- UMPIRE: `0x65f03398ce4640af`
- Checkers: `0x64f7f8a84993bfe7`

### Guest action channel

After each clear, the guest emits a hidden OSC manifest:

```text
ESC ] 777 ; token|label ; token|label ; ... BEL
```

This is ignored by terminals and stripped by the browser/checkers. The visible
text remains the same.

### Browser UI

- The static button row is gone. `#actions` is rebuilt from the latest manifest.
- Menu: Rock, Paper, Scissors — 1P, Rock, Paper, Scissors — 2P, Checkers — 2P, Theseus — maze mouse, Quit.
- 1P/2P: Rock, Paper, Scissors, Help, Menu.
- Checkers: numbered legal-move buttons plus Moves/Help/Menu.
- Match over: New match, Menu.
- Buttons and keyboard shortcuts are disabled while the guest runs; enabled on
  `NeedInput`.
- The raw line form is hidden behind `⌨ debug`; `Esc` hides it. It remains the
  escape hatch for coordinates/indices and automation.
- Keyboard shortcuts are derived from visible tokens, not hard-coded.

## Verification

| Gate | Result |
|---|---|
| `cargo test --manifest-path rust/game-core/Cargo.toml` | 62 passed |
| `cargo test --manifest-path rust/referee-cli/Cargo.toml` | 12 passed |
| `make referee-check` | UMPIRE + Checkers selftests PASS |
| `make game-app-check` | menu/1P/Checkers transcript PASS |
| `make web-check` | old + new transcripts PASS |
| `node web/actions.check.mjs` | parser grammar PASS |
| Browser deploy | `web/game-appliance.elf` rebuilt and deployed |

Raw manifests observed:

```text
1|Rock, Paper, Scissors — 1P;2|Rock, Paper, Scissors — 2P;3|Checkers — 2P;4|Theseus — maze mouse;q|Quit
r|Rock;p|Paper;s|Scissors;h|Help;q|Menu
1|a3–b4;2|c3–b4;3|c3–d4;4|e3–d4;5|e3–f4;6|g3–f4;7|g3–h4;moves|Moves;help|Help;q|Menu
n|New match;q|Menu
```

## Caveats

- The action set is capped at 16 entries; Checkers reserves 3 for
  Moves/Help/Menu, so positions with more than 13 legal hops expose the first 13
  as buttons. Coordinate/index debug input still reaches the rest.
- The static manifest/help/manual are generated from the action tables, but the
  UMPIRE submodule’s own ABI docs are separate; `game-core` is the two-player
  surface.
- The browser contract is the OSC manifest, not a polling API; it is emitted
  with each screen.
