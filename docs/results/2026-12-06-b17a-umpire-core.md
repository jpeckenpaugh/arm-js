# B17a — bare-metal UMPIRE on the Rust core (2026-12-06)

**Owner:** PM (agent)
**Executed by:** B17a subagent
**Base:** `main` after Sprint 4.5 (`arm-run --check`, 22-test-worthy core)
**Scope:** expand `rust/arm-core` to the freestanding UMPIRE instruction set,
add `arm-run --baremetal` (ELF32 + flat RAM + syscall shim), and prove the menu
client matches qemu-arm.

## Result

The real `share/umpire-play` binary runs to completion on the Rust core with no
Linux, MMU, or devices. Every acceptance gate below was run on this host.

### A. Core instruction expansion

`rust/arm-core/src/cpu.rs` now implements the A32 classes in the client's
objdump inventory: all 16 conditions, full data processing (immediate, register,
register-shifted-register, `MOVW`/`MOVT`), every shift form including
shift-by-register (`Rs[7:0]`) and RRX, `MUL`/`MLA`/`MLS`,
`UMULL`/`UMLAL`/`SMULL`/`SMLAL`, `SMUL<x><y>`, `CLZ`,
`UXTB`/`UXTH`/`SXTB`/`SXTH`, `BFI`/`BFC`/`UBFX`/`SBFX`, `PKHBT`/`PKHTB`,
`REV`/`REV16`/`REVSH`, `B`/`BL`/`BX`/`BLX`, word/byte/halfword/signed/double
loads and stores, literal-pool loads, `LDM`/`STM` IA/IB/DA/DB with writeback,
`PUSH`/`POP`, and `SVC`.

`SVC` returns `Trap::Syscall(imm)` from `step()` with the PC still on the SVC
word and no architectural state changed. `Cpu::pc()` and `Cpu::resume_at()` let
the host service the call and resume at `PC + 4`.

`make arm-core-test` (28 tests):

