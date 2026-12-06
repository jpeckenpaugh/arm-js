# ARMv6 initiative — two-review synthesis

**Date:** 2026-12-06
**Subject:** [`../initiatives/2026-12-06-armv6-linux310-rust.md`](../initiatives/2026-12-06-armv6-linux310-rust.md)
**Method:** two independent read-only sub-agent reviews — one conservative
systems engineer, one theory-oriented reviewer.

> **Update (2026-12-06, later session):** B05/KI-1 and the SP804 time model are
> resolved; B10/B11 are done (13-payload corpus + `qemu-arm` differential). The
> ARMv6 M0/oracle analysis below remains current, but the “B05 remains
> broken” and “attack B05 first” lines are historical.

## Consensus

Both reviewers reject launching the initiative **as written** and converge on a
bounded, gated M0 spike.

| Finding | Conservative | Theorist |
|---|---|---|
| M0 reference is the whole risk | QEMU likely has **no PB1176**; `realview-eb` is ARM926, `realview-eb-mpcore` is ARM11MPCore, `pb-a8`/`pbx-a9` are ARMv7; only ARM1176 QEMU target is `raspi0/1` | oracle validity must be proven; agreement with another surrogate is not fidelity |
| Time model is the real prize | extract virtual clock/SP804 deadlines/WFI fast-forward into arm-js first | `Start + tick` + WFI stutter equivalence; the same idea as B05 |
| Reduction is overstated | board, boot protocol, ABI, toolchain, and oracle also change | five axes vary at once, not one; “peripheral families constant” ≠ “peripheral model constant” |
| arm-js parity is confounded | different kernel/config/board/CPU; not a fidelity oracle for the Rust core | only the PB1176 reference is the fidelity oracle; arm-js is a regression check |
| Side-cars need discipline | start minimal; avoid a second OS | specify mailbox/algebra/ownership; entropy denial at M0; normalization as oracle spec |
| 9P/eval gap | M5 shell tests depend on `/v9fs`; PB1176 has no virtio-mmio | storage deferred but tests depend on it |
| Mainline risk | high opportunity cost; B05 was broken at review time (now resolved) | durable yield is the method/interface algebra, not the v6 core |

## Where they differ

- **Conservative:** more pessimistic on schedule and toolchain; recommends
  doing B05 and/or B16–B20 on vexpress first; PB1176 only with real hardware or
  an explicit ARMv6K/BCM2835 fallback.
- **Theorist:** more optimistic about the conceptual value; recommends explicit
  proof obligations (`advance(n) ≡ n·step`, WFI stutter equivalence, IRQ
  sampling, clock/platform ownership), and a reframed experiment that builds
  the pure core against the existing vexpress oracle first.

## Recommendation carried forward

1. **Do not start the second emulator as proposed.**
2. **P0:** verify the reference oracle. If there is no PB1176 (or matching
   ATAGS) reference, M0 fails; choose real hardware, ARMv6K EB MPCore, BCM2835
   (with a kernel-version change), or stop.
3. **P0:** extract the virtual clock/timer deadline model into arm-js and
   attack B05 first (done later: B05/KI-1 resolved).
4. **P1:** if the Rust core is the goal, build it against the existing vexpress
   ARMv7 oracle first (B16–B20), then add ARMv6 as a second backend.
5. **P1:** make explicit: `advance(n) ≡ n·step`; WFI stutter equivalence; IRQ
   sampling; timer/GIC/clock ownership; mailbox trace; entropy denial at M0;
   UART normalization spec.
6. **P2:** if PB1176 remains mandatory, use a 1-week M0-only spike with kill
   gates; fall back to PB1176 + 3.19 DT or BCM2835/raspi0 + 3.18/3.19.

## Bottom line

The initiative’s best idea is the **deterministic time model**, not the second
emulator. A second emulator without a reliable oracle would be a large
opportunity cost and would not explain B05. Treat ARMv6 as a gated research
spike after the time model and the vexpress Rust core are further along.
