# arm-rs game appliance — web demo

A browser `wasm32` machine runs the real freestanding ARM game appliance
(`game-appliance`) on the Rust A32 core (`rust/arm-core`). The JS hypervisor in
`hypervisor.js` only loads the ELF, moves stdin/stdout, and schedules bounded
CPU slices; the menu and all game rules live in the guest.

The guest boots straight into its own game menu, then asks for a play mode
where a game has more than one:

```text
1) Rock, Paper, Scissors    -> 1P vs computer / 2P hot-seat
2) Checkers                 -> 2P hot-seat
3) Theseus                  -> 1P autopilot puzzle
4) Lokarta                  -> 1P story
5) Chess                    -> 1P vs computer / 2P hot-seat
6) Minesweeper              -> 1P classic
7) Colour Cube              -> 1P puzzle
8) Byte-Y-Mice              -> 1P maze chase / demo auto-play
q) quit
```

The page is a single-screen appliance shell, not a project page: a compact app
bar (brand, live status, PC, info, reboot, power and source), a large terminal surface, and a
bottom action dock. The dock holds the guest-published action buttons and the
small keyboard button that slides open the raw-line form. Secondary material
(architecture, the eight games, hot-seat and debug notes, build sizes) lives in
the **About** sheet opened by the info button, so the terminal stays dominant on
phones and desktops. The shell is plain HTML/CSS with a few lines of inline JS
for the dialog; there is no framework or build step.

There is no pre-seeded match and no game logic in JavaScript. After each screen
the guest publishes the actions that are valid right now in a hidden OSC
sequence (`ESC ] 777 ; token|label ; ... BEL`); the hypervisor strips it from
the visible terminal and rebuilds the action row from it. Arrow keys control
up/down/left/right when the guest offers those actions; Space advances a guest
Step action. Typed input is hidden behind a small `⌨ debug` toggle and accepts
raw lines such as `MOVE R|P|S` and `MOVE <from> <to>`.

In Theseus autopilot, activating **Autopilot** starts host-paced continuous
stepping (700 ms); **Step** also advances/starts it, and **Take control** stops
it and returns to manual directions. The mouse is drawn as `^ > v <` to show
heading. The hypervisor module is cache-busted with `?v=` when its JS changes.

Lokarta is the textcore RPG: the guest renders sidecar ASCII art for the title,
adventurer portraits, town, forest, dialog, and battle screens, then a clean
character HUD, trimmed log, and numbered action menu. Custom names use the
hidden debug input; the normal view no longer shows the hash or internal ids.

Chess uses piece-first buttons: select a from-square, then a destination.
Chess 1P lets the guest's deterministic search answer as Black. Minesweeper is
a cursor board with Reveal/Flag; Colour Cube is a seeded 25-turn scramble with
18 face turns.

Byte-Y-Mice is the vendored deterministic maze-chase core: eat crumbs, use
cheese/shield/speed/boots, and avoid or befriend the cats and other creatures.
Walls use `+`/`-`/`|` runs and the mouse is drawn as a heading arrow (`^ > v <`). **Step** repeats the last
direction and can be host-paced by the browser's existing auto-step loop. The
**Demo auto-play** mode starts the guest's own simple crumb-seeking policy;
click **Take control** to return to manual play.

## Linux console

`/linux/` boots a real Linux + BusyBox 1.38.0 image on the same Rust A32 core
compiled to wasm32. The header selector chooses **3.19.8** (default) or
**4.19.325**; the page switches the asset set and initramfs load address
(`0x00800000` vs `0x01000000`). `rust/arm-linux-wasm` links the machine and
the Lodolite terminal (`lterm`) into one module; the page only schedules
`linux_run` slices, maps keys, and blits the framebuffer. Kernels are served
gzipped (`Image-3.19.8.gz`, `Image-4.19.325.gz`) and decompressed with
`DecompressionStream`.

