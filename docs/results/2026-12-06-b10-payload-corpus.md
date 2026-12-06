# B10/B11 phase 1 — Docker ARM payload corpus + QEMU differential

> **Update (later 2026-12-06):** the divergences below (D1–D3) were fixed and
> the corpus grew to **15/15** (added register ROR, user faults, splitmix64,
> MOVW/MOVT). D4 is a kernel `CONFIG_KUSER_HELPERS=n` constraint, not an
> emulator bug. See §8, `docs/known-issues.md` KI-10/KI-11, and
> `docs/status.md`. The body is the historical phase-1 snapshot.

**Date:** 2026-12-06
**Items:** B10 (cross-compiled ARM test payload corpus), B11 phase 1
(per-payload `qemu-arm` oracle)
**Status:** implemented, opt-in, run end-to-end. 7/11 payloads match; four
emulator divergences are recorded below as evidence for B16–B20.
**Base commit:** `0b49e50` (working tree, not committed)

This turn intentionally does **not** modify `js/*.js`, `eval.sh`,
`eval/guest_eval.sh`, or `eval/test_boot.py`. The default suite is unchanged;
this corpus is opt-in.

---

## 1. What was added

```text
eval/payloads/Dockerfile            cross-toolchain + qemu-user image
eval/payloads/build.sh              host entrypoint: docker build + compile
eval/payloads/compile.sh            in-container -O2 -static compile step
eval/payloads/src/payload.h         freestanding runtime (syscalls, libgcc)
eval/payloads/src/01-alu-cond.c     ...
eval/payloads/src/11-shift-boundary.c
eval/payloads/manifest.json         expected stdout + exit per payload
eval/payloads/.gitignore            ignores build/ and last_diff.json
eval/payload_diff.py                differential runner (oracle + guest)
docs/results/2026-12-06-b10-payload-corpus.md   this report
```

No existing source file was changed.

## 2. Docker recipe (cached toolchain)

`eval/payloads/Dockerfile` starts from `python:3.12-slim`
(`sha256:5b5fe805d367f8f5a359ded6ab2652b7f9a206453ee6ee789c0045ba6ec15016`,
Debian trixie) and installs `gcc-arm-linux-gnueabi`,
`libc6-dev-armel-cross`, `qemu-user`, `file`, `make`, `ca-certificates`.

At build time the image records the exact tools:

```text
cc: arm-linux-gnueabi-gcc (Debian 14.2.0-19) 14.2.0
qemu: qemu-arm version 10.0.13 (Debian 1:10.0.13+ds-0+deb13u1)
```

Only apt packages live in the image; sources are bind-mounted at run time, so
editing a payload does **not** rebuild the image (the apt layer stays cached).
The cached rebuild + compile takes ~5 s; the initial apt install ~45 s on a
warm network.

Exact commands:

```sh
# Build the image (idempotent; apt layer is cached)
docker build -t armjs-payload-builder:py312 eval/payloads

# Build/rebuild the corpus (runs build.sh: docker build + compile.sh)
sh eval/payloads/build.sh

# Or do both plus the differential in one command
python3 eval/payload_diff.py --build
```

Artifacts land in `eval/payloads/build/` (gitignored):
`*.bin`, `toolchain.txt`, `artifacts.txt` (size + sha256 per binary).

> Host note: this checkout runs on Apple Silicon (arm64). The container is
> native arm64; `qemu-arm` is the TCG user-mode emulator and executes the
> armel (ARMv5TE baseline) binaries correctly. `arm-linux-gnueabi-gcc`
> defaults to the ARMv5TE baseline, which is what the emulator should support
> first.

## 3. Corpus

All payloads are deterministic, print labeled lines (decimal or fixed-width
hex), and return a distinct exit code. They are built with:

```text
-O2 -static -nostdlib -ffreestanding -fno-builtin
-fno-unwind-tables -fno-asynchronous-unwind-tables
-Wl,-z,max-page-size=4096 -lgcc
```

