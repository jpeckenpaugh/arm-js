# UMPIRE guest client — freestanding ARM binary in the Linux guest

Date: **2026-12-06**
Status: works. The guest runs a self-contained ARM binary that uses the real
`umpire-core` authority and emits canonical event JSONL.

## What was built

- `rust/umpire-guest/` — `no_std` staticlib (C ABI shim over
  `vendor/umpire-livive-net/core`): parses intent lines, applies them, renders
  canonical events, exposes score/hash/diagnostic getters.
- `misc/umpire-guest.c` — freestanding ARM `_start` adapter: raw `svc #0`
  read/write/exit, static buffers, no libc. This is the canonical JSONL
  client.
- `misc/umpire-play.c` — the interactive menu client (same staticlib): `n`
  new, `n <seed>` new with seed, `r`/`p`/`s` moves, `x` reset, `q` quit.
  Compact round/score output, no JSON typing.
- `misc/build-umpire-guest.sh` — builds the Rust staticlib for
  `armv7-unknown-linux-gnueabi`, then links both C clients inside the cached
  B10 Docker toolchain image (`arm-linux-gnueabi-gcc -nostdlib -lgcc`).
- `misc/umpire-guest-demo.py` — boots the headless guest, runs the `basic`
  scenario through the JSONL client, and diffs the result against
  `vendor/umpire-livive-net/expected/basic.events`.
- `misc/umpire-play-demo.py` — boots the guest, drives the menu client
  (`n r p s r p q`), and checks every round line plus the final hash.

The client (not the host) owns the terminal I/O; the authority owns the rules.
`umpire-core` is unchanged.

## Build and test

```sh
sh misc/build-umpire-guest.sh          # -> share/umpire-guest, share/umpire-play
python3 misc/umpire-guest-demo.py      # canonical JSONL scenario
python3 misc/umpire-play-demo.py       # menu client transcript + hash
```

Expected demo result: `PASS`, with a final line containing
`"hash":"0x48f2082f6ae60e09"` (JSONL) or
`FINAL score 1-2-2  hash 0x48f2082f6ae60e09` (menu).

## Interactive menu

```sh
./run-9p.sh
# in the guest:
/v9fs/umpire-play
```

```text
UMPIRE RPS-0
n new  q quit
> n
seed 42  round 1/5  score 0-0-0
r rock  p paper  s scissors  x reset  q quit
> r
R1 you R ai P -> LOSS  score 0-1-0
> p
R2 you P ai R -> WIN  score 1-1-0
> q
```

Keys: `n` new (seed 42), `n <seed>` new with a decimal seed, `r`/`p`/`s`
moves, `x` reset, `q` quit. Input is line-oriented (press Enter), which works
on the guest's canonical serial console. The menu prints on start, after a new
game, after reset, and on invalid input; between moves it prints only `> `.
The final line is `FINAL score W-L-D  hash 0x...`.

## Interactive use (JSONL client)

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
