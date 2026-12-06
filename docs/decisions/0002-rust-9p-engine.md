# 0002 — Rust `no_std` 9P engine with a synchronous HostFs

**Status:** accepted (2026-12-05)

## Context

`js/9p.js` implements 9P2000.u as a callback object: handlers mutate state and
later call `net9p.send_reply(...)`. We want a portable replacement suitable
for the eventual Rust core. The async host-FS behavior is the main design
question.

## Decision

Implement a pure request/response state machine in `rust/arm9p`:

```text
handle(request_frame) -> reply_frame
```

- `#![no_std]` + `alloc`.
- Explicit fid table, QIDs, stat encoding, and `Rerror` handling.
- Host access via a **synchronous** `HostFs` trait.
- Full 9P2000.u message set used by Linux, including `Tflush`/`Tauth`.

## Alternatives considered

- **Async event machine now** (`Step::Call` / `resume`): more faithful to the
  JS callback model, but significantly more code before anything boots.
- **`std` + filesystem**: faster to write, but loses portability and the
  `no_std` goal.
- **Keep JS `Net9p`**: no port progress.

## Consequences

- The engine is testable without booting (11 tests) and easy to fuzz.
- Synchronous is sufficient for native/headless and for a browser Worker with
  OPFS synchronous access handles.
- A main-thread async browser backend would need the `Step`/`resume` wrapper;
  all continuation state already lives in `Machine`.
- `Entry` is a u32 host handle; QID paths use it. Stat mode is propagated from
  the host, so executable files work from `/v9fs` (B09).
