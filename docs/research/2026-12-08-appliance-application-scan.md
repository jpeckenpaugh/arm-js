# Appliance application scan — what else belongs on arm-rs

**Date:** 2026-12-08
**Scope:** scanned `~/git` (80 checkouts) for projects that fit the ARM
appliance / Rust Linux guest, and classified what *kind* of application the
appliance is actually good at.

## 1. Two execution lanes

The appliance is really two machines. Pick the lane before porting.

| Lane | Where it runs | Storage | Best for |
|---|---|---|---|
| **A. Bare-metal appliance** | `rust/game-guest` on `arm-core`, browser wasm (`web/`) | none (embed assets) | small, deterministic, text/state-machine games and tools |
| **B. Rust Linux guest** | `rust/arm-run --boot --9p ./share` | host share mounted at `/v9fs` | CLI tools, data/weights, saves, batch jobs |

Lane B is where the `./share` disk matters. Lane A is the browser menu and has
no host filesystem yet (OPFS/9P is deferred). A candidate that needs persistent
files should target Lane B first.

## 2. What fits (and what does not)

**Sweet spot**

- text in / text out, 1–100 columns, no framebuffer;
- deterministic transitions, seeded RNG, no wall-clock dependency;
- small state and memory (Lane A: ~1 MiB allocator; Lane B: 20 MiB guest at
  scan time — the 3.19 guest is now 64 MiB);
- `no_std` Rust, or a static/freestanding ARM binary;
- turn-based or batch/CLI; data-driven content;
- disk reads for content packs, model weights, images, logs, and saves.

**Poor fit**

- Canvas/WebGL/Godot/Pygame/3D/audio projects;
- browser apps, web servers, databases, MCP/control planes;
- Python/Node runtimes in the guest (no interpreter is present; static armel
  glibc is also blocked by `CONFIG_KUSER_HELPERS=n`);
- large training jobs (small inference is fine);
- networking.

## 3. Strong candidates

### A. TINY 2.1 — tiny transformer (`xbox-hv/tiny-rs`, `tiny-rs-livive-net`)

- **What:** 367k-parameter, 4-layer transformer for letter-by-letter Q&A;
  380 KB of 8-bit weights; pure `#![no_std]` Rust core (`tiny-core`) with
  `TinyModel::think_greedy`; a std CLI and wasm driver already exist.
- **Why it fits:** text in/out, deterministic greedy decoding, no OS, small
  weights. It is a *real* application, not another puzzle game: a neural net
  running on the emulated ARM CPU.
- **Lane:** A (embed weights) or B (`TINY.BIN` from `/v9fs`).
- **Effort:** low–medium. Add an ARM driver/REPL or a `game-core` adapter with
  an “Ask” text action; reuse `tiny-cli`’s infer path; optionally expose the
  per-layer activity/telemetry that the DOS UI shows.
- **Caveat:** `xbox-hv/tiny-rs` has no LICENSE file (the released
  `tiny-rs-livive-net` is MIT); confirm provenance before vendoring.

### B. LodaLiteWeb (`llw-livive-net`)

- **What:** a deterministic `#![no_std]` text-browser/state-machine appliance:
  100×36 screen, contract, actions, help/manual/report/provenance, fixed
  buffers, MIT.
- **Why it fits:** it is already shaped like this appliance, just with a text
  browser instead of a game. Minimal host glue; emits its own screen and
  actions.
- **Lane:** A.
- **Effort:** low. Wrap `lodalite-web-rs::Machine` in a `game-guest` app and
  map its action set; decide whether it replaces or supplements the current
  menu.

### C. Lodolite — virtual NPU (`lodolite-livive-net`)

- **What:** zero-dependency `#![no_std]` cycle-accurate 16×16 INT8 systolic
  NPU simulator with deterministic telemetry; MIT. Its benchmarks can drive
  TINY through the simulated array.
- **Why it fits:** a systems demo — inspect wavefronts, utilization, and
  quantization on the appliance. Pairs naturally with TINY.
- **Lane:** A (interactive telemetry) or B (benchmark CLI).
- **Effort:** low–medium; the core is ready, it needs a text UI/action adapter.

### D. OCR / 4cast — small vision experiments (`ocr-livive-net`, `4cast-livive-net`)

- **What:** hand-written digit/image classifiers in Rust (centroid, k-NN,
  perceptron, MLP), wasm-bindgen front ends, native `examples/eval.rs`.
  `ocr` is MIT; `4cast` has no LICENSE file.
- **Why it fits:** text results, small arithmetic, disk-resident datasets.
  On Lane B the guest can read images/weights from `/v9fs` and print
  predictions or accuracy.
