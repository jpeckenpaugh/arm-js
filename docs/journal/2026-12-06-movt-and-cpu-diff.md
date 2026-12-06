# 2026-12-06 — Finding the MOVT bug with a PC-range trace

## Symptom

The freestanding UMPIRE guest client ran under `qemu-arm` but diverged inside
arm-js starting at AI round 3, then 1–2 with different optimizations. The
canonical event log and hash differed, but the first two rounds matched.

## What did not work

- Comparing only the JSONL client output: it localized the bug to the AI
  arithmetic but not to an instruction.
- Adding a C payload for `splitmix64` (`14-splitmix`): it matched qemu, because
  GCC used a different code sequence (immediates/literal pools) than rustc.
- `HEADLESS_CPU_DEBUG`'s 24-instruction ring: useful for faults, but the run
  was not crashing; it produced wrong values.

## What worked

1. Build the same binary for `armv7-unknown-linux-gnueabi`, run the `diag`
   command under qemu and the guest, and confirm the `splitmix64` values
   differed from round 1.
2. Add an opt-in `HEADLESS_PC_TRACE=LO:HI` register tracer to `System.loop`.
3. Run qemu with `-one-insn-per-tb -d in_asm,cpu` and the emulator with the PC
   trace for the same function range.
4. Diff the register values per instruction. At `movt r1, #0x4149`:
   - before: `r1 = 0x5f1b`
   - after (guest): `r1 = 0x80005f1b`
   - expected: `0x41495f1b`

`movt` called `bitops.set_bits(reg, 16, 31, imm16)`, but `set_bits` expects
`(start, end) = (31, 16)`. The immediate's low bit became bit 31. Fixing the
range made the client match the oracle (`0x48f2082f6ae60e09`).

## Follow-on

The same client exposed the missing DSP halfword multiply family and
`PKHBT`/`PKHTB` (KI-11), and a `Number64.sub` borrow bug used by `MLS` in
compiler-builtins' 64-bit division. Payloads `14-splitmix` and `15-movt` guard
the arithmetic and the constant load; the full corpus is 15/15.

## Lesson

When two builds of the same source disagree, the fastest path is per-instruction
register comparison against qemu at a known PC range, not more end-to-end
output diffing. `HEADLESS_PC_TRACE` is kept for this.
