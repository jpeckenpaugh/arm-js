# Browser UMPIRE on the Rust CPU (wasm32) — 2026-12-06

**Status:** live. <https://arm-rs.livive.net/> runs the real freestanding ARM
`umpire-play` binary on `rust/arm-core` compiled to `wasm32`.

## What was built

- **`rust/arm-wasm`** — a `no_std` wasm32 `cdylib` that combines `arm-core`
  with a flat 4 MiB RAM, an ELF32 `ET_EXEC`/`EM_ARM` loader, and the
  `read`/`write`/`exit_group` syscall shim. Static buffers, no allocator, no
  `wasm-bindgen`. The built module is ~17 KiB.
- **ABI** — `arm_elf_ptr/cap`, `arm_load`, `arm_run(max_steps)`,
  `arm_out_ptr/len/clear`, `arm_in_ptr/cap/push/clear/eof`,
  `arm_pc`, `arm_exit_code`, `arm_fault`, `arm_loaded`.
  `arm_run` returns `budget` / `need_input` / `exited` / `fault` /
  `drain_output`. `read` with no queued input leaves the PC on the `SVC`; the
  host queues a line and resumes.
- **`web/`** — a minimal JS hypervisor (`hypervisor.js`) and terminal UI
  (`index.html`, `style.css`). JS only loads the ELF, moves stdin/stdout, and
  schedules bounded CPU slices; the guest owns the rules, score, and hash.
- **`make web` / `make web-check`** — build the machine and copy
  `arm-machine.wasm` + `umpire-play.elf` into `web/`; run the headless wasm
  transcript.
- **`scripts/arm-wasm-check.mjs`** — loads the ELF, feeds `n/r/p/s/r/p/q`,
  drains output, and asserts exit 0 and the five-round hash
  `0x48f2082f6ae60e09`.
- **Pages** — `.github/workflows/pages.yml` builds the wasm, runs the headless
  check, and deploys `web/`; `web/CNAME` pins `arm-rs.livive.net`.

## Repo rename

The GitHub fork was renamed `jpeckenpaugh/arm-js` →
`jpeckenpaugh/arm-rs-livive-net`; `origin` was updated and the old URL
redirects. Upstream remains `ozaki-r/arm-js`. The Pages site is a project site
on the custom domain, so assets use relative paths (`./...`).

## Verification

- `make web-check`: guest transcript matches the bare-metal and native
  results, including `FINAL score 1-2-2  hash 0x48f2082f6ae60e09`.
- `curl https://arm-rs.livive.net/`: 200; `hypervisor.js`, `style.css`,
  `arm-machine.wasm`, and `umpire-play.elf` all 200.
- Pages workflow `build` + `deploy`: success.

## Constraints / next

- `web/umpire-play.elf` is committed (Pages has no Docker build step). If the
  guest client changes, rebuild with `make umpire` and `make web`.
- The wasm module is rebuilt and tested in the Pages workflow on every push
  that touches `rust/arm-core`, `rust/arm-wasm`, `web/`, or the check script.
- Next: rebuild the guest ELF in CI (or pin its hash and verify), add a
  headless-browser smoke test, and reuse the same machine for B19 when the
  Linux boot path is ready.
