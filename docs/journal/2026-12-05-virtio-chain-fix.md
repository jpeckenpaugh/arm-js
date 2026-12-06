# 2026-12-05 — virtio descriptor chain fix (KI-2/KI-3)

Follow-up to the initial headless/9P session. This documents the root cause of
the guest-write failures and the fix.

## Symptom

- 2 KiB guest write: `head: standard output: Bad address` and a 0-byte host
  file.
- 10 KiB guest write: `bad magic number for tty struct (204:64) in tty_write`,
  NULL deref, kernel oops (`Comm: head`).
- Small writes (`echo hello > /v9fs/x`) worked.

## Trace

With `HEADLESS_9P_TRACE=1`, a TWRITE showed:

```text
req id=118 tag=1 size=23 needed=2023 count=2000 head=0 first_write=3
chain=[0{len=23,fl=1,nx=1} 1{len=1476,fl=1,nx=2} 2{len=524,fl=1,nx=3}
       3{len=4076,fl=3,nx=4} 4{len=20,fl=2,nx=5}]
```

The request header was 23 bytes, the payload was in descriptors 1–2
(readable), and the reply header was descriptor 3 (writable). The old code read
only descriptor 0 and wrote the RWRITE reply to descriptor 1 — i.e., into the
guest's payload buffer.

Additionally, `VirtioVring.get_desc` read `next` at offset 12 and `flags` at
offset 14. The virtio spec has `flags` at 12 and `next` at 14; the fields were
swapped.

## Fix

`js/virtio.js`:

- Correct `get_desc`/`fill_desc` offsets.
- `_desc_chain()` follows `next` while `flags & NEXT`.
- `receive_request()` collects readable descriptors, determines the TWRITE
  length from `count` at offset 19, builds a contiguous frame, patches the 9P
  `size`, and passes it to the Net9p/Rust9p adapter.
- `_write_reply()` writes across the writable chain from the first writable
  descriptor and checks total capacity.
- `VirtioVring.notify_callback` forwards the queue index for the used ring.

## Verification

- `yes | head -n 1000 > /v9fs/med.txt` → host 2,000 bytes.
- `yes | head -n 5000 > /v9fs/big.txt` → host 10,000 bytes, `wc -l` = 5,000,
  `head -n 1` = `y`.
- `yes | head -n 500000 > /v9fs/huge.txt` → host 1,000,000 bytes.
- `echo one; echo two >>` → host 8 bytes.
- `./eval.sh --json` → 22 tests, 20 passed, 2 skipped; 37/37 guest checks.

## Residual

`tail -n 1 /v9fs/huge.txt` still oopses (`Comm: tail`, null deref at 0x82).
Sequential reads work; this is a separate large-file seek/readpage issue
(KI-8).

## Lesson

When integrating a synchronous 9P engine with Linux's virtio transport, never
assume a single request/response buffer. Read and write the full descriptor
chain, and verify `flags`/`next` offsets against the spec.