`-nostdlib` means no glibc startup (see divergence D4); `-lgcc` keeps real
`__aeabi_uidiv` / `__aeabi_idivmod` / `__aeabi_uldivmod` division and the
32×32→64 helpers in the picture. All code, including `memcpy`/`memset`/
`memmove`/`memcmp`, is compiled into each payload.

| Payload | Coverage | Exit | Size |
|---|---|---:|---:|
| `01-alu-cond` | integer ALU, signed/unsigned condition codes, conditional selects | 21 | 3,876 |
| `02-shifts` | 32/64-bit shifts, rotates, logical/arithmetic | 22 | 4,068 |
| `03-multiply` | MUL, MLA, UMULL, SMULL, MLS pattern | 23 | 3,944 |
| `04-divide` | 32/64-bit signed/unsigned division and remainder via libgcc | 24 | 7,096 |
| `05-memops` | aligned word/byte/halfword load/store | 25 | 3,320 |
| `06-unaligned` | packed structs, unaligned loads/stores, byte assembly | 26 | 3,304 |
| `07-strings` | hand-written strlen/strcmp/memmove loops | 27 | 3,396 |
| `08-recursion` | recursion, mutual recursion, deep branch chains | 28 | 5,060 |
| `09-loops-struct` | insertion sort over a struct array, linked list | 29 | 5,528 |
| `10-bitfield` | bitfields, popcount, `clz`, sign extension, bit tests | 30 | 3,628 |
| `11-shift-boundary` | register shift-count boundaries (`Rs[7:0]`, ≥32) | 31 | 2,736 |

`eval/payloads/manifest.json` is the expected-output source of truth
(`armjs-payload-manifest/v1`). Its stdout values were captured from
`qemu-arm` and reviewed. The driver verifies `oracle == manifest` before
comparing the guest, so oracle or manifest drift fails loudly.

## 4. Differential runner

```sh
python3 eval/payload_diff.py --build       # build image + payloads, then diff
python3 eval/payload_diff.py --no-build    # reuse build/ + cached image
python3 eval/payload_diff.py               # auto: build if artifacts missing
```

The runner:

1. runs each binary under `qemu-arm` in the cached image (`--network none`);
2. boots `node misc/headless.js --9p <tmp share>` **once**, with the binaries
   copied into the share and mode 0755;
3. executes each from `/v9fs/<name>.bin`, using shell markers to delimit
   stdout (`__B10_BEGIN__`, `__B10_EXIT__`, `__B10_END__`);
4. compares stdout and exit status against the manifest and the oracle,
   prints a PASS/FAIL table, writes `eval/payloads/last_diff.json`
   (`armjs-payload-diff/v1`), and exits nonzero on any diff.

Robustness: per-payload timeout (`--timeout`, default 20 s), boot timeout
(`--boot-timeout`, default 180 s), and detection of
`[state] ... running=false`, `Catch an exception`, `GenerateCoprocessorException`,
`abort_not_impl`, and kernel oops/panic markers. When a payload crashes or
hangs, the runner records the payload with its evidence tail, boots a fresh
session, and continues with the remaining payloads. Both paths were exercised
with temporary guest-only trap/hang probes (`UDF #0`, busy loop); the runner
reported CRASH/TIMEOUT and continued after a second boot. Those probes were
removed and are not part of the corpus.

## 5. Result (2026-12-06)

Command:

```sh
python3 eval/payload_diff.py --no-build
```

```text
PAYLOAD              QEMU  ARMJS   STDOUT STATUS  NOTE
------------------------------------------------------
01-alu-cond            21     21    match PASS
02-shifts              22     22     DIFF FAIL    1 stdout line(s) differ
03-multiply            23     23     DIFF FAIL    1 stdout line(s) differ
04-divide              24     24     DIFF FAIL    7 stdout line(s) differ
05-memops              25     25    match PASS
06-unaligned           26     26    match PASS
07-strings             27     27    match PASS
08-recursion           28     28    match PASS
09-loops-struct        29     29    match PASS
10-bitfield            30     30    match PASS
11-shift-boundary      31     31     DIFF FAIL    9 stdout line(s) differ
------------------------------------------------------
summary: 11 total, 7 passed, 4 failed, 0 crashed, 0 timeout, 0 skipped
report: eval/payloads/last_diff.json
```

