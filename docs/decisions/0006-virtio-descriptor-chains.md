# 0006 — Traverse virtio descriptor chains for 9P

**Status:** accepted (2026-12-05)

## Context

Linux 9p virtio uses zero-copy scatter/gather. `VirtioVring.get_desc` read
`flags` from offset 14 and `next` from offset 12, but the virtio descriptor
layout is `addr[8], len[4], flags[2], next[2]` (flags at 12, next at 14).
`Virtio9P.receive_request` only read descriptor 0, and `_write_reply` always
started at descriptor 1.

Consequences:

- TWRITE payload descriptors were never read; the server saw a 0-byte write.
- RWRITE replies were written into the TWRITE payload pages, corrupting guest
  memory (`head: Bad address`, tty corruption, kernel oops).
- Large/two-page writes failed; small writes happened to work because their
  payload fit in descriptor 0.

## Decision

- Correct the descriptor layout in `get_desc`/`fill_desc`.
- Walk the chain from the head descriptor in `receive_request`.
- Gather the full readable request into a contiguous frame:
  - use the 9P `size` field for normal messages,
  - for TWRITE (id 118), read `count` at offset 19 and use `23 + count`,
  - patch the frame's 9P `size` field before dispatching.
- Write replies across the writable descriptor chain, following `next`, and
  validate total capacity.
- `VirtioVring.notify_callback` passes the queue index through so the used ring
  is updated with the correct head.

## Alternatives considered

- **Patch only the 9P engine** to read from multiple descriptors: impossible
  without the virtio layer exposing the chain.
- **Keep the async `send_reply` path only**: the Rust engine is synchronous;
  immediate replies need chain support too.

## Consequences

- 2 KiB, 10 KiB, and 1 MiB guest writes are byte-correct.
- Large sequential reads (`wc`) and large-file `tail` work. The earlier
  large-file `tail` oops (KI-8) was a separate bug: the virtio used-ring index
  did not wrap modulo `QueueNum`. See the 2026-12-06 KI-8 journal entry.
- `send_reply` (legacy async Net9p) uses the last reply chain; multiple
  concurrent async requests would need per-tag reply state. The headless path
  is synchronous and unaffected.
