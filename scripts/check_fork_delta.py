#!/usr/bin/env python3
"""Verify the fork-delta inventory in docs/fork-delta.md is still true.

The arm-js core in ``js/`` is both the subject under test and (historically)
the oracle.  Every intentional local patch must therefore be (a) present in
the tree and (b) covered by a test, payload, or durable artifact.  This script
fails loudly when either half of that contract rots.

    python3 scripts/check_fork_delta.py

Exit status: 0 if every marker and covering artifact is present, 1 otherwise.
No third-party dependencies.
"""

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Each delta names the patched file, one or more stable marker snippets that
# only exist when the patch is applied, and a covering test/artifact.  An
# optional artifact_marker checks that the artifact still contains the check
# that makes it relevant (so a renamed/deleted test is caught, not just a
# stale path).
DELTAS = [
    {
        "id": "virtio-scatter-reply",
        "title": "9P replies may span writable descriptors (scatter/gather)",
        "file": "js/virtio.js",
        "markers": [
            "Virtio9P.prototype._write_reply = function(reply, start_index, head_index) {",
            'abort("9p reply too long: " + reply.length + " > " + capacity);',
        ],
        "artifact": "eval/guest_eval.sh",
        "artifact_marker": "p9_host_large_size",
    },
    {
        "id": "virtio-descriptor-chains",
        "title": "Descriptor layout is addr/len/flags/next and chains are followed",
        "file": "js/virtio.js",
        "markers": [
            "flags: memctlr.ld_halfword_fast(addr + 12),",
            "next: memctlr.ld_halfword_fast(addr + 14),",
            "Virtio9P.prototype._desc_chain = function(head_index, head_desc) {",
        ],
        "artifact": "eval/guest_eval.sh",
        "artifact_marker": "p9_10k_size",
    },
    {
        "id": "virtio-used-ring-wrap",
        "title": "Used-ring writes are indexed modulo QueueNum (KI-8)",
        "file": "js/virtio.js",
        "markers": [
            "var used_addr = idx_addr + 2 + (idx % num) * 8;",
        ],
        "artifact": "misc/virtio-usedring-test.js",
        "artifact_marker": "wrapped",
    },
    {
        "id": "cp1-fpa-und",
        "title": "Unaccepted CP1/FPA instructions trap as guest UND",
        "file": "js/armv7-cpu.js",
        "markers": [
            "ARMv7_CPU.prototype.coproc_accepted = function(cp) {\n"
            "    return cp == 15; // FIXME\n"
            "};",
            "if (!this.coproc_accepted(cp)) {\n"
            "        this.dump_coprocessor_fault(inst, addr);\n"
            '        throw "UND";',
        ],
        "artifact": "eval/guest_eval.sh",
        "artifact_marker": "sleep 1 && ok sleep",
    },
    {
        "id": "ldrt-writeback",
        "title": "LDRT post-indexed writeback (sleep/FPA userspace path)",
        "file": "js/armv7-cpu.js",
        "markers": [
            "ARMv7_CPU.prototype.ldrt_a1 = function(inst, addr) {\n"
            '    this.print_inst("LDRT A1", inst, addr);',
            "    var is_wback = p === 0 || w == 1;\n"
            "\n"
            "    var valn = this.reg(n);\n"
            "    var offset_addr = valn + (is_add ? imm32 : -imm32);\n"
            "    var address = is_index ? offset_addr : valn;\n"
            "    address = bitops.get_bits64(address, 31, 0); // XXX\n"
            "    var data = this.ld_word(address);\n"
            "    if (is_wback)\n"
            "        this.regs[n] = offset_addr;",
        ],
        "artifact": "eval/guest_eval.sh",
        "artifact_marker": "sleep 1 && ok sleep",
    },
    {
        "id": "movt-bit-range",
        "title": "MOVT writes the high half via set_bits(31, 16)",
        "file": "js/armv7-cpu.js",
        "markers": [
            "this.regs[d] = bitops.set_bits(this.reg(d), 31, 16, imm16);",
        ],
        "artifact": "eval/payloads/src/15-movt.c",
        "artifact_marker": "movt",
    },
    {
        "id": "dsp-halfword-multiply",
        "title": "ARMv6 DSP halfword multiply/multiply-accumulate family",
        "file": "js/armv7-cpu.js",
        "markers": [
            "ARMv7_CPU.prototype.half_mul_apply = function(inst, addr, name, kind, x, y) {",
            "ARMv7_CPU.prototype.smulbb = function(i, a)",
            "ARMv7_CPU.prototype.smlaltt = function(i, a)",
        ],
        "artifact": "misc/umpire-guest-demo.py",
        "artifact_marker": "expected/basic.events",
    },
    {
        "id": "pkhbt-pkhtb",
        "title": "PKHBT/PKHTB pack-halfword instructions",
        "file": "js/armv7-cpu.js",
        "markers": [
            "ARMv7_CPU.prototype.pkhbt = function(inst, addr) {",
            "ARMv7_CPU.prototype.pkhtb = function(inst, addr) {",
        ],
        "artifact": "misc/umpire-guest-demo.py",
        "artifact_marker": "expected/basic.events",
    },
    {
        "id": "guest-abort-delivery",
        "title": "UDF/guest faults are delivered, not fatal to the emulator",
        "file": "js/armv7-cpu.js",
        "markers": [
            "    // UDF (permanently undefined, any condition field).  Deliver the guest's\n"
            "    // undefined-instruction vector so a user process gets SIGILL instead of\n"
            "    // stopping the emulator.\n"
            "    if ((inst & 0x0fff00f0) === 0x07f000f0)\n"
            '        throw "UND";',
        ],
        "artifact": "eval/payloads/src/13-faults.c",
        "artifact_marker": "SIGILL",
    },
    {
        "id": "number64-sub-borrow",
        "title": "Full 64-bit Number64.sub with a borrow between words",
        "file": "js/number64.js",
        "markers": [
            "var borrow = lo < 0 ? 1 : 0;",
            "var hi = (this.high >>> 0) - (obj.high >>> 0) - borrow;",
        ],
        "artifact": "eval/payloads/src/04-divide.c",
        "artifact_marker": "u64_div_hi",
    },
    {
        "id": "shift-count-boundary",
        "title": "LSR/ASR counts >= 32 (bitops, Rs[7:0] path)",
        "file": "js/bitops.js",
        "markers": [
            "return (n >= 32) ? 0 : x >>> n;",
            "if (n >= 32)\n"
            "        return (x & 0x80000000) ? 0xffffffff : 0;",
        ],
        "artifact": "eval/payloads/src/11-shift-boundary.c",
        "artifact_marker": "ASR by >= 32",
    },
    {
        "id": "mul-zero-flag",
        "title": "MULS sets Z for a zero product (KI-12)",
        "file": "js/armv7-cpu.js",
        "markers": [
            "this.cpsr.n = ret.low >>> 31;\n"
            "        this.cpsr.z = (ret.low === 0) ? 1 : 0;",
        ],
        "artifact": "scripts/armcore_diff.py",
        "artifact_marker": "mul_zero_flags",
    },
    {
        "id": "mla-zero-flag",
        "title": "MLAS sets Z for a zero product+addend (KI-12)",
        "file": "js/armv7-cpu.js",
        "markers": [
            "this.cpsr.n = (ret.low >>> 31) & 1;\n"
            "        this.cpsr.z = (ret.low === 0) ? 1 : 0;",
        ],
        "artifact": "scripts/armcore_diff.py",
        "artifact_marker": "mla_zero_flags",
    },
    {
        "id": "free-running-sp804",
        "title": "SP804 derives counters and deadlines from System.now_ns()",
        "file": "js/vexpress.js",
        "markers": [
            "System.prototype.now_ns = function() {",
            "this.deterministic_time = !!",
        ],
        "artifact": "misc/deterministic-check.py",
        "artifact_marker": "HEADLESS_DETERMINISTIC_TIME",
    },
    {
        "id": "inject-time-leak",
        "title": "Test-only host-clock leak switch for the determinism negative control",
        "file": "js/vexpress.js",
        "markers": [
            "var HEADLESS_INJECT_TIME_LEAK = (typeof process !== 'undefined' && process &&",
            "if (HEADLESS_INJECT_TIME_LEAK) {",
        ],
        "artifact": "misc/determinism-negative-control.py",
        "artifact_marker": "HEADLESS_INJECT_TIME_LEAK",
    },
]


