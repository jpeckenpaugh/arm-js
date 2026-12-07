#!/usr/bin/env python3
"""Differential micro-program traces: rust/arm-core vs the arm-js JS CPU.

Each program is a handful of A32 words loaded at a fixed entry address.  The
same JSON is executed by:

  - ``rust/arm-cli`` (the Rust core under test), and
  - ``scripts/armcore_oracle.js`` (the unmodified JS core, the oracle).

Registers, CPSR flags, PC, fetched instruction, and every byte written by a
guest store are compared step by step.  The JS decoder's instruction name is
also checked against the program's expected class so a mistyped hex word is
caught even if both cores agree on what it does.

    python3 scripts/armcore_diff.py [--skip-build]

Writes ``eval/armcore_diff.json`` and exits nonzero on any diff.
"""

import argparse
import copy
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPORT = ROOT / "eval" / "armcore_diff.json"


def word(value):
    return "0x%08x" % (value & 0xFFFFFFFF)


# Each program: entry, regs, cpsr, words, steps, optional initial mem, and the
# JS op sequence we expect (guards against a mistyped encoding).  All word
# values are the actual A32 encodings; comments name the intended instruction.
PROGRAMS = [
    {
        "name": "movw_movt",
        "note": "MOVW + MOVT build 0x56781234, MOV immediate, STR word",
        "regs": {"2": 0x200},
        "cpsr": 0x13,
        "mem": {0x200: 0},
        "words": [
            0xE3010234,  # MOVW r0, #0x1234
            0xE3450678,  # MOVT r0, #0x5678
            0xE3A010FF,  # MOV  r1, #0xff
            0xE5820000,  # STR  r0, [r2]
        ],
        "expect_ops": ["mov_imm_a2", "movt", "mov_imm_a1", "str_imm"],
    },
    {
        "name": "add_sub_flags",
        "note": "ADD register, SUB immediate, CMP register; N/Z/C/V",
        "regs": {},
        "cpsr": 0x13,
        "words": [
            0xE3A01005,  # MOV  r1, #5
            0xE3A02007,  # MOV  r2, #7
            0xE0910002,  # ADDS r0, r1, r2
            0xE2503004,  # SUBS r3, r0, #4
            0xE1530001,  # CMP  r3, r1
        ],
        "expect_ops": ["mov_imm_a1", "mov_imm_a1", "add_reg", "sub_imm", "cmp_reg"],
    },
    {
        "name": "add_carry_overflow",
        "note": "wrapper carry (0xffffffff+1) and signed overflow (0x7fffffff+1)",
        "regs": {"0": 0xFFFFFFFF, "1": 1, "3": 0x7FFFFFFF, "4": 1},
        "cpsr": 0x13,
        "words": [
            0xE0902001,  # ADDS r2, r0, r1
            0xE0935004,  # ADDS r5, r3, r4
        ],
        "expect_ops": ["add_reg", "add_reg"],
    },
    {
        "name": "sub_borrow",
        "note": "SUBS 0-1 borrows; CMP preserves the same flags",
        "regs": {"0": 0, "1": 1},
        "cpsr": 0x13,
        "words": [
            0xE0502001,  # SUBS r2, r0, r1
            0xE1500001,  # CMP  r0, r1
        ],
        "expect_ops": ["sub_reg", "cmp_reg"],
    },
    {
        "name": "bl_link",
        "note": "BL sets LR and branches; B returns to the fall-through word",
        "regs": {},
        "cpsr": 0x13,
        "words": [
            0xEB000000,  # BL   +0   -> 0x108, LR=0x104
            0xE3A02003,  # MOV  r2, #3  (return address)
            0xE3A00001,  # MOV  r0, #1
            0xE3A01002,  # MOV  r1, #2
            0xEAFFFFFB,  # B    -5   -> 0x104
        ],
        "expect_ops": ["bl_imm", "mov_imm_a1", "mov_imm_a1", "b", "mov_imm_a1"],
    },
    {
        "name": "b_cond_taken",
        "note": "BEQ taken (Z=1) skips the next word",
        "regs": {},
        "cpsr": 0x13,
        "words": [
            0xE3A00000,  # MOV r0, #0
            0xE3500000,  # CMP r0, #0   -> Z=1
            0x0A000000,  # BEQ +0  -> PC+8, skips 0x10c
            0xE3A01001,  # MOV r1, #1  (skipped)
            0xE3A02002,  # MOV r2, #2  (target)
        ],
        "steps": 4,
        "expect_ops": ["mov_imm_a1", "cmp_imm", "b", "mov_imm_a1"],
    },
    {
        "name": "b_cond_not_taken",
        "note": "BEQ not taken (Z=0) falls through",
        "regs": {},
        "cpsr": 0x13,
        "words": [
            0xE3A00001,  # MOV r0, #1
            0xE3500000,  # CMP r0, #0   -> Z=0
            0x0A000000,  # BEQ +0  (not taken)
            0xE3A01004,  # MOV r1, #4
        ],
        "expect_ops": ["mov_imm_a1", "cmp_imm", "b", "mov_imm_a1"],
    },
    {
        "name": "cond_exec",
        "note": "MOVS sets Z; MOVEQ executes, MOVNE does not",
        "regs": {},
        "cpsr": 0x13,
        "words": [
            0xE3B00000,  # MOVS r0, #0  -> Z=1
            0x03A01002,  # MOVEQ r1, #2
            0x13A02003,  # MOVNE r2, #3
        ],
        "expect_ops": ["mov_imm_a1", "mov_imm_a1", "mov_imm_a1"],
    },
    {
        "name": "ldr_str_imm",
        "note": "STR/LDR pre-index, LDR post-index writeback, STR negative pre-index",
        "regs": {"1": 0x200},
        "cpsr": 0x13,
        "mem": {0x200: 0, 0x204: 0},
        "words": [
            0xE3A000AA,  # MOV  r0, #0xaa
            0xE5810004,  # STR  r0, [r1, #4]
            0xE5912004,  # LDR  r2, [r1, #4]
            0xE4913004,  # LDR  r3, [r1], #4
            0xE5212004,  # STR  r2, [r1, #-4]!
        ],
        "expect_ops": ["mov_imm_a1", "str_imm", "ldr_imm", "ldr_imm", "str_imm"],
    },
    {
        "name": "mul_flags",
        "note": "MULS sets N/Z; non-S MUL leaves flags; C/V preserved",
        "regs": {"1": 2, "2": 3, "4": 3, "5": 4},
        "cpsr": 0x13,
        "words": [
            0xE0100291,  # MULS r0, r1, r2 -> 6
            0xE0030594,  # MUL  r3, r4, r5 -> 12
        ],
        "expect_ops": ["mul", "mul"],
    },
    {
        "name": "mul_zero_flags",
        "note": "MULS with a zero operand sets Z=1 and N=0 (KI-12)",
        "regs": {"1": 0, "2": 5},
        "cpsr": 0x13,
        "words": [
            0xE0100291,  # MULS r0, r1, r2 -> 0
        ],
        "expect_ops": ["mul"],
    },
    {
        "name": "mul_low_word_zero_flags",
        "note": "MULS 0x10000*0x10000 -> low word 0, high non-zero; ARM Z uses low 32 bits -> Z=1",
        "regs": {"1": 0x10000, "2": 0x10000},
        "cpsr": 0x13,
        "words": [
            0xE0100291,  # MULS r0, r1, r2 -> 0x100000000, low word 0
        ],
        "expect_ops": ["mul"],
    },
    {
        "name": "mla_zero_flags",
        "note": "MLAS product+addend is zero: 0*5 + 0 = 0 -> Z=1 (KI-12)",
        "regs": {"1": 0, "2": 5, "3": 0},
        "cpsr": 0x13,
        "words": [
            0xE0303192,  # MLAS r0, r2, r1, r3 -> 0*5 + 0 = 0
        ],
        "expect_ops": ["mla"],
    },
    {
        "name": "shift_reg",
        "note": "ADD with LSL #3 and SUB with LSR #2 register operands",
        "regs": {"1": 3, "2": 5, "4": 0x10, "5": 0x20},
        "cpsr": 0x13,
        "words": [
            0xE0810182,  # ADD r0, r1, r2, LSL #3
            0xE0443125,  # SUB r3, r4, r5, LSR #2
        ],
        "expect_ops": ["add_reg", "sub_reg"],
    },
    {
        "name": "mov_rotate",
        "note": "MOVS immediate rotation carry; V is preserved",
        "regs": {},
        "cpsr": 0x30000013,  # C=1, V=1
        "words": [
            0xE3B004FF,  # MOVS r0, #0xff ror 8  -> 0xff000000
            0xE3B01C01,  # MOVS r1, #1 ror 24   -> 0x00000100
        ],
        "expect_ops": ["mov_imm_a1", "mov_imm_a1"],
    },
    {
        "name": "ldm_stm",
        "note": "STMIA/LDMIA and STMIB/LDMIB block transfers",
        "regs": {"0": 0x200},
        "cpsr": 0x13,
        "mem": {0x200: 0, 0x204: 0, 0x208: 0, 0x20C: 0},
        "words": [
            0xE3A01011,  # MOV  r1, #0x11
            0xE3A02022,  # MOV  r2, #0x22
            0xE8800006,  # STMIA r0, {r1, r2}
            0xE8900018,  # LDMIA r0, {r3, r4}
            0xE9800006,  # STMIB r0, {r1, r2}
            0xE9900060,  # LDMIB r0, {r5, r6}
        ],
        "expect_ops": ["mov_imm_a1", "mov_imm_a1", "stm", "ldm", "stmib", "ldmib"],
    },
    {
        "name": "ldrb_strb",
        "note": "STRB/LDRB immediate; LDRSB sign-extends a byte",
        "regs": {"0": 0x200},
        "cpsr": 0x13,
        "mem": {0x200: 0, 0x200 + 1: 0},
        "words": [
            0xE3A00C02,  # MOV   r0, #0x200
            0xE3A010AB,  # MOV   r1, #0xab
            0xE5C01001,  # STRB  r1, [r0, #1]
            0xE5D02001,  # LDRB  r2, [r0, #1]
            0xE1D030D1,  # LDRSB r3, [r0, #1]
        ],
        "expect_ops": ["mov_imm_a1", "mov_imm_a1", "strb_imm", "ldrb_imm", "ldrsb_imm"],
    },
    {
        "name": "ldrh_strh",
        "note": "STRH/LDRH immediate; LDRSH sign-extends a halfword",
        "regs": {"0": 0x200, "1": 0x8001},
        "cpsr": 0x13,
        "mem": {0x200: 0, 0x202: 0, 0x204: 0},
        "words": [
            0xE1C010B2,  # STRH  r1, [r0, #2]
            0xE1D040B2,  # LDRH  r4, [r0, #2]
            0xE1D050F2,  # LDRSH r5, [r0, #2]
        ],
        "expect_ops": ["strh_imm", "ldrh_imm", "ldrsh_imm"],
    },
    {
        "name": "clz",
        "note": "CLZ of 1 is 31; CLZ of the previous result is 27",
        "regs": {},
        "cpsr": 0x13,
        "words": [
            0xE3A01001,  # MOV r1, #1
            0xE16F0F11,  # CLZ r0, r1
            0xE16F2F10,  # CLZ r2, r0
        ],
        "expect_ops": ["mov_imm_a1", "clz", "clz"],
    },
    {
        "name": "uxtb_bfi",
        "note": "UXTB, BFI #8,#8, and UBFX #4,#4",
        "regs": {},
        "cpsr": 0x13,
        "words": [
            0xE3A010AB,  # MOV  r1, #0xab
            0xE6EF0071,  # UXTB r0, r1
            0xE7CF2411,  # BFI  r2, r1, #8, #8
            0xE7E33251,  # UBFX r3, r1, #4, #4
        ],
        "expect_ops": ["mov_imm_a1", "uxtb", "bfi", "ubfx"],
    },
    {
        "name": "adc_sbc_rsb",
        "note": "ADCS/SBCS consume C; RSBS reverses the operands",
        "regs": {"0": 10, "1": 3},
        "cpsr": 0x13,
        "words": [
            0xE0B02001,  # ADCS r2, r0, r1 -> 13, C=0
            0xE0D03001,  # SBCS r3, r0, r1 -> 6 (borrow)
            0xE0714000,  # RSBS r4, r1, r0 -> 7, C=1
        ],
        "expect_ops": ["adc_reg", "sbc_reg", "rsb_reg"],
    },
    {
        "name": "ldrd_strd",
        "note": "STRD/LDRD doubleword transfer at [r0, #8]",
        "regs": {"0": 0x200, "1": 0x11223344, "2": 0x55667788},
        "cpsr": 0x13,
        "mem": {0x208: 0, 0x20C: 0},
        "words": [
            0xE1C010F8,  # STRD r1, [r0, #8]
            0xE1C040D8,  # LDRD r4, [r0, #8]
        ],
        "expect_ops": ["strd_imm", "ldrd_imm"],
    },
]


