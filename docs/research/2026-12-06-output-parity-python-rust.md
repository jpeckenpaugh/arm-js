# Output parity: Python TUI → Rust port

**Date:** 2026-12-06
**Submodule:** `vendor/jpeckenpaugh.github.io` at `1b676e5` (`main`)
**Primary evidence:** `rust/README.md`, `scripts/CAPTURE.md`,
`scripts/capture_tui.py`, `scripts/capture_rust.py`,
`scripts/terrain_diff.py`, `scripts/actor_diff.py`,
`reports/rust-gap-analysis.md`, `reports/rust-scene-machines-plan.md`.

## What was ported

A Python terminal RPG (`world_story_v01.py` → `travel_v01.py` /
`cottage_v04.py`) was ported to a playable Rust terminal slice
(`rust/`, `lokarta-rust`): title → street → depth travel → door → dialog →
battle → shop → recruit/fuse. The Rust side reads the same JSON assets
(`docs/data`, `legacy/data`) rather than re-inventing the content.

This is a **vertical slice**, not a line-by-line translation. The Rust README
lists deliberate simplifications: staged depth projection, no pebble pickups,
deterministic occupant patrol, window cropping, one questline.

## The method: judge outputs, not internal state

The port is validated as **black-box behavioral conformance**:

1. **Real PTY, same geometry.** `capture_tui.py` runs Python under a
   pseudo-terminal because the game uses `termios`/cbreak; `capture_rust.py`
   does the same for the Rust binary. Both use the same screen size (e.g.
   100×30) and scripted keys/snapshot times.
2. **ANSI → screen.** `pyte` parses the terminal stream into a virtual screen;
   PNG and plain-text frames are saved.
3. **Pin the nondeterministic axes.**
   - `--freeze` pins the scene clock and cloud drift.
   - `--no-blink` pins eye/blink frames.
   - `--actor-warmup N` advances ambient actors by fixed simulated time.
   - `--parity` makes Rust load Python-generated layouts
     (`cloud_layout.json`, `horizon_layout.json`, `house_layout.json`).
   - `--layers` isolates terrain, horizon, player, ambient, houses, HUD.
4. **Compare at the right abstraction.**
   - `terrain_diff.py`: cell classes (sky/ground/road/edge/crossroad), row
     spans, road bounds; ignores glyph/colour scatter.
   - `horizon_diff.py` / `actor_diff.py`: bbox, row spans, cell overlap, exact
     glyph percentage for isolated layers.
   - House anchors: labels at rows 23/13/3 for depths 25/35/45.
   - `build_compare_page.py`: Python / Rust / before-Rust frames in
     `docs/compare`.
5. **Report gaps, not just pass/fail.** `reports/rust-gap-analysis.md` ranks
   visual gaps with cause, action taken, and “still open.” The capture reports
   (`terrain-2026-12-02`, `horizon-2026-12-02`, `actors-2026-12-02`,
   `anchors-2026-12-03`) are the durable evidence.

## What the reports show

- Terrain class maps: 0 mismatches at rows 15 and 35.
- Horizon-only captures: 100% exact glyphs at rows 15/25/35/45.
- Player-only at row 15: exact.
- Player + Ave A mushroom + fairy at row 35: exact.
- Transparency/blank masks: 0 mismatches at rows 15/25/35/45.
- Same capture canvas size (1024×594).

The same reports list remaining output gaps: per-house vertical staggering,
exact occupant patrol/blink timing, generative ground scatter, content
differences (objective copy, Main Street focal house), pebble pickups, and the
fact that normal Rust generates its own clouds/trees unless `--parity` loads
the Python fixtures.

## What this teaches

- **The rendered output is the oracle.** Internal tests (60 Rust tests) are
  supporting evidence; the captured frames and diffs are the acceptance story.
- **Pin time, randomness, and phase before comparing.** `--freeze`,
  `--no-blink`, `--actor-warmup`, and `--parity` are the concrete form of
  “same start + same stream key.”
- **Compare at multiple levels.** Class maps for structure; spans/bboxes for
  placement; exact glyphs only for isolated layers. A pixel-perfect diff of a
  generative scene is meaningless.
- **Separate entangled parity from independent generation.** With `--parity`
  both sides share a fixture; without it, Rust may diverge. The distinction is
  a requirement, not a bug.
- **Keep before/after evidence.** The compare pages show Python, previous
  Rust, and current Rust, making progress and regressions visible.

## Caveats

- The Rust source is a slice; “porting” here means behavioral parity for
  selected scenes and gameplay flow, not internal-state equivalence.
- `--parity` is a shared-fixture mode; exact parity is not claimed for the
  default generative path.
- The Python TUI and Rust TUI are both terminal programs; this method does not
  transfer directly to GUI or GPU output without an equivalent capture layer.