To make the browser `/v9fs` show the host `share/` directory, `make
linux-wasm` packs it into `web/linux/v9fs.bin`. `linux.js` fetches that bundle
and copies it into the module's `ArchiveFs` before boot. Without it, the page
falls back to the built-in two-file `DemoFs` (`README`, `hello.txt`). The
bundle is read-only and committed under `web/linux/` for the Pages deploy; set
`LINUX_WASM_SHARE=DIR` to choose a different directory, or
`LINUX_WASM_SHARE=/nonexistent` to skip it.

Rebuild and check it with:

```sh
make linux-wasm
make linux-wasm-check
make linux-4.19-wasm-check
```

Both kernels' Images/DTBs/initramfs and `v9fs.bin` are committed under
`web/linux/` for the Pages deploy. The app bar's terminal icon links here from
the root appliance.

## Build

From the repository root:

```sh
make web
```

This builds `rust/arm-wasm` for `wasm32-unknown-unknown`, copies it to
`web/arm-machine.wasm`, and copies `share/game-appliance` to
`web/game-appliance.elf` (build the guest first with
`sh misc/build-game-app.sh` if it is missing). `web/umpire-play.elf` is kept
for the older single-game demo.

## Local check

```sh
node scripts/game-app-check.mjs
node web/actions.check.mjs          # parser grammar, DOM-free
node scripts/arm-wasm-check.mjs     # older umpire-play transcript
node scripts/arm-gpu-frame-check.mjs  # B28d 128×128 guest framebuffer hash
node scripts/gpu-demo-browser-check.mjs  # headless Chrome, both demo canvases
python3 -m http.server 8000 --directory web
```

Open <http://localhost:8000/> for the terminal and
<http://localhost:8000/gpu.html> for the GPU framebuffer demo.

## GPU framebuffer demo

`gpu.html` shows two independent framebuffer paths in responsive cards:

| Card | Source | Frame | Evidence |
|---|---|---|---|
| ARM GPU device | real `game-appliance.elf` on `arm-machine.wasm`, syscall 400 | 128×128 RGBA8 | FNV-1a 64 `0x09bf7db223e17525` |
| Human-in-the-Loop | published `ldlt_gpu_web.wasm` host sidecar | 320×320 RGBA8 at 10 fps | per-frame SHA-256 plus 50-frame sequence SHA-256 `82020feb3d31751e9d35b9d3fc414b01b707db319fd55dc65ada1a9d65a2b496` |

The ARM card boots the guest, feeds menu item `10`, and blits
`arm_gpu_fb_ptr/len/width/height` only after `arm_gpu_present_seq()` is
non-zero. It displays `arm_gpu_fnv1a64()` and checks it against both the pinned
value and a fresh FNV pass over the framebuffer bytes; JavaScript never
synthesizes the frame.

The Human card instantiates the published GLES sidecar and calls
`gpu_run_spin(2, frame)` every 100 ms. The transparent model is composited over
a CSS checkerboard. The **host GPU sidecar** label is deliberate: this is not
ARM guest rendering. `gpu-demo-browser-check.mjs` serves the directory, loads
the page in headless Chrome, reads both canvases back, asserts the hashes and
dimensions, and writes a screenshot (default under the system temp directory;
pass `--out` to choose a path).

`ldlt_gpu_web.wasm` is the canonical published sidecar artifact copied from
the `ldlt-gpu` repository. Its sha256 is
`24ff34a36ca3ab2ba94cb4237aa704b1245b2de4b87329c41dda37e600020e06`, matching
`ldlt-gpu/web/manifest.json`. Re-copy it when the published sidecar moves.

`scripts/game-app-check.mjs` loads `share/game-appliance` into the wasm machine
and plays a scripted menu transcript: UMPIRE 1P seed 42 with `r,p,s,r,p`
(ending at hash `0x48f2082f6ae60e09`), then a Checkers opening `20 16` /
`8 12`, then a Theseus autopilot smoke test. It also verifies the machine ABI
version is 1.

## Deploy

GitHub Pages serves this directory (`main:/web`) at
<https://arm-rs.livive.net/>. `CNAME` pins the custom domain. The built
`.wasm` and `.elf` are committed because Pages has no build step in this
configuration; rebuild and re-copy them when the machine or guest changes. All
asset paths are relative so the site works from any prefix.
