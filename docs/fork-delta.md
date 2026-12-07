# Fork delta — intentional local patches to `js/`

**Status:** protected set, verified by `scripts/check_fork_delta.py`
**Base upstream:** `5afce12`
**Inventory as of:** 2026-12-06 (`5c93f62`)

The upstream JS core is no longer an untouched oracle: this fork repairs
several CPU and virtio defects that the stock image hits. Those edits are
intentional, but until now they were protected only by prose in `AGENTS.md`.
This file is the machine-checked inventory. Each row records the patched file,
a stable marker that proves the patch is present, and the test/payload/artifact
that would fail if it regressed.

Run the checker with either:

```sh
python3 scripts/check_fork_delta.py
make fork-delta
```

It exits nonzero with a per-item report if a marker disappears or a covering
artifact is deleted/renamed.

## Protected patches

| ID | File | Patch | Marker(s) checked | Covering test / artifact |
|---|---|---|---|---|
| `virtio-scatter-reply` | `js/virtio.js` | Replies are written across the writable descriptor chain, not just descriptor 1 (ADR 0005). | `Virtio9P.prototype._write_reply = function(...)`; `9p reply too long:` capacity guard | `eval/guest_eval.sh` → `p9_host_large_size` (10 KiB host file read) |
| `virtio-descriptor-chains` | `js/virtio.js` | Descriptor layout is `addr[8], len[4], flags[2], next[2]`; request/reply chains are followed (ADR 0006). | `flags: memctlr.ld_halfword_fast(addr + 12)`; `next: ...(addr + 14)`; `Virtio9P.prototype._desc_chain` | `eval/guest_eval.sh` → `p9_10k_size` (10 KiB guest write) |
| `virtio-used-ring-wrap` | `js/virtio.js` | Used-ring slot is `idx % QueueNum`; without it multi-MiB `/v9fs` reads corrupt the `tty_struct` (KI-8). | `var used_addr = idx_addr + 2 + (idx % num) * 8;` | `misc/virtio-usedring-test.js` (run by `./eval.sh --fast`) |
| `cp1-fpa-und` | `js/armv7-cpu.js` | Unaccepted CP1/FPA coprocessor instructions raise guest `UND` instead of stopping the emulator. | `coproc_accepted` returns `cp == 15`; `dump_coprocessor_fault(...); throw "UND"` | `eval/guest_eval.sh` → `sleep` (busybox NWFPE path) |
| `ldrt-writeback` | `js/armv7-cpu.js` | `LDRT` honours post-index writeback (`p === 0 || w == 1`); the missing writeback broke the `sleep` userspace path (KI-1). | `ldrt_a1` function + the `is_wback`/`regs[n] = offset_addr` block | `eval/guest_eval.sh` → `sleep` |
| `movt-bit-range` | `js/armv7-cpu.js` | `MOVT` uses `set_bits(reg, 31, 16, imm16)`; the old `(16, 31)` range corrupted every 32-bit constant (KI-10). | `bitops.set_bits(this.reg(d), 31, 16, imm16)` | `eval/payloads/src/15-movt.c` (qemu-arm differential) |
| `dsp-halfword-multiply` | `js/armv7-cpu.js` | Implements the ARMv6 DSP halfword multiply/accumulate family (`SMULxy`, `SMLAx y`, `SMLALxy`, `SMULW`, `SMLAW`) instead of `abort_not_impl` (KI-11). | `half_mul_apply` definition; `smulbb`…`smlaltt` wrappers | `misc/umpire-guest-demo.py` (golden `expected/basic.events`) |
| `pkhbt-pkhtb` | `js/armv7-cpu.js` | Implements `PKHBT`/`PKHTB` (formerly `throw "PKH"`) (KI-11). | `ARMv7_CPU.prototype.pkhbt`; `ARMv7_CPU.prototype.pkhtb` | `misc/umpire-guest-demo.py` (golden `expected/basic.events`) |
| `guest-abort-delivery` | `js/armv7-cpu.js` | `UDF` and guest memory faults are delivered as `SIGILL`/`SIGSEGV`; they do not halt the emulator (KI-9). | UDF mask `(inst & 0x0fff00f0) === 0x07f000f0` → `throw "UND"` | `eval/payloads/src/13-faults.c` |
| `number64-sub-borrow` | `js/number64.js` | `Number64.sub` borrows across words; the old equal-high-word shortcut made `MLS`-based 64-bit division return a negative low word. | `var borrow = lo < 0 ? 1 : 0;`; borrowed high-word subtraction | `eval/payloads/src/04-divide.c` (`__aeabi_uldivmod` path) |
| `shift-count-boundary` | `js/bitops.js` | `LSR`/`ASR` by `>= 32` return 0 / sign-fill (previously only `== 32` was special-cased). | `return (n >= 32) ? 0 : x >>> n;`; `if (n >= 32) return (x & 0x80000000) ? ...` | `eval/payloads/src/11-shift-boundary.c` |
| `mul-zero-flag` | `js/armv7-cpu.js` | `MULS` sets Z when the 32-bit product is zero; the old code compared the `Number64` result object to `0`, so Z never set (KI-12). | `this.cpsr.z = (ret.low === 0) ? 1 : 0;` in `mul` (Z uses the low 32 bits) | `scripts/armcore_diff.py` → `mul_zero_flags` + `mul_low_word_zero_flags` |
| `mla-zero-flag` | `js/armv7-cpu.js` | `MLAS` sets Z when the product+addend is zero; same `Number64`-vs-`0` bug (KI-12). | `this.cpsr.z = (ret.low === 0) ? 1 : 0;` in `mla` (Z uses the low 32 bits) | `scripts/armcore_diff.py` → `mla_zero_flags` |
| `free-running-sp804` | `js/vexpress.js` | One guest-visible time source, `System.now_ns()`; SP804 counters/deadlines interpolate from it and support `HEADLESS_DETERMINISTIC_TIME=1` (ADR 0007). | `System.prototype.now_ns = function() {`; `this.deterministic_time = !!` | `misc/deterministic-check.py` (two byte-identical runs) |
| `inject-time-leak` | `js/vexpress.js` | Test-only `HEADLESS_INJECT_TIME_LEAK` adds a host-clock term to deterministic `now_ns()`; default off keeps normal output byte-identical. It proves the determinism gate is sensitive to a real leak (ADR 0010). | `var HEADLESS_INJECT_TIME_LEAK = (typeof process !== 'undefined' && process &&`; `if (HEADLESS_INJECT_TIME_LEAK) {` | `misc/determinism-negative-control.py` (leak must turn `deterministic-check.py` red, clean control green) |