One boot, no guest crashes, no timeouts. All exit codes matched; every diff is
stdout data. The nonzero runner exit is expected until the CPU bugs are fixed.

## 6. Emulator divergences (evidence, not fixed here)

### D1 — register shift counts are masked to 5 bits; ≥32 semantics are wrong

`11-shift-boundary` (inline `lsl/lsr/asr` with a register count). ARM ARM:
for register-specified shifts the count is `Rs[7:0]`; LSL/LSR by ≥32 yield 0,
ASR by ≥32 yields all sign bits. arm-js behaves as if `Rs & 31`:

| count | instruction | qemu-arm | arm-js |
|---:|---|---|---|
| 32 | `asr r, 0x80000001, 32` | `ffffffff` | `00000000` |
| 33 | `lsl r, 0x89abcdef, 33` | `00000000` | `13579bde` |
| 33 | `lsr r, 0x89abcdef, 33` | `00000000` | `44d5e6f7` |
| 33 | `asr r, 0x80000001, 33` | `ffffffff` | `c0000000` |
| 33 | `asr r, 0x40000000, 33` | `00000000` | `20000000` |
| 233 | `lsl r, 0x89abcdef, 233` | `00000000` | `579bde00` |
| 233 | `lsr r, 0x89abcdef, 233` | `00000000` | `0044d5e6` |
| 233 | `asr r, 0x80000001, 233` | `ffffffff` | `ffc00000` |
| 233 | `asr r, 0x40000000, 233` | `00000000` | `00200000` |

`02-shifts` exposes the same bug through compiler-generated 64-bit shifts.
For `w = 0x0123456789abcdef << 9`, GCC emits a `lsl` by `n-32` lane that must
produce zero (233 after wrapping in `Rs[7:0]`); arm-js instead shifts by 9:

```text
qemu  w_lsl_hi 468acf13
armjs w_lsl_hi 579bdf13   == (0x89abcdef << 9) | (0x89abcdef >> 23)
```

The low half (`w_lsl_lo 579bde00`) is correct; only the ≥32 lane is wrong.

### D2 — SMULL high word uses unsigned operands

`03-multiply`:

```text
operands: sa = -123456789 (0xf8a432eb), sb = 987654321 (0x3ade68b1)
qemu  smull_hi fe4eceeb     (signed high)
armjs smull_hi 392d379c     (unsigned high of the same bit patterns)
qemu/armjs smull_lo 0400ac7b (both correct)
```

`umull_hi`/`umull_lo` match, and the low half of `smull` matches, so the
signed high-half computation is the defect (it behaves like `UMULL`).
This also affects signed-division strength reduction: an earlier probe of
`-1000 / 7` returned `0xe492479c` in the guest instead of `-142`.

### D3 — 64-bit division/remainder (`__aeabi_uldivmod`) is wrong

`04-divide`; 32-bit signed and unsigned division match, 64-bit does not:

```text
                 qemu                armjs
u64_div_hi       24924924            a0000000
u64_div_lo       92492490            b2492490
u64_rem_lo       00000000            24924924
s64_div_hi       ffffffff            00000000
s64_div_lo       ff6765fc            07ffffff
s64_rem_hi       ffffffff            ffffffae
s64_rem_lo       ffffe05c            2b5c7687
```

The dividend is `0xfffffffffffffff0 / 7 = 0x2492492492492490`. The result is
consistent with the D1 shift defect inside libgcc's long-division loop, but
that causal link was not proven; it is recorded as a separate failing payload.

### D4 — static glibc startup faults on the ARM kuser helper page

The corpus is freestanding because a normal static-glibc ARM binary cannot run
in this guest. Evidence:

```text
$ arm-linux-gnueabi-gcc -O2 -static hello.c -o hello   # printf("hello arm 42")
$ qemu-arm ./hello
hello arm 42        (exit 42)

guest: /v9fs/hello
Catch an exception(ffff0fe0): Permission Fault: ap2 == 1, ap10 == 1
[state] booted=true running=false
```

