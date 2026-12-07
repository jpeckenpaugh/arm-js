# arm-rs game appliance — web demo

A browser `wasm32` machine runs the real freestanding ARM game appliance
(`game-appliance`) on the Rust A32 core (`rust/arm-core`). The JS hypervisor in
`hypervisor.js` only loads the ELF, moves stdin/stdout, and schedules bounded
CPU slices; the menu and all game rules live in the guest.

The guest boots straight into its own text menu:

```text
1) Rock, Paper, Scissors — 1P
2) Rock, Paper, Scissors — 2P
3) Checkers — 2P
4) Theseus — maze mouse
q) quit
```

There is no pre-seeded match and no game logic in JavaScript. After each screen
the guest publishes the actions that are valid right now in a hidden OSC
sequence (`ESC ] 777 ; token|label ; ... BEL`); the hypervisor strips it from
the visible terminal and rebuilds the action row from it. Typed input is hidden
behind a small `⌨ debug` toggle and accepts raw lines such as `MOVE R|P|S` and
`MOVE <from> <to>`.

In Theseus autopilot, activating **Autopilot** starts host-paced continuous
stepping (700 ms); **Step** also advances/starts it, and **Take control** stops
it and returns to manual directions. The mouse is drawn as `^ > v <` to show
heading. The hypervisor module is cache-busted with `?v=` when its JS changes.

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
python3 -m http.server 8000 --directory web
```

Open <http://localhost:8000/>.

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
