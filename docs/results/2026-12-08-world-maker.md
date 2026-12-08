# World Maker port record (2026-12-08)

Lokarta: World Maker is appliance game **9** with contract
`lokarta-world-maker`. It is a deterministic, single-seat RPG rendered into
the same 100×30 plain-text frame and action contract as the other appliance
games. This record covers the port, its generated data, and what was verified.
Intake notes are in
[`2026-12-08-world-maker-triage.md`](2026-12-08-world-maker-triage.md).

## Scope

- Reimplemented the owner's Python Rules in `rust/game-core/src/world_maker.rs`
  (no_std, no reference runtime linked into the guest).
- Presentation and navigation tables are generated from the reference data
  packs, not hand-copied into Rust.
- Seeded from seed 42 by default; only accepted actions advance state, and
  snapshots/restores are byte-exact.
- Wired into the appliance menu as `9 · Lokarta: World Maker`, plus the
  registry/referee dispatch for the `lokarta-world-maker` contract.

## Generated data

`rust/game-core/src/world_maker_data.rs` is produced by
`scripts/generate-world-maker.py <ref>`:

- Six pages compiled from the reference scenes and venues: title, town,
  forest, town shop, town hall, town inn — art rendered at generation time
  with trailing spaces preserved.
- Shop stock, the three forest species (Slime, Rat, Ant), spell costs/effects,
  and inn service prices.
- The checked-in file must match regeneration exactly; `make world-maker-check`
  diffs it and fails on drift.

## Features

- **Title:** New Game, Continue in the current session, and overwrite
  confirmation when a character already exists.
- **Town:** shop, hall, inn, and forest travel from the action set.
- **Shop:** purchase consumables with gold, with poor/full feedback.
- **Inn:** rest for HP/MP and buy a hot meal.
- **Hall:** bestiary and item catalog views.
- **Forest:** seeded encounters with up to three opponents, fight again, and
  return to town.
- **Combat:** attack, spellcasting with normal/boosted variants, spell target
  selection, stun, misses, criticals, loot, and defeat recovery in town with
  half the gold lost.
- **Spells / boost:** Healing and Spark, each with a boosted cost/effect.
- **Inventory:** consume items from the bag (HP/MP restore), with empty/full
  messages.
- **Loot:** XP and gold banked into player totals after victory.
- **Leveling / stat allocation:** points allocated across HP, MP, ATK, and
  DEF via the level panel.
- **Snapshot / restore:** 100-byte snapshot, restore rejects garbage, and
  restores reproduce the same hash.

## Verification evidence

- `cargo test --manifest-path rust/game-core/Cargo.toml` → **184 passed**
  (includes the World Maker replay, invalid-input, and target/defeat tests).
- Seed-42 replay hash: `0x6d1dbd90f3b0185c`.
- Contract fingerprint: `0x5a4407e7911742f9` (`lokarta-world-maker`, variant
  `solo`, version 2, one seat).
- `python3 scripts/world-maker-oracle.py ../lokarta` → Python and ARM agree at
  all **4/4** player-state checkpoints. The oracle replays shop purchase,
  encounter/spell/loot/level-up, item use, and compares against the guest
  transcript.
- `make world-maker-check` → data drift check clean, then the same 4/4 oracle.
- `scripts/game-app-check.mjs` includes World Maker menu, combat, and resume
  steps in the appliance transcript; it still exits 0 with the expected menu
  hashes.

## Open items

- **Continue is session-local.** There is no appliance save slot; leaving the
  game and returning to the title keeps the in-memory character, but a machine
  reset loses it.
- **No browser-reload persistence.** The page reloads the wasm machine from
  scratch; OPFS/browser save/restore is still deferred (B13–B15).
- **Public deployment pending.** The refreshed `web/` assets are committed and
  `make web-check` passes locally, but this port has not been published to the
  live site.
- Reference checkout has no `LICENSE`; the owner confirmed ownership and
  permission for this port on 2026-12-08 (see triage).