**Correction (2026-12-06):** this is *not* an arm-js MMU bug. The stock guest
kernel (`Image-3.10.29`) is built with `CONFIG_KUSER_HELPERS=n`, so it maps
`0xffff0000` as `MT_LOW_VECTORS` (privileged read-only, no user access) and
poisons the helper slots with `UDF`. The guest's own Linux PTE lacks
`L_PTE_USER`, and the emulator's AP=101 permission check matches ARMv7/QEMU.
Static glibc's `__aeabi_read_tp` jumps to `0xffff0fe0`, which is
architecturally inaccessible here and dies (now as a guest `SIGSEGV` rather
than an emulator halt, after KI-9). Making glibc work requires a guest kernel
with `CONFIG_KUSER_HELPERS=y`; no emulator change is warranted. Freestanding
raw-syscall payloads remain the supported corpus style.

## 7. Notes and next steps

- The four divergences are exactly the kind of evidence B11 is meant to
  produce. They are not fixed here (CPU work is B16–B20).
- The runner is standalone and opt-in; it does not touch `./eval.sh` or the
  default unittest suite. To make it a release gate, wire an opt-in
  `./eval.sh --payloads` (or CI job) later without changing default timing.
- Static glibc payloads require a kernel built with `CONFIG_KUSER_HELPERS=y`
  (see D4); keep them out of the default corpus until such an image exists.
- `docs/status.md` and the `docs/backlog.md` status column are left to the
  integrating turn (this subagent was scoped to phase 1 artifacts).

## 8. Follow-up fix — D1/D2/D3 resolved (2026-12-06)

The four divergences above were fixed by three minimal CPU/utility changes:

- **D1 (`js/armv7-cpu.js` `shift_c`)**: replaced the `Number64`-based LSL and
  the underlying `bitops.lsr`/`bitops.asr` calls with explicit `amount >= 32`
  handling per the ARM ARM (`Rs[7:0]` counts). LSL by 32 keeps `value[0]` as
  carry; LSR by 32 keeps `value[31]`; ASR by >=32 fills with `value[31]`.
  `bitops.lsr` now returns 0 for `n >= 32` and `bitops.asr` sign-fills for
  `n >= 32` (previously ASR #32 returned 0). `Number64.prototype.lsl` was
  corrected for `amount >= 32` too (it is now unused by `shift_c`).
- **D2 (`js/armv7-cpu.js`)**: new `mul_signed64()` sign-extends the operands,
  multiplies magnitudes with the unsigned `Number64.mul`, and two's-complement
  negates on differing signs. `SMULL`/`SMLAL` use it; `UMULL`/`UMLAL` stay
  unsigned.
- **D3 (`04-divide`)**: no separate change. With D1 fixed,
  `__aeabi_uldivmod`'s long-division loop produces the correct result, which
  confirms the shift defect was the cause.

Verification (same corpus, `--no-build`, one boot, no crashes/timeouts):

| Payload | Before | After |
|---|---|---|
| 01-alu-cond | PASS | PASS |
| 02-shifts | FAIL | **PASS** |
| 03-multiply | FAIL | **PASS** |
| 04-divide | FAIL | **PASS** |
| 05-memops | PASS | PASS |
| 06-unaligned | PASS | PASS |
| 07-strings | PASS | PASS |
| 08-recursion | PASS | PASS |
| 09-loops-struct | PASS | PASS |
| 10-bitfield | PASS | PASS |
| 11-shift-boundary | FAIL | **PASS** |

`python3 eval/payload_diff.py --no-build`: 11/11 passed, 0 failed.
`./eval.sh`: 21 tests OK (1 expected skip); boot, guest checks, 9P, trace
golden unchanged.

No new regression harness was added: the qemu differential corpus is the
regression. The register-shift operand fields (`Rs[7:0]`) are exercised by
payload 11 and match. Noted but not changed: register-shift type 3 should be
ROR, while `decode_reg_shift` returns `SRType_RRX` (3) for that encoding; no
payload exercises it.
