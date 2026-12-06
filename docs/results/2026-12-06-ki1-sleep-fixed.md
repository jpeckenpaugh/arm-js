# KI-1 fixed — `sleep` returns (CP1/FPA trap + LDRT writeback)

Date: **2026-12-06**
Status: resolved. No changes to the SP804 model or `js/vexpress.js`
`DualTimer`.

## What the fault actually was

`Catch an exception(0001d580): GenerateCoprocessorException(cp=1, mcr
inst=ee010190)` was **not** a misdecode, wrong ARM/Thumb state, or a bad
fetch. The bytes at guest VA `0x1d580` were dumped under
`HEADLESS_CPU_DEBUG=1` and matched `initramfs.cpio.lzo`'s `/bin/busybox`
byte-for-byte:

```text
[cpu] coprocessor fault pc=0001d580 inst=ee010190 cpsr=0010000000016 T=0 mode=0x10
[cpu] mem 0001d560: ... e3500000 ee010190 bd9f8120 be011180 ee044181 ...
```

- ELF: `EXEC`, ARM, static, load `VA 0x8000 <- file offset 0`; `0x1d580` is in
  `.text`.
- `ee010190` decodes as `MCR p1, #0, r0, c1, c0, #4`.
- The trace showed a normal `bl`/return path into `0x1d57c`/`0x1d580`.

The busybox build is **FPA/soft-float** (`CONFIG_FEATURE_FLOAT_SLEEP=y`);
the kernel is built with `CONFIG_FPE_NWFPE=y` and boots
`NetWinder Floating Point Emulator V0.97`. CP1 instructions are supposed to
trap as undefined and be emulated by NWFPE. `ee010190 & 0x0e000010 ==
0x0e000010` and `& 0x00f00000 == FLT_CODE`, i.e. `FLT` (int→double) in
`sleep_main`'s `duration += xatoul_sfx(...)`.

## Two independent emulator bugs

1. **Unhandled coprocessor trap aborted the host loop.** `mcr_a1`/`mrc_a1`
   threw `"GenerateCoprocessorException(...)"` for cp != 15, which `System.loop`
   treated as fatal. CDP/LDC already used `throw "UND"` → guest
   `undefined_instruction()` vector. MCR/MRC now do the same, and the
   execute-time catch handles `"UND"`.
2. **`ldrt_a1` lost the post-indexed writeback.** NWFPE's look-ahead loop
   (`.Lx1: ldrt r6, [r5], #4` in `arch/arm/nwfpe/entry.S`) re-read the same
   instruction forever because `r5` never advanced. That is why the earlier
   "CP1 no-op" experiment left the CPU spinning in
   `nwfpe_enter`/`emulate` rather than idle. `ldrt_a1` now implements P/U/W
   exactly like `ldr_imm`.

## Validation

```text
~ # sleep 1; echo M1
M1
~ # sleep 0.2; echo M2
M2
~ # sleep 1s; echo M3
M3
~ # sleep 2; echo M4
M4
~ # cat /proc/uptime
2.45 1.48
~ # echo AFTER; date
AFTER
Thu Jan  1 00:00:02 UTC 1970
~ # 
```

The emulator stays `running=true` throughout. `./eval.sh --fast` passes.

## Remaining concern (not this bug)

Guest time still runs slower than wall time because SP804 timer callbacks are
driven by `setTimeout(..., 10 ms)` callback count rather than elapsed host
time (see `2026-12-06-b05-timer-probe.md`). This scales how long `sleep 1`
takes but no longer prevents it from returning.

## Tests

- `eval/guest_eval.sh`: added `sleep 1 && ok sleep`.
- `eval/test_boot.py`: added `sleep` to `EXPECTED`; removed the
  `test_sleep` skip.