def check_delta(delta):
    """Return a list of failure strings for one delta (empty means ok)."""
    failures = []
    target = ROOT / delta["file"]
    text = None
    try:
        text = target.read_text(encoding="utf-8")
    except OSError as exc:
        failures.append("%s: cannot read %s (%s)" % (delta["id"], target, exc))

    if text is not None:
        for marker in delta["markers"]:
            if marker not in text:
                snippet = marker.replace("\n", "\\n")
                if len(snippet) > 80:
                    snippet = snippet[:77] + "..."
                failures.append("%s: marker missing from %s: %r"
                                % (delta["id"], delta["file"], snippet))

    artifact = ROOT / delta["artifact"]
    if not artifact.exists():
        failures.append("%s: covering artifact missing: %s"
                        % (delta["id"], delta["artifact"]))
    elif delta.get("artifact_marker"):
        try:
            artifact_text = artifact.read_text(encoding="utf-8")
        except OSError as exc:
            failures.append("%s: cannot read artifact %s (%s)"
                            % (delta["id"], artifact, exc))
        else:
            if delta["artifact_marker"] not in artifact_text:
                failures.append(
                    "%s: artifact %s no longer contains the covering check %r"
                    % (delta["id"], delta["artifact"], delta["artifact_marker"]))

    return failures


def main():
    print("fork-delta: checking %d intentional local patches" % len(DELTAS))
    failures = []
    width = max(len(d["id"]) for d in DELTAS)
    for delta in DELTAS:
        item_failures = check_delta(delta)
        failures.extend(item_failures)
        status = "FAIL" if item_failures else "ok"
        print("  [%-4s] %-*s  %s -> %s"
              % (status, width, delta["id"], delta["file"], delta["artifact"]))
        for failure in item_failures:
            print("         %s" % failure)

    if failures:
        print("fork-delta: FAILED (%d problem%s)"
              % (len(failures), "" if len(failures) == 1 else "s"))
        return 1

    print("fork-delta: all markers present and every artifact exists")
    return 0


if __name__ == "__main__":
    sys.exit(main())