def build_cli():
    manifest = ROOT / "rust" / "arm-cli" / "Cargo.toml"
    proc = subprocess.run(
        ["cargo", "build", "--quiet", "--manifest-path", str(manifest)],
        cwd=str(ROOT),
        text=True,
        capture_output=True,
    )
    if proc.returncode != 0:
        sys.stderr.write(proc.stdout)
        sys.stderr.write(proc.stderr)
        raise SystemExit("arm-core-diff: cargo build failed")
    target = os.environ.get("CARGO_TARGET_DIR")
    if target:
        return Path(target) / "debug" / "arm-cli"
    return ROOT / "rust" / "arm-cli" / "target" / "debug" / "arm-cli"


def payload(program):
    return {
        "entry": 0x100,
        "regs": program["regs"],
        "cpsr": program["cpsr"],
        "words": [word(w) for w in program["words"]],
        "steps": program.get("steps", len(program["words"])),
        "mem": {str(addr): value for addr, value in program.get("mem", {}).items()},
    }


def run_json(cmd, body):
    proc = subprocess.run(
        cmd,
        cwd=str(ROOT),
        input=json.dumps(body),
        text=True,
        capture_output=True,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            "%s exited %d\n%s%s"
            % (" ".join(map(str, cmd)), proc.returncode, proc.stdout, proc.stderr)
        )
    return json.loads(proc.stdout)