- **Lane:** B (images/weights on disk); Lane A only with embedded fixtures.
- **Effort:** medium. Strip the wasm boundary, choose inference-only with
  pretrained weights, and add a text/CLI or `game-core` adapter. Training
  10k images on the emulated CPU is not a good first target.

### E. Lokarta — World Maker (`lokarta`)

- **What:** the Python 100×30 ASCII RPG. A rewrite SOW is already written in
  `~/git/lokarta/rust_port.md`.
- **Lane:** A (or B for disk saves).
- **Effort:** medium–high (6–8 focused turns full, 2–3 for a vertical slice).

## 4. Medium / high-effort candidates

| Repo | What | Verdict |
|---|---|---|
| `grail-livive-net` | deterministic Git anchor index, Python 3.14 + SQLite | Excellent Lane B *concept* (index a repo on `/v9fs`); high effort unless rewritten in Rust |
| `seekdepth-game` | Python/Three.js 3D cube puzzle, 1P/2P/AI | 3D/UI; a text demake is a new design, not a port |
| `gm-livive-net`, `godot-dodeca` | Godot 3D Minesweeper (“Gem Miner”) | text demake only; high |
| `snake-01` | tiny Canvas snake | trivial text rewrite, low value |
| `Tiny-2.1`, `tiny-rs-livive-net` | DOS TINY + v86/js-dos demos | use the Rust `tiny-core`, not the DOS runtime |
| `tr-mini-livive-net` | translation transformer training/demo | inference subset could fit; training does not |
| `lumentera` | Pygame platformer | graphics/physics; not a fit |
| `bf-livive-net`, `game-pending`, `vacuum-town` | Canvas platformer/side-scroller | graphics; not a fit without a demake |

## 5. Not appliance material

`c3pa-explorer`, `kpi-dash`, `job-applier`, `research-desk-lab`, `mo-lab`,
`tool-ops`, `snow-cuad`, `archive`/`livive`, `cde`/`cde-book-workflow`,
`chatterbox`/`chtbx`/`dgen`/`loombench` (audio), `rasp` (audio),
`sprites`/`oblique`/`model-browser` (3D), `pp`/`pri`/`kor` (browser
playgrounds), `theseus-journal`/`corpus`/docs. These are web, server, media,
3D, or writing projects; the appliance has no framebuffer, network, audio, or
Python runtime.

## 6. Already ported / don’t duplicate

| Repo | Appliance title |
|---|---|
| `theseus` | Theseus (1P maze, autopilot) |
| `mine-sm` | Minesweeper (1P) |
| `cc-livive-net` | Colour Cube |
| `vendor/bym-livive-net` | Byte-Y-Mice |
| `vendor/umpire-livive-net` | UMPIRE (1P/2P) |
| `jpeckenpaugh.github.io/textcore` | Lokarta: Crow’s Curse (different from the Python World Maker) |

## 7. Recommended order

1. **TINY** — flagship “AI on the appliance” demo; no_std core already exists;
   optionally read `TINY.BIN` from `./share`.
2. **LodaLiteWeb** — cheapest high-value port; proves the appliance can host a
   non-game text application.
3. **OCR (inference-only)** — the first disk-backed vision app; read images
   from `/v9fs`, print results.
4. **Lodolite + TINY** — systems demo showing the NPU simulator driving the
   transformer.
5. **Lokarta World Maker** — RPG rewrite per the existing SOW.

Each of 1–3 is a separate, bounded SOW; start with a one-turn spike (data/API
mapping + a scripted transcript) before committing to the full port.

## 8. Disk notes for Lane B

- `make rust-boot RUST_BOOT_ARGS="--9p ./share"` mounts the host share at
  `/v9fs`; reads/writes are visible on the host immediately.
- Good uses: model weights, image datasets, save slots, logs, source trees,
  generated reports.
- No Python/Node in the guest. A Rust `std` ARM binary must be static and
  compatible with the kernel; `no_std` freestanding ELF is the known-good path.
- The browser appliance (Lane A) has no 9P yet; embed assets or wait for the
  OPFS lane (B13–B15).

## 9. Selection checklist

- Does it have a text UI or can it print a text result?
- Is it deterministic (or can the RNG/time be seeded/injected)?
- Can it fit in 1 MiB (Lane A) or 20 MiB (Lane B at scan time; 3.19 is 64 MiB)?
- Are the rules/engine already `no_std` Rust, or is a rewrite bounded?
- Can the data be embedded or read from `/v9fs`?
- Does it add a *new capability* to the menu (AI, vision, browser, disk tool)
  rather than another variant of an existing game?