`js/armv7-mmu.js` also carries the guest-fault helpers (`raise_permission_fault`,
`raise_domain_fault`) used by `guest-abort-delivery`; the marker/artifact pair
above is the end-to-end guard.

Non-`js/` upstream patches (`misc/`, `eval/`, `rust/`) are outside this
inventory; they are additive and have their own tests.

## Payload image pin

The Docker payload toolchain is **pinned by digest**, not by the mutable
`py312` tag. The authoritative reference is:

```text
armjs-payload-builder@sha256:94694772c85baaf5e63db7a7e55c8695aadd56072e33022efc8f70e584f31312
```

The digest is recorded in the `Makefile` as `PAYLOAD_IMAGE_DIGEST`. Resolve it
from a locally cached image with:

```sh
docker image inspect armjs-payload-builder:py312 \
    --format '{{index .RepoDigests 0}}'
```

`make image-digest` runs the same command. If the digest changes, that is a
toolchain change: update `PAYLOAD_IMAGE_DIGEST` here and in the `Makefile`, then
re-run `make external`.

The tag-based `make payload-build` path remains the local rebuild workflow
(Docker cannot build directly to a digest reference); the digest above is the
reproducible reference for CI and for pulling a known-good oracle image.

## Adding a delta

1. Add the patch and the marker snippet (a line or two that only exists with
   the patch).
2. Add or point at a covering test/payload/artifact and, where useful, a token
   that must remain in it.
3. Add the entry to `DELTAS` in `scripts/check_fork_delta.py` and to the table
   above.
4. `python3 scripts/check_fork_delta.py` must stay green.
