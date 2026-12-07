#!/usr/bin/env python3
"""B22: mutation negative control for the CPU/JS core.

The default gate proves that the current tree passes a small payload subset.
This harness proves the *trace* is sensitive to real breakage: it seeds
semantic mutations into the JS core, runs the same deterministic early-boot
trace as the unmutated tree, and counts how many mutations are detected
("killed").

Method
------
1. Copy every regular ``js/*.js`` file into a temp dir and run the headless
   harness with ``ARMJS_JS_DIR=<temp>``, ``HEADLESS_DETERMINISTIC_TIME=1`` and
   ``HEADLESS_STOP_COUNTER=<stop>``. Run it twice and require byte-identical
   output before mutating anything; a nondeterministic baseline is a hard
   error, not a skip.
2. For each curated mutation (exact substring ``old`` -> ``new`` in one file),
   copy the baseline tree to a fresh temp dir, apply the replacement, run the
   same bounded trace, and compare stdout+stderr against the baseline.
3. A mutation is **killed** if the normalized trace differs or the process
   exits nonzero; it **survives** otherwise. Surviving mutants are findings:
   the traced window does not cover that semantics (or the mutation is
   equivalent).

Usage:
    python3 scripts/mutation_test.py                 # run, exit 0 at >=18/20
    python3 scripts/mutation_test.py --list          # show the 20 mutations
    python3 scripts/mutation_test.py --threshold 1.0 # demand 20/20
    python3 scripts/mutation_test.py --keep          # keep temp dirs
    python3 scripts/mutation_test.py --stop 500000   # wider trace window
    python3 scripts/mutation_test.py --max-seconds 5

Exit codes: 0 = kill rate >= threshold, 1 = below threshold or baseline
nondeterministic, 2 = setup/validation error (e.g. a mutation no longer
matches exactly once).
"""

import argparse
import math
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
JS_SRC = ROOT / "js"
HEADLESS = ROOT / "misc" / "headless.js"

DEFAULT_STOP = 300000
DEFAULT_MAX_SECONDS = 5
DEFAULT_THRESHOLD = 0.9  # 18/20