```text
running 28 tests
...
test result: ok. 28 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

### B. `arm-run --baremetal`

`rust/arm-run/src/main.rs` gained a dependency-free ELF32 `ET_EXEC`/`EM_ARM`
reader (program headers only), a 4 MiB flat RAM bus, `PC = e_entry`,
`SP = 0x0020_0000`, and the `read`/`write`/`exit_group` shim. `--input FILE`
feeds deterministic stdin; without it the real terminal is used. The loader and
`--check` paths are unchanged (`make arm-run-check` still prints the same
summary and exits 0).

### C. Transcript (Rust core, real binary)

`printf 'n\nr\np\ns\nq\n' | make umpire-core`:

```text
UMPIRE RPS-0
n new  q quit
> seed 42  round 1/5  score 0-0-0
r rock  p paper  s scissors  x reset  q quit
> R1 you R ai P -> LOSS  score 0-1-0
> R2 you P ai R -> WIN  score 1-1-0
> R3 you S ai S -> DRAW  score 1-1-1
> EXIT=0
```

Full five-round match (`n/r/p/s/r/p/q`), including the final hash:

```text
UMPIRE RPS-0
n new  q quit
> seed 42  round 1/5  score 0-0-0
r rock  p paper  s scissors  x reset  q quit
> R1 you R ai P -> LOSS  score 0-1-0
> R2 you P ai R -> WIN  score 1-1-0
> R3 you S ai S -> DRAW  score 1-1-1
> R4 you R ai P -> LOSS  score 1-2-1
> R5 you P ai P -> DRAW  score 1-2-2
FINAL score 1-2-2  hash 0x48f2082f6ae60e09
n new  q quit
>
```

Byte-identical to qemu-arm, including the `0x48f2082f6ae60e09` hash.

### D. Differential vs qemu-arm

`make umpire-core-check` (8/8):

```text
==> bare-metal UMPIRE differential: 8 scenarios (qemu-arm oracle)
SCENARIO         KEYS                   QEMU  CORE  STDOUT  EXIT  DET  RESULT
----------------------------------------------------------------------------------------------
full_game        n\nr\np\ns\nq\n        0     0     match   match ok   PASS
five_rounds      n\nr\np\ns\nr\np\nq\n  0     0     match   match ok   PASS
invalid_key      n\nz\nq\n              0     0     match   match ok   PASS
reset            n\nr\nx\nq\n           0     0     match   match ok   PASS
custom_seed      n 12345\nr\np\nq\n     0     0     match   match ok   PASS
immediate_quit   q\n                    0     0     match   match ok   PASS
no_new_game      r\nq\n                 0     0     match   match ok   PASS
empty_input      (empty)                0     0     match   match ok   PASS
----------------------------------------------------------------------------------------------
8/8 scenarios match (2.43 s)
report: eval/umpire_core_diff.json
```

Each scenario runs `qemu-arm ./share/umpire-play` in the pinned payload image
and `arm-run --baremetal share/umpire-play --input <tmp>` twice; stdout, exit
status, and the second Rust run all match. The report is written to
`eval/umpire_core_diff.json` (gitignored).

### E. Micro differential vs the JS oracle

`make arm-core-diff` (22/22; eight new programs):

```text
==> arm-core differential: 22 micro-programs
PROGRAM              STEPS  ORACLE RUST    RESULT
-------------------------------------------------------------------
movw_movt                4  ok     ok      PASS
add_sub_flags            5  ok     ok      PASS
add_carry_overflow       2  ok     ok      PASS
sub_borrow               2  ok     ok      PASS
bl_link                  5  ok     ok      PASS
b_cond_taken             4  ok     ok      PASS
b_cond_not_taken         4  ok     ok      PASS
cond_exec                3  ok     ok      PASS
ldr_str_imm              5  ok     ok      PASS
mul_flags                2  ok     ok      PASS
mul_zero_flags           1  ok     ok      PASS
mul_low_word_zero_flags     1  ok     ok      PASS
mla_zero_flags           1  ok     ok      PASS
shift_reg                2  ok     ok      PASS
mov_rotate               2  ok     ok      PASS
ldm_stm                  6  ok     ok      PASS
ldrb_strb                5  ok     ok      PASS
ldrh_strh                3  ok     ok      PASS
clz                      3  ok     ok      PASS
uxtb_bfi                 4  ok     ok      PASS
adc_sbc_rsb              3  ok     ok      PASS
ldrd_strd                2  ok     ok      PASS
-------------------------------------------------------------------
22/22 programs match (1.25 s)
comparator sensitivity: ok (mutated real trace rejected)
report: eval/armcore_diff.json
```

`svc` is intentionally **not** in this list: the JS oracle delivers SVC to its
vector (`PC = vector + 0x08`) and models SPSR/mode banking, while the Rust core
traps to the host. Comparing the two would compare different contracts. The
`svc` contract is covered by a unit test and by the real client, whose 18 SVC
sites drive `read`, `write`, and `exit_group` in the qemu differential.

## Instruction coverage vs the objdump inventory

| Class | Inventory examples | Rust status |
|---|---|---|
| Data processing | mov/add/sub/rsb/adc/sbc/and/orr/eor/cmp/cmn/tst/bic/mvn/rsc | implemented (all 16 opcodes, imm/reg/RSR) |
| Conditions | eq/ne/cs/cc/hi/ls/gt/le/mi/pl/… | implemented (all 16) |
| Shifts | lsr/lsl/rrx/… | implemented; imm and `Rs[7:0]` |
| Moves | movw/movt | implemented |
| Branch | b/bl/bx/blx | implemented |
| Word/byte | ldr/str/ldrb/strb | implemented, pre/post + writeback |
| Half/signed | ldrh/strh/ldrsb/ldrsh | implemented |
| Doubleword | ldrd/strd | implemented |
| Literal pools | ldr rX, [pc, #imm] | implemented (PC+8) |
| Block transfer | ldm/stm/ldmib/stmib/push/pop | implemented, IA/IB/DA/DB + W |
| Multiply | mul/mla/mls/umull/umlal/smull/smlal/smulbb | implemented |
| Bit ops | clz/uxtb/uxth/sxtb/sxth/bfi/bfc/ubfx/sbfx/pkhbt | implemented |
| System | svc | `Trap::Syscall` |
| `udf` | one word in the image | traps as `Undefined`; not on the tested paths |

The one inventory mnemonic not executed successfully by design is `udf`
(permanently undefined). Everything on the `n/r/p/s/q` path retires.

## Performance

`arm-run --baremetal share/umpire-play` on the five-round script: **~0.01 s**
(`/usr/bin/time -p`, warm debug build) for ~100 KB of output-free execution.
The binary is ~104 KB; no boot, MMU, or device setup is involved.

## Verified gates (measured on this host)

```text
make arm-core-test          exit 0   28/28 unit tests
make arm-core-diff          exit 0   22/22 micro-programs (~1.25 s)
make umpire-core-check      exit 0   8/8 scenarios vs qemu-arm (~2.43 s)
make umpire-core            exit 0   same transcript as qemu-arm
make arm-run-check          exit 0   loader summary + DTB magic
make ci-local               exit 0   fork-delta + 28 tests + fast eval
cargo build rust/arm-run    exit 0
two identical scripted runs byte-identical (cmp)
```

## Deviations / open items

- **`svc` is not in the JS micro-differential.** The JS oracle models SVC as an
  exception (vector + SPSR), while the Rust contract is a host trap. This is
  stated above rather than papered over; the real binary supplies the
  end-to-end evidence.
- **The syscall shim is intentionally narrow.** Only `read(0)`, `write(1/2)`,
  and `exit_group` are implemented. Other numbers return `-ENOSYS`; invalid
  fds return `-EBADF`. That is enough for the freestanding clients and keeps the
  seam explicit.
- **Flat RAM is fixed at 4 MiB with `SP = 0x0020_0000`.** This fits
  `share/umpire-play` (RX `0x10000`–`0x14248`, RW/BSS to `0x32440`). A future
  larger payload needs a larger map or a linker-provided stack.
- **Thumb is not modeled.** `BX`/`BLX` clear bit 0; the corpus is ARM state.
- **`SMLAx`/`SMULWx`/`UXTAB`/`SXTAB` are not decoded** (the binary does not use
  them); they trap as `Undefined` rather than executing wrongly.
- No changes were made to `js/**`, `share/**`, `vendor/**`, `docs/status.md`,
  `docs/backlog.md`, `docs/sprints/**`, `docs/reviews/**`, or `rust/arm-cli/**`.
