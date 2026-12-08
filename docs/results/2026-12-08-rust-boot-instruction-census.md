# Instruction census: full JS boot to the guest shell (2026-12-08)

Measurement of every A32 instruction the **JavaScript** core decodes while
booting the real vexpress guest (`Image-3.10.29` + `initramfs.cpio.lzo` +
`vexpress-armjs.dtb`) to the shell prompt `~ # `.  The goal is to tell the Rust
CPU port (`rust/arm-core`) which encodings/decode classes the kernel + busybox
actually execute, not to implement them.

- Harness: `misc/instruction-census.js` (opt-in; `js/*.js` is unmodified)
- Run: `make instruction-census` (Docker-free) or the direct command below
- Run mode: `HEADLESS_DETERMINISTIC_TIME=1`, stopped at the first shell prompt
- Result is repeatable: two consecutive runs produced identical totals and
  identical per-mnemonic counts.

## How to reproduce

```sh
# Whole thing, writes eval/instruction-census.json:
make instruction-census

# Direct (same effect), e.g. a custom output path:
HEADLESS_DETERMINISTIC_TIME=1 node misc/instruction-census.js \
    --max-insns 600000000 --max-seconds 600 \
    --out /tmp/instruction-census.json --quiet

# See the serial console while it runs:
… --uart
```

The harness boots the same images as `misc/headless.js`, hooks
`System.prototype.count_inst` / `CPU.is_valid` / `CPU.undefined_instruction`
and the `abort_*` decoders at runtime, and stops at the **next decoded
instruction** after the UART emits `~ # `.  It also stops on a decode abort,
on an instruction budget (`--max-insns`, default 600M), or after
`--max-seconds` (default 900s).  Exit codes: `0` prompt/clean halt, `2`
budget/timeout, `3` JS emulator hit an unsupported instruction.

`./eval.sh --fast` and plain `node misc/headless.js` are unchanged; the census
is a separate script and a separate Make target.

## Totals

| metric | value |
|---|---:|
| decoded instructions (incl. implicit NOPs) | **14,095,272** |
| retired (`system.n_instructions`) | 14,095,080 |
| implicit NOPs seen by `is_valid()` (`MOV r0,r0`) | 388 |
| distinct decoded mnemonics | **119** |
| halt reason | `shell-prompt` |
| decode aborts (`UNKNOWN`/`NOT IMPLEMENTED`/SIMD/VFP) | **0** |
| guest UND deliveries | 21 |
| PC range observed | `0x00008000` – `0xffff11c4` |

The JS core never hit an unsupported encoding on this boot: the only
non-instruction outcome is the expected userspace coprocessor probe described
below.  The small gap between the decoded total and retired count is decoded
instructions that faulted into the UND/abort delivery path before retirement.

## PC ranges (actual maps)

| PC range | instructions | meaning |
|---|---:|---|
| `0x00008000`–`0x000fffff` | 181,084 | early kernel image + **statically-linked busybox** (`/init`, `sh`) |
| `0x00100000`–`0x007fffff` | 94 | low RAM |
| `0xc0000000`+ | 13,914,094 | kernel virtual (`0xc0008000` image, vectors, driver code) |
| everything else | 0 | no user/high mappings reached |

Finer 64 KiB histogram of the sub-`0xc0000000` PCs:

| 64 KiB page | instructions |
|---|---:|
| `0x00000000` (`0x8000`–`0xffff`) | 39,026 |
| `0x00010000` | 26,480 |
| `0x00020000` | 96,320 |
| `0x00030000` | 19,258 |
| `0x00150000` | 8 |
| `0x00190000` | 86 |

So the userspace ELF (busybox) runs at `0x00008000`–`0x0003ffff`; the `0x0015…`
and `0x0019…` hits are the few low-RAM accesses from the kernel image.  The
kernel proper executes from its virtual mapping `0xc0000000`+ after the MMU is
enabled.

## Unknown / undefined outcomes

21 `UND` deliveries, all identical:

| pc | inst | classification |
|---|---|---|
| `0x000335bc` | `0xecac420c` | `STC`/`LDC` to coprocessor 2 (VFP/NEON probe), cond=`1110` |

This is userspace probing for a coprocessor it does not use; the JS core
delivers the guest UND vector (SIGILL), busybox catches it, and execution
continues.  It is not a kernel-path gap.  No `SWP`, no saturating arithmetic
(`QADD`/`QSUB`/…), and no SIMD/VFP data-processing instruction was executed.

## Full mnemonic histogram

Rust status is against the current `Op` enum / `decode()` in
`rust/arm-core/src/cpu.rs`: `yes` = decoded/executed, `partial` = decodes to a
nearby Op but the architectural semantics are not modelled, `no` = would trap
as `Trap::Undefined` (or is rejected before decode).

| # | JS mnemonic | count | Rust | note |
|---:|---|---:|---|---|
| 1 | `b` | 2076564 | yes |  |
| 2 | `mov_reg` | 1131972 | yes |  |
| 3 | `ldr_imm` | 990652 | yes |  |
| 4 | `cmp_reg` | 946276 | yes |  |
| 5 | `cmp_imm` | 837799 | yes |  |
| 6 | `add_reg` | 791646 | yes |  |
| 7 | `sub_imm` | 658479 | yes |  |
| 8 | `add_imm` | 627043 | yes |  |
| 9 | `str_imm` | 485284 | yes |  |
| 10 | `mov_imm_a1` | 401565 | yes |  |
| 11 | `ldrb_imm` | 395602 | yes |  |
| 12 | `ldm` | 289186 | yes |  |
| 13 | `rsb_reg` | 268822 | yes |  |
| 14 | `bl_imm` | 257904 | yes |  |
| 15 | `stmdb` | 249386 | yes |  |
| 16 | `strb_imm` | 244029 | yes |  |
| 17 | `ldr_lit` | 233820 | yes |  |
| 18 | `mcr_a1` | 228965 | no | MCR (coproc write) — no Op |
| 19 | `bic_imm` | 213404 | yes |  |
| 20 | `and_imm` | 197716 | yes |  |
| 21 | `ldrh_imm` | 186061 | yes |  |
| 22 | `tst_imm` | 168674 | yes |  |
| 23 | `sxth` | 166907 | yes |  |
| 24 | `stm` | 151299 | yes |  |
| 25 | `ldrb_reg` | 135090 | yes |  |
| 26 | `rsb_imm` | 120173 | yes |  |
| 27 | `and_reg` | 117197 | yes |  |
| 28 | `sub_reg` | 93411 | yes |  |
| 29 | `eor_reg` | 92952 | yes |  |
| 30 | `str_reg` | 91891 | yes |  |
| 31 | `ubfx` | 82030 | yes |  |
| 32 | `ldr_reg` | 81314 | yes |  |
| 33 | `lsr_imm` | 67619 | yes |  |
| 34 | `lsl_imm` | 66924 | yes |  |
| 35 | `uxth` | 61946 | yes |  |
| 36 | `ldrd_imm` | 61049 | yes |  |
| 37 | `asr_imm` | 60727 | yes |  |
| 38 | `strb_reg` | 60117 | yes |  |
| 39 | `orr_reg` | 58980 | yes |  |
| 40 | `lsl_reg` | 45001 | yes |  |
| 41 | `strh_imm` | 36856 | yes |  |
| 42 | `mvn_imm` | 33396 | yes |  |
| 43 | `mrs` | 32651 | no | MRS — no Op |
| 44 | `strd_imm` | 32249 | yes |  |
| 45 | `cps` | 31281 | no | CPS — no Op |
| 46 | `orr_imm` | 29260 | yes |  |
| 47 | `msr_reg_sys` | 27548 | no | MSR reg — no Op |
| 48 | `pld_imm` | 24357 | no | PLD — cond=0xf; decode rejects 0xf |
| 49 | `lsr_reg` | 23066 | yes |  |
| 50 | `eor_rsr` | 22965 | yes |  |
| 51 | `mla` | 21708 | yes |  |
| 52 | `teq_imm` | 20937 | yes |  |
| 53 | `uxtb` | 18196 | yes |  |
| 54 | `ldrex` | 16127 | no | LDREX — no Op |
| 55 | `strex` | 16127 | no | STREX — no Op |
| 56 | `orr_rsr` | 14904 | yes |  |
| 57 | `blx_reg` | 14320 | yes |  |
| 58 | `adc_imm` | 13434 | yes |  |
| 59 | `cmn_imm` | 13276 | yes |  |
| 60 | `ror_imm` | 12884 | yes |  |
| 61 | `adc_reg` | 10546 | yes |  |
| 62 | `bic_reg` | 10028 | yes |  |
| 63 | `umull` | 9313 | yes |  |
| 64 | `teq_reg` | 8803 | yes |  |
| 65 | `dsb` | 8599 | no | DSB barrier — cond=0xf |
| 66 | `sbc_reg` | 8507 | yes |  |
| 67 | `mov_imm_a2` | 8227 | yes |  |
| 68 | `clz` | 8092 | yes |  |
| 69 | `mvn_reg` | 6875 | yes |  |
| 70 | `ldrsh_imm` | 6776 | yes |  |
| 71 | `sbc_imm` | 6721 | yes |  |
| 72 | `eor_imm` | 5877 | yes |  |
| 73 | `bx` | 5749 | yes |  |
| 74 | `ldrd_reg` | 4314 | yes |  |
| 75 | `ldrh_reg` | 3867 | yes |  |
| 76 | `mul` | 3501 | yes |  |
| 77 | `asr_reg` | 3262 | yes |  |
| 78 | `strd_reg` | 2997 | yes |  |
| 79 | `mrc_a1` | 2674 | no | MRC (coproc read) — no Op |
| 80 | `rev` | 2433 | yes |  |
| 81 | `tst_reg` | 1882 | yes |  |
| 82 | `clrex` | 1638 | no | CLREX — no Op |
| 83 | `stmib` | 1581 | yes |  |
| 84 | `adr_a1` | 1372 | yes |  |
| 85 | `cmn_reg` | 1242 | yes |  |
| 86 | `ldm_er` | 1175 | partial | LDM exception return — bank semantics missing |
| 87 | `rsc_imm` | 1144 | yes |  |
| 88 | `add_rsr` | 1019 | yes |  |
| 89 | `mls` | 899 | yes |  |
| 90 | `ldmdb` | 779 | yes |  |
| 91 | `strh_reg` | 650 | yes |  |
| 92 | `bic_rsr` | 549 | yes |  |
| 93 | `implicit_nop_mov_r0_r0` | 388 | yes |  |
| 94 | `ldm_ur` | 387 | partial | LDM user regs — bank semantics missing |
| 95 | `stm_ur` | 387 | partial | STM user regs — bank semantics missing |
| 96 | `ldmib` | 372 | yes |  |
| 97 | `uxtab` | 346 | no | UXTAB — no extend+add Op |
| 98 | `bfi` | 307 | yes |  |
| 99 | `bfc` | 158 | yes |  |
| 100 | `adr_a2` | 116 | yes |  |
| 101 | `svc` | 115 | yes |  |
| 102 | `mvn_rsr` | 102 | yes |  |
| 103 | `and_rsr` | 93 | yes |  |
| 104 | `ldrexd` | 91 | no | LDREXD — no Op |
| 105 | `umlal` | 66 | yes |  |
| 106 | `sub_rsr` | 55 | yes |  |
| 107 | `isb` | 50 | no | ISB barrier — cond=0xf |
| 108 | `ldrt_a1` | 42 | partial | LDRT — Rust decodes as LDR (user-bank wrong) |
| 109 | `strexd` | 31 | no | STREXD — no Op |
| 110 | `rrx` | 12 | yes |  |
| 111 | `uxtah` | 11 | no | UXTAH — no extend+add Op |
| 112 | `smlal` | 8 | yes |  |
| 113 | `cmp_rsr` | 7 | yes |  |
| 114 | `strbt_a1` | 6 | partial | STRBT — Rust decodes as STR (user-bank wrong) |
| 115 | `msr_imm_sys` | 4 | no | MSR imm — no Op |
| 116 | `dmb` | 3 | no | DMB barrier — cond=0xf |
| 117 | `rev16` | 3 | yes |  |
| 118 | `smull` | 2 | yes |  |
| 119 | `sbfx` | 1 | yes |  |