# Curated semantic mutations in the instruction/bitops paths exercised by the
# early-boot window. Every `old` must occur exactly once in its file; a moved
# parser/decoder block fails validation loudly instead of silently mutating
# nothing.
MUTATIONS = [
    {
        "id": "bit-get-mask",
        "file": "js/bitops.js",
        "desc": "get_bits field mask (start-end+1) -> (start-end)",
        "old": "var ret = (uint >>> end) & ((1 << (start - end + 1)) - 1);",
        "new": "var ret = (uint >>> end) & ((1 << (start - end)) - 1);",
    },
    {
        "id": "bit-get-bit",
        "file": "js/bitops.js",
        "desc": "get_bit shifts by pos+1 instead of pos",
        "old": "return (uint & (1 << pos)) >>> pos;",
        "new": "return (uint & (1 << pos)) >>> ((pos + 1) & 31);",
    },
    {
        "id": "cpu-shift-lsl",
        "file": "js/armv7-cpu.js",
        "desc": "LSL shift_c uses logical right shift",
        "old": "                    return (value << amount) >>> 0;",
        "new": "                    return (value >>> amount) >>> 0;",
    },
    {
        "id": "cpu-asr",
        "file": "js/armv7-cpu.js",
        "desc": "ASR uses logical instead of arithmetic shift",
        "old": "                result = bitops.asr(value, amount);",
        "new": "                result = bitops.lsr(value, amount);",
    },
    {
        "id": "cpu-ror",
        "file": "js/armv7-cpu.js",
        "desc": "ROR rotates by amount+1",
        "old": "                return this.ror_c(value, amount, true);",
        "new": "                return this.ror_c(value, amount + 1, true);",
    },
    {
        "id": "n64-mul32-cross",
        "file": "js/number64.js",
        "desc": "mul32 cross term shifted by 12 not 16 bits",
        "old": "    ret += bitops.get_bits(tmp_hi, 15, 0) * 0x10000;",
        "new": "    ret += bitops.get_bits(tmp_hi, 15, 0) * 0x1000;",
    },
    {
        "id": "cpu-pop-load",
        "file": "js/armv7-cpu.js",
        "desc": "LDR POP A2 reads SP+4 instead of SP",
        "old": "            this.regs[t] = this.ld_word(this.regs[13]);",
        "new": "            this.regs[t] = this.ld_word(this.regs[13] + 4);",
    },
    {
        "id": "cpu-set-apsr-c",
        "file": "js/armv7-cpu.js",
        "desc": "set_apsr stores inverted carry",
        "old": "    this.cpsr.c = this.carry_out;",
        "new": "    this.cpsr.c = this.carry_out ^ 1;",
    },
    {
        "id": "cpu-sub-carry",
        "file": "js/armv7-cpu.js",
        "desc": "SUB immediate drops carry-in",
        "old": "    var ret = this.add_with_carry(this.reg(n), bitops.not(imm32), 1);",
        "new": "    var ret = this.add_with_carry(this.reg(n), bitops.not(imm32), 0);",
    },
    {
        "id": "bit-or",
        "file": "js/bitops.js",
        "desc": "bitops.or computes AND",
        "old": "var ret = x | y;",
        "new": "var ret = x & y;",
    },
    {
        "id": "bit-lsr-arith",
        "file": "js/bitops.js",
        "desc": "lsr uses arithmetic right shift for n<32",
        "old": "return (n >= 32) ? 0 : x >>> n;",
        "new": "return (n >= 32) ? 0 : x >> n;",
    },
    {
        "id": "cpu-carry",
        "file": "js/armv7-cpu.js",
        "desc": "add_with_carry never sets C",
        "old": "this.carry_out = (result == unsigned_sum) ? 0 : 1;",
        "new": "this.carry_out = 0;",
    },
    {
        "id": "cpu-apsr-n",
        "file": "js/armv7-cpu.js",
        "desc": "set_apsr never sets N",
        "old": "this.cpsr.n = val >>> 31;",
        "new": "this.cpsr.n = 0;",
    },
    {
        "id": "cpu-apsr-z",
        "file": "js/armv7-cpu.js",
        "desc": "set_apsr always sets Z",
        "old": "this.cpsr.z = (val === 0) ? 1 : 0;",
        "new": "this.cpsr.z = 1;",
    },
    {
        "id": "cpu-cond-eq",
        "file": "js/armv7-cpu.js",
        "desc": "EQ condition tests Z==0",
        "old": "ret = this.cpsr.z == 1; // EQ or NE",
        "new": "ret = this.cpsr.z == 0; // EQ or NE",
    },
    {
        "id": "cpu-cmp-carry",
        "file": "js/armv7-cpu.js",
        "desc": "CMP immediate drops carry-in",
        "old": "var ret = this.add_with_carry(valn, bitops.not(imm32), 1);",
        "new": "var ret = this.add_with_carry(valn, bitops.not(imm32), 0);",
    },
    {
        "id": "cpu-push-amount",
        "file": "js/armv7-cpu.js",
        "desc": "PUSH A2 decrements SP by 8 instead of 4",
        "old": "        this.regs[13] = sp - 4;",
        "new": "        this.regs[13] = sp - 8;",
    },
    {
        "id": "cpu-branch-offset",
        "file": "js/armv7-cpu.js",
        "desc": "B immediate offset is imm24<<1 not <<2",
        "old": (
            "    var imm26 = imm24 << 2;\n"
            "    var imm32 = imm26;\n"
            "    if (imm26 & 0x02000000)\n"
            "        imm32 = imm26 | 0xfc000000;\n"
            "    this.branch_to = this.get_pc() + imm32;"
        ),
        "new": (
            "    var imm26 = imm24 << 1;\n"
            "    var imm32 = imm26;\n"
            "    if (imm26 & 0x02000000)\n"
            "        imm32 = imm26 | 0xfc000000;\n"
            "    this.branch_to = this.get_pc() + imm32;"
        ),
    },
    {
        "id": "cpu-mul-high",
        "file": "js/armv7-cpu.js",
        "desc": "MUL writes the high word instead of the low word",
        "old": (
            "    var ret = n64_ope1.mul(n64_ope2);\n"
            "    this.regs[d] = ret.low;"
        ),
        "new": (
            "    var ret = n64_ope1.mul(n64_ope2);\n"
            "    this.regs[d] = ret.high;"
        ),
    },
    {
        "id": "cpu-expand-imm",
        "file": "js/armv7-cpu.js",
        "desc": "immediate rotate uses 1x not 2x the rotate field",
        "old": "var amount = 2*(imm12 >>> 8);",
        "new": "var amount = (imm12 >>> 8);",
    },
]

# Environment that would change the trace shape. The harness owns the trace
# window; inherited debug/coverage switches are cleared.
SCRUB_ENV = (
    "HEADLESS_COUNT",
    "HEADLESS_COVERAGE_OUT",
    "HEADLESS_PC_TRACE",
    "HEADLESS_9P",
    "HEADLESS_DEBUG",
    "HEADLESS_PROBE",
    "HEADLESS_NO_AUTOEXIT",
)


