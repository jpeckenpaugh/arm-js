# 0005 — Scatter/gather replies in `Virtio9P`

**Status:** accepted (2026-12-05)

## Context

Linux 9p virtio uses scatter/gather for replies: descriptor 1 is often just a
tiny reply header (e.g. 11 bytes), with payload in following writable
descriptors. The original `Virtio9P.receive_request` wrote immediate replies
only into descriptor 1 and aborted when the reply was larger
(`reply too long: 334 > 11`). The async `send_reply` path already walked
descriptors 1, 2, 3…

The new Rust engine is synchronous, so all replies take the immediate path.

## Decision

Factor the scatter logic into `Virtio9P._write_reply(reply)` and use it from
both `receive_request` and `send_reply`.

## Consequences

- Immediate/synchronous replies of any size now work (mount, stat, readdir,
  reads).
- `_write_reply` still does not follow the descriptor `next` chain and does not
  check total writable capacity. This is a suspected contributor to KI-3
  (large-write corruption) and should be hardened:
  - follow `next` links,
  - stop/error if the chain runs out of bytes,
  - validate reply length against total writable bytes.
