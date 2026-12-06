# 2026-12-06 — KI-8 is a virtio used-ring wrap bug, not a seek bug

## Symptom

`tail -n 1 /v9fs/huge.txt` on a 1 MiB share oopsed the guest. The docs had
recorded it as a v9fs `readpage`/seek or Rread-scatter problem because
sequential reads (`wc`) and `head` worked.

## What we actually observed

Capturing the guest console under `node misc/headless.js --9p <share>` gave:

```text
bad magic number for tty struct (204:64) in tty_write
...
WARNING: at include/linux/kref.h:47 0xc00b7b34()
... Comm: sh ...
Unable to handle kernel NULL pointer dereference at virtual address 00000028
pc : [<c00b80ac>]
```

So the console `tty_struct` was already corrupted; the fault was the next tty
operation, not a 9p request. The `Comm: tail` / `0x82` variant in the issue is
the same failure at a different point.

Key repro refinements:

- No guest write is needed: with a host-created 1 MiB share,
  `wc -c; wc -c; tail -n 1` crashes, while one `wc` + `tail` does not.
- `tail -n 1` does not seek on this mount; it scans forward. The 9p TREAD
  stream was sequential 0, 4096, ... at an unaligned start, with normal Rread
  replies (`size = 4107`, exactly the writable capacity).
- The failure is cumulative, roughly > 2.7 MiB of 9p reads (fewer/more
  depending on msize/cache mode), i.e. ~900 completions.

## Root cause

`VirtioVring.consume_desc` in `js/virtio.js` used the raw used index:

```js
var used_addr = idx_addr + 2 + idx * 8;   // wrong after idx == QueueNum
```

The used ring array is only `QueueNum` (256) entries. From completion 256 the
device wrote `{id, len}` pairs past the end of the array. A guest RAM dump at
the crash showed entries marching through physical `0xd62000 + n*8` and
overwriting the console `tty_struct` at `0xd63cc0`; the tty magic read back as
`0x100b` (4107, an Rread reply length), which is exactly the `len` field of a
used-ring element.

## Fix

`used->ring` is indexed modulo `QueueNum`; `used->idx` keeps the full 16-bit
counter:

```js
var num = this.mmio.get_queue_num() || 1;
var used_addr = idx_addr + 2 + (idx % num) * 8;
...
this.memctlr.st_halfword_fast(idx_addr, (idx + 1) & 0xffff);
```

No change to the Rust engine, virtio descriptor parsing, or reply scatter was
needed. Replies always fit their writable chains and host bytes were always
correct.

## Verification

- `node misc/virtio-usedring-test.js`: 20 completions through an 8-slot ring,
  asserts slot reuse, no out-of-bounds writes, and the `0xffff -> 0` idx wrap.
  Fails on the old code.
- Guest: host 1 MiB (`wc; wc; tail`), guest-written 1 MiB (`write; wc; tail`),
  host 2 MiB (`wc; tail`), and host 4 MiB (`wc; wc; tail`) all print the last
  line with no oops.
- Default `cache=none`, `cache=loose`, and an `msize=1024` remount all pass.

## Lesson

Used/avail rings are fixed-size circular arrays; indices are monotonic and must
be reduced modulo the queue size for array access. A large-read workload is a
good stress test for ring accounting because it crosses the wrap boundary many
times.