## What the Rust core is missing for this boot

> **Update (2026-12-08, post-B19):** This table is the **pre-implementation**
> gap analysis from the census. The critical-path classes it lists landed
> later in B17b–B19 — CP15 `MCR`/`MRC`, `MRS`/`MSR`, `CPS`, `PLD`, barriers,
> exclusives, user-bank/exception `LDRT`/`STRBT` and `LDM`/`STM`, and extend-
> and-add — and the Rust CPU now boots this image to `~ #`. See
> [`2026-12-08-rust-linux-boot.md`](2026-12-08-rust-linux-boot.md) for what
> was implemented and verified. WFI/WFE idle halt and `SWP`/saturating forms
> were not on this boot's critical path and remain open (WFI is P3). Keep the
> table as the historical record of what the JS boot executed before the port.

Grouped, with observed counts.  All of these are absent from `Op`/`decode`
unless marked partial.

| class | JS mnemonics | observed | Rust gap |
|---|---|---:|---|
| Coprocessor move | `mcr_a1`, `mrc_a1` | 228,965 + 2,674 | **no** — MCR/MRC not decoded |
| System register | `mrs`, `msr_reg_sys`, `msr_imm_sys` | 32,651 + 27,548 + 4 | **no** — MRS/MSR not decoded |
| Processor state | `cps` | 31,281 | **no** — CPS not decoded |
| Cache preload | `pld_imm` | 24,357 | **no** — cond=`0xf`, rejected by decode |
| Exclusives | `ldrex`, `strex`, `ldrexd`, `strexd`, `clrex` | 16,127 + 16,127 + 91 + 31 + 1,638 | **no** — no exclusive/monitor support |
| Barriers | `dsb`, `dmb`, `isb` | 8,599 + 3 + 50 | **no** — all cond=`0xf`, rejected by decode |
| Extend-and-add | `uxtab`, `uxtah` | 346 + 11 | **no** — only zero/sign-extend, no accumulate form |
| User-mode load/store | `ldrt_a1`, `strbt_a1` | 42 + 6 | **partial** — decoded as plain `Ldr`/`Str`, user-bank semantics wrong |
| User/exception LDM/STM | `ldm_ur`, `stm_ur`, `ldm_er` | 387 + 387 + 1,175 | **partial** — decoded as `Ldm`/`Stm`, bank/exception-return semantics missing |
| Wait-for-interrupt | `wfi` | 0 (16 in a non-deterministic run) | **no** — WFI not decoded |
| Swap | `swp` | 0 | **no** — SWP not decoded |
| Saturating | `qadd`, `qsub`, `ssat`, `usat`, … | 0 | **no** — not decoded |

Total instructions hitting a currently-unsupported decode class: **≈390,500**
(≈2.8% of the boot), dominated by `MCR` (228,965) and `MRS`+`MSR` (60,203).
The remainder of the boot is covered by existing `Op` variants, including
`LDM`/`STM` addressing modes DA/DB/IB (the Rust `exec_block` already handles
IA/IB/DA/DB from the instruction bits).

### Practical reading for the boot port

- These are **kernel-mode CP15/cache/TLB and barrier operations** for the most
  part.  A bare-metal UMPIRE-style payload does not need them; a Linux boot
  does, so `MCR`/`MRC`, `MRS`/`MSR`, `CPS`, `PLD`, the barriers, and the
  exclusives are on the critical path for B19, not optional extras.
- `MCR` is by far the largest single missing class in this boot.
- The 21 UND events are an intentional userspace VFP probe, not a signal that
  the Rust core needs VFP for this image.
- `LDRT`/`STRBT` and the user/exception block transfers decode but would need
  banked-register semantics before they can be called correct.
