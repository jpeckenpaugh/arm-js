# UMPIRE on arm-rs — web demo

A browser `wasm32` machine runs the real freestanding ARM UMPIRE binary
(`umpire-play`) on the Rust A32 core (`rust/arm-core`). The JS hypervisor in
`hypervisor.js` only loads the ELF, moves stdin/stdout, and schedules bounded
CPU slices; the game rules live in the guest.

## Build

From the repository root:

```sh
make web
```

This builds `rust/arm-wasm` for `wasm32-unknown-unknown`, copies it to
`web/arm-machine.wasm`, and copies `share/umpire-play` to
`web/umpire-play.elf` (build the guest first with `make umpire` if it is
missing).

## Local check

```sh
node scripts/arm-wasm-check.mjs
python3 -m http.server 8000 --directory web
```

Open <http://localhost:8000/>.

## Deploy

GitHub Pages serves this directory (`main:/web`) at
<https://arm-rs.livive.net/>. `CNAME` pins the custom domain. The built
`.wasm` and `.elf` are committed because Pages has no build step in this
configuration; rebuild and re-copy them when the machine or guest changes.