class SetupError(RuntimeError):
    pass


def js_files():
    files = sorted(p for p in JS_SRC.glob("*.js") if p.is_file())
    if not files:
        raise SetupError("no js/*.js files found in %s" % JS_SRC)
    return files


def copy_js(dest):
    dest.mkdir(parents=True, exist_ok=True)
    for src in js_files():
        shutil.copy2(str(src), str(dest / src.name))


def normalize(data, workdir):
    """Make an output blob comparable across temp dirs."""
    blob = data.replace(str(workdir).encode(), b"<JS_DIR>")
    # macOS temp dirs are /private/var/... while argv may say /var/...
    try:
        real = os.path.realpath(str(workdir))
    except OSError:
        real = str(workdir)
    if real != str(workdir):
        blob = blob.replace(real.encode(), b"<JS_DIR>")
    return blob


def run_trace(workdir, stop, max_seconds, timeout):
    env = dict(os.environ)
    for key in SCRUB_ENV:
        env.pop(key, None)
    env.update({
        "ARMJS_JS_DIR": str(workdir),
        "HEADLESS_DETERMINISTIC_TIME": "1",
        "HEADLESS_STOP_COUNTER": str(stop),
        "HEADLESS_MAX_SECONDS": str(max_seconds),
    })
    try:
        proc = subprocess.run(
            ["node", str(HEADLESS)],
            cwd=str(ROOT),
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=timeout,
        )
    except FileNotFoundError:
        raise SetupError("node not found on PATH")
    except subprocess.TimeoutExpired as exc:
        return 124, normalize(
            (exc.stdout or b"") + b"\n--stderr--\n" + (exc.stderr or b""),
            workdir)
    blob = proc.stdout + b"\n--stderr--\n" + proc.stderr
    return proc.returncode, normalize(blob, workdir)


def first_diff(baseline, mutant):
    """Return a one-line human-readable first difference, or '(none)'."""
    base_lines = baseline.decode("utf-8", "replace").splitlines()
    mut_lines = mutant.decode("utf-8", "replace").splitlines()
    for i in range(max(len(base_lines), len(mut_lines))):
        b = base_lines[i] if i < len(base_lines) else "<missing>"
        m = mut_lines[i] if i < len(mut_lines) else "<missing>"
        if b != m:
            def clip(s):
                s = s.strip()
                if not s:
                    return "<empty>"
                return s if len(s) <= 46 else s[:43] + "..."
            return "line %d: %s | %s" % (i + 1, clip(b), clip(m))
    return "(none)"


def validate():
    by_file = {}
    for mut in MUTATIONS:
        path = ROOT / mut["file"]
        if not path.is_file():
            raise SetupError("%s: missing file %s" % (mut["id"], mut["file"]))
        text = by_file.setdefault(mut["file"], path.read_text())
        count = text.count(mut["old"])
        if count != 1:
            raise SetupError(
                "%s: expected exactly one occurrence of old string in %s, "
                "found %d" % (mut["id"], mut["file"], count))
        if mut["old"] == mut["new"]:
            raise SetupError("%s: old == new" % mut["id"])
    ids = [m["id"] for m in MUTATIONS]
    if len(ids) != len(set(ids)):
        raise SetupError("duplicate mutation id")


def parse_threshold(value):
    if "/" in value:
        num, den = value.split("/", 1)
        try:
            ratio = float(num) / float(den)
        except (ValueError, ZeroDivisionError):
            raise SetupError("bad --threshold %r" % value)
        return ratio, "%s/%s" % (num, den)
    try:
        ratio = float(value)
    except ValueError:
        raise SetupError("bad --threshold %r" % value)
    if ratio > 1.0:
        ratio /= 100.0
    return ratio, "%.0f%%" % (ratio * 100)


