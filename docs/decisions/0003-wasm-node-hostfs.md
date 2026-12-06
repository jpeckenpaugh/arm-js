# 0003 — wasm C ABI + JS `HostFs` for integration

**Status:** accepted (2026-12-05)

## Context

We needed to run the Rust 9P engine inside the existing JavaScript emulator
(Node harness first, browser later) without rewriting the virtio layer.

## Decision

Compile `rust/arm9p-wasm` to `wasm32-unknown-unknown` as a `cdylib` with a
small C ABI:

```text
init()
alloc(len) -> ptr
dealloc(ptr, len)
handle_request(req_ptr, req_len, out_ptr, out_cap) -> reply_len
```

Filesystem access is delegated to JS through `env.host_*` imports. In Node,
`misc/rust9p.js` implements them over a real directory (`ShareFs`) and exposes
a `Rust9p` adapter shaped like `Net9p`, so `js/virtio.js` is unchanged apart
from the scatter fix.

## Alternatives considered

- **N-API native addon**: no wasm, but heavier build/platform coupling.
- **WASI preopens**: easy in Node, awkward in the browser and not a good fit
  for the emulator's in-process virtio path.
- **wasm-bindgen**: more ergonomic but pulls in `std`/JS glue conventions; the
  raw C ABI is smaller and explicit.

## Consequences

- The protocol core stays `no_std`; only the shim uses `std` for the wasm
  allocator/panic handling.
- A build step is required before `--9p` works; `run-9p.sh`/`eval.sh` build it
  if missing.
- No async host IO: JS imports are synchronous. A Worker/OPFS or event wrapper
  is still needed for a main-thread async browser backend.
- Memory views must be refreshed after wasm allocations; handled in
  `misc/rust9p.js`.
