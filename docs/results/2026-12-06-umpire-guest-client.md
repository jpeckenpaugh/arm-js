# UMPIRE guest client — freestanding ARM binary in the Linux guest

Date: **2026-12-06**
Status: works. The guest runs a self-contained ARM binary that uses the real
`umpire-core` authority and emits canonical event JSONL.

## What was built

- `rust/umpire-guest/` — `no_std` staticlib (C ABI shim over
  `vendor/umpire-livive-net/core`): parses intent lines, applies them, renders
  canonical events, exposes score/hash/diagnostic getters.
- `misc/umpire-guest.c` — freestanding ARM `_start` adapter: raw `svc #0`
  read/write/exit, static buffers, no libc. This is the terminal client.
- `misc/build-umpire-guest.sh` — builds the Rust staticlib for
  `armv7-unknown-linux-gnueabi`, then links the C client inside the cached B10
  Docker toolchain image (`arm-linux-gnueabi-gcc -nostdlib -lgcc`).
- `misc/umpire-guest-demo.py` — boots the headless guest, runs the `basic`
  scenario through the client, and diffs the result against
  `vendor/umpire-livive-net/expected/basic.events`.

The client (not the host) owns the terminal I/O; the authority owns the rules.
`umpire-core` is unchanged.

## Build and test

```sh
sh misc/build-umpire-guest.sh          # -> share/umpire-guest
python3 misc/umpire-guest-demo.py      # boots once, diffs basic scenario
```

Expected demo result: `PASS` and a final line containing
`"hash":"0x48f2082f6ae60e09"`.

Interactive use:

```sh
./run-9p.sh
# in the guest:
/v9fs/umpire-guest
{"intent":"new_match","seed":42,"rounds":5}
{"intent":"play_move","move":"R"}
{"intent":"play_move","move":"P"}
{"intent":"play_move","move":"S"}
{"intent":"play_move","move":"R"}
{"intent":"play_move","move":"P"}
```

The same binary also runs under `qemu-arm` and produces the oracle output
byte-for-byte.

## CPU bugs this exposed and fixed

The client is a much broader CPU exercise than the small payloads, and it found
four real emulator defects:

1. **`MOVT` loaded the high half incorrectly.** `movt` called
   `bitops.set_bits(reg, 16, 31, imm16)` with the bit range reversed; the
   immediate's low bit became bit 31 (e.g. `movt r1,#0x4149` gave `0x8000`
   instead of `0x4149`). Any compiler-generated `movw`/`movt` constant was
   corrupt. Fixed to `set_bits(reg, 31, 16, imm16)`. Guarded by payload
   `15-movt`.
2. **`Number64.sub` dropped the borrow** when high words were equal, so
   `MLS`-based long division could return a negative low word. Fixed to a full
   64-bit subtract.
3. **ARMv6 DSP halfword multiply was unimplemented** (`SMULBB` and the
   `SMULxy`/`SMLAxy`/`SMLALxy`/`SMULWy`/`SMLAWy` family). Implemented.
4. **`PKHBT`/`PKHTB` were unimplemented** (`throw "PKH"`). Implemented.

Payload `14-splitmix` covers the UMPIRE coordinate-addressed AI arithmetic
(add/xor/shift/64-bit multiply/modulo); `15-movt` covers MOVW/MOVT.

## Caveat

This is a freestanding raw-syscall binary, not a glibc program. Static glibc
still cannot run because the stock guest kernel has `CONFIG_KUSER_HELPERS=n`
(see KI-9). No host bridge is required for this client.