def main(argv=None):
    ap = argparse.ArgumentParser(
        description=__doc__,
        formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--threshold", default=str(DEFAULT_THRESHOLD),
                    help="minimum kill ratio (0.9 = 18/20; also accepts 18/20)")
    ap.add_argument("--stop", type=int, default=DEFAULT_STOP,
                    help="instructions before the trace stops (default %d)"
                         % DEFAULT_STOP)
    ap.add_argument("--max-seconds", type=float, default=DEFAULT_MAX_SECONDS,
                    help="HEADLESS_MAX_SECONDS bound for a run (default %d)"
                         % DEFAULT_MAX_SECONDS)
    ap.add_argument("--list", action="store_true",
                    help="list the curated mutations and exit")
    ap.add_argument("--keep", action="store_true",
                    help="keep temp dirs for inspection")
    args = ap.parse_args(argv)

    try:
        validate()
    except SetupError as exc:
        print("mutation: validation error: %s" % exc, file=sys.stderr)
        return 2

    if args.list:
        print("%-22s %-20s %s" % ("ID", "FILE", "MUTATION"))
        print("-" * 96)
        for mut in MUTATIONS:
            print("%-22s %-20s %s" % (mut["id"], mut["file"], mut["desc"]))
        print("\n%d curated semantic mutations" % len(MUTATIONS))
        return 0

    try:
        ratio, threshold_text = parse_threshold(args.threshold)
    except SetupError as exc:
        print("mutation: %s" % exc, file=sys.stderr)
        return 2
    total = len(MUTATIONS)
    required = int(math.ceil(ratio * total - 1e-9))

    started = time.time()
    timeout = max(30.0, args.max_seconds + 20.0)
    dirs = []
    try:
        base_dir = Path(tempfile.mkdtemp(prefix="armjs-mut-base-"))
        dirs.append(base_dir)
        copy_js(base_dir)
        print("==> baseline: stop=%d instructions (deterministic time), js=%s"
              % (args.stop, base_dir))

        code1, base1 = run_trace(base_dir, args.stop, args.max_seconds, timeout)
        code2, base2 = run_trace(base_dir, args.stop, args.max_seconds, timeout)
        if code1 != code2 or base1 != base2 or code1 != 0:
            print("mutation: BASELINE IS NOT DETERMINISTIC (exit %d/%d, "
                  "%d/%d bytes)" % (code1, code2, len(base1), len(base2)),
                  file=sys.stderr)
            print("mutation: first diff: %s" % first_diff(base1, base2),
                  file=sys.stderr)
            return 1
        print("    baseline stable: %d bytes, exit 0" % len(base1))

        results = []
        for mut in MUTATIONS:
            workdir = Path(tempfile.mkdtemp(prefix="armjs-mut-"))
            dirs.append(workdir)
            copy_js(workdir)
            path = workdir / Path(mut["file"]).name
            text = path.read_text()
            if text.count(mut["old"]) != 1:
                raise SetupError("%s: old string vanished after copy" % mut["id"])
            path.write_text(text.replace(mut["old"], mut["new"], 1))

            code, blob = run_trace(workdir, args.stop, args.max_seconds, timeout)
            diff = first_diff(base1, blob)
            killed = (code != 0) or (blob != base1)
            if not killed and args.keep:
                diff = "(none; dir kept at %s)" % workdir
            results.append({
                "id": mut["id"],
                "file": mut["file"],
                "desc": mut["desc"],
                "killed": killed,
                "exit": code,
                "diff": diff,
            })
            print("    %-22s %-6s %s"
                  % (mut["id"], "killed" if killed else "SURVIVED", diff))

        killed_count = sum(1 for r in results if r["killed"])
        survivors = [r for r in results if not r["killed"]]

        print()
        print("%-22s %-20s %-50s %-8s %s"
              % ("ID", "FILE", "MUTATION", "RESULT", "FIRST DIFF"))
        print("-" * 140)
        for r in results:
            print("%-22s %-20s %-50s %-8s %s"
                  % (r["id"], r["file"], r["desc"],
                     "killed" if r["killed"] else "SURVIVED", r["diff"]))
        print("-" * 140)
        rate = 100.0 * killed_count / total
        print("mutation: %d/%d killed (%.1f%%), threshold %s (%d required)"
              % (killed_count, total, rate, threshold_text, required))
        if survivors:
            print("mutation: survivors: %s"
                  % ", ".join(r["id"] for r in survivors))
        elapsed = time.time() - started
        print("mutation: elapsed %.1fs (stop=%d, max-seconds=%g)"
              % (elapsed, args.stop, args.max_seconds))
        if args.keep:
            print("mutation: kept temp dirs: %s"
                  % ", ".join(str(d) for d in dirs))

        if killed_count < required:
            print("mutation: FAIL (kill rate below threshold)", file=sys.stderr)
            return 1
        print("mutation: OK (kill rate meets threshold)")
        return 0
    except SetupError as exc:
        print("mutation: setup error: %s" % exc, file=sys.stderr)
        return 2
    finally:
        if not args.keep:
            for d in dirs:
                shutil.rmtree(str(d), ignore_errors=True)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        sys.exit(130)