def compare(oracle, rust):
    """Return (step, field, oracle_value, rust_value) for the first diff."""
    oracle_steps = oracle.get("steps", [])
    rust_steps = rust.get("steps", [])
    for index, (left, right) in enumerate(zip(oracle_steps, rust_steps), start=1):
        for field in ("inst", "regs", "cpsr", "pc", "mem"):
            if left.get(field) != right.get(field):
                return index, field, left.get(field), right.get(field)
    if len(oracle_steps) != len(rust_steps):
        return min(len(oracle_steps), len(rust_steps)) + 1, "step_count", \
            len(oracle_steps), len(rust_steps)
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--skip-build", action="store_true",
                        help="reuse rust/arm-cli/target/debug/arm-cli")
    args = parser.parse_args()

    if not args.skip_build:
        cli = build_cli()
    else:
        cli = ROOT / "rust" / "arm-cli" / "target" / "debug" / "arm-cli"
    if not cli.exists():
        raise SystemExit("arm-core-diff: %s missing; build it first" % cli)

    node = shutil.which("node")
    if not node:
        raise SystemExit("arm-core-diff: node not found")
    oracle_cmd = [node, str(ROOT / "scripts" / "armcore_oracle.js")]
    rust_cmd = [str(cli)]

    started = time.monotonic()
    results = []
    failures = 0
    first_pair = None

    print("==> arm-core differential: %d micro-programs" % len(PROGRAMS))
    print("%-20s %5s  %-6s %-6s  %s" % ("PROGRAM", "STEPS", "ORACLE", "RUST", "RESULT"))
    print("-" * 67)

    for program in PROGRAMS:
        body = payload(program)
        result = {
            "name": program["name"],
            "note": program["note"],
            "steps": program.get("steps", len(program["words"])),
            "status": "PASS",
            "oracle_ops": [],
            "diff": None,
        }
        try:
            oracle = run_json(oracle_cmd, body)
            rust = run_json(rust_cmd, body)
        except Exception as exc:  # noqa: BLE001 - report, do not traceback
            result["status"] = "ERROR"
            result["diff"] = str(exc)
            failures += 1
            results.append(result)
            print("%-20s %5d  %-6s %-6s  %s"
                  % (program["name"],
                     program.get("steps", len(program["words"])), "?", "?", "ERROR"))
            print("    " + str(exc).replace("\n", "\n    "))
            continue

        oracle_ops = [step.get("op") for step in oracle.get("steps", [])]
        result["oracle_ops"] = oracle_ops
        diff = compare(oracle, rust)
        if oracle_ops != program["expect_ops"]:
            result["status"] = "FAIL"
            result["diff"] = {
                "step": 0,
                "field": "oracle_op_sequence",
                "oracle": oracle_ops,
                "rust": program["expect_ops"],
            }
            failures += 1
        elif diff is not None:
            result["status"] = "FAIL"
            result["diff"] = {
                "step": diff[0],
                "field": diff[1],
                "oracle": diff[2],
                "rust": diff[3],
            }
            failures += 1

        results.append(result)
        if result["status"] == "PASS" and first_pair is None:
            first_pair = (oracle, rust)
        print("%-20s %5d  %-6s %-6s  %s"
              % (program["name"],
                 program.get("steps", len(program["words"])), "ok", "ok",
                 result["status"]))
        if result["status"] != "PASS":
            detail = result["diff"]
            print("    step %s field %s" % (detail["step"], detail["field"]))
            print("      oracle: %s" % json.dumps(detail["oracle"], sort_keys=True))
            print("      rust  : %s" % json.dumps(detail["rust"], sort_keys=True))

    elapsed = time.monotonic() - started
    passed = len(PROGRAMS) - failures

    # Comparator negative control: take a real passing trace, flip one bit in
    # the oracle's first register, and require the comparator to notice.
    sensitivity = "not_run"
    if first_pair is not None:
        oracle, rust = first_pair
        mutated = copy.deepcopy(oracle)
        first = mutated["steps"][0]
        value = int(first["regs"][0], 16) ^ 0x0000_0001
        first["regs"][0] = "%08x" % value
        sensitivity = "ok" if compare(mutated, rust) is not None else "MISSED"
        if sensitivity != "ok":
            failures += 1
            passed -= 1
            print("comparator sensitivity: FAILED (a mutated trace was accepted)")

    print("-" * 67)
    print("%d/%d programs match (%.2f s)" % (passed, len(PROGRAMS), elapsed))
    if sensitivity == "ok":
        print("comparator sensitivity: ok (mutated real trace rejected)")

    report = {
        "generated": time.strftime("%Y-%m-%dT%H:%M:%S"),
        "runtime_s": round(elapsed, 3),
        "passed": passed,
        "failed": failures,
        "comparator_sensitivity": sensitivity,
        "programs": results,
    }
    REPORT.parent.mkdir(parents=True, exist_ok=True)
    REPORT.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print("report: %s" % REPORT.relative_to(ROOT))

    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
