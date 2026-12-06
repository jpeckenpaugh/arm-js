# Reproducibility Makefile and scenario checks

Date: **2026-12-06**
Scope: root `Makefile`, three new drivers (`misc/deterministic-check.py`,
`misc/timer-probe.py`, `misc/ki8-check.py`), and a deterministic-mode trace fix.

## Why

Several checks existed only as ad-hoc `/tmp` drivers or manual console
sessions: the SP804 probe, the deterministic two-run comparison, and the
multi-MiB `/v9fs` read/tail regression. They are now one-command targets.

## Targets

```text
make help            list targets
make check           fast checks + full boot eval
make fast / eval / boot
make run9p           boot with $(SHARE) exported as /v9fs
make scenarios       determinism + timer-probe + ki8
make determinism     two deterministic traces must match (STOP=...)
make timer-probe     SP804/uptime probe inside the guest
make ki8             multi-MiB /v9fs read/tail regression
make payload-build   build the qemu-arm corpus (Docker)
make payload-diff    15 payloads vs qemu-arm
make payloads        build + diff
make umpire          build the JSONL/menu guest clients (Docker)
make umpire-demo     JSONL client vs expected/basic.events
make umpire-play     menu client transcript + hash
make external        payloads + umpire + both demos
make clean-logs      remove generated eval/last_*.log artifacts
```

`make scenarios` and `make check` are Docker-free. `make external` requires the
cached `armjs-payload-builder:py312` image and the
`armv7-unknown-linux-gnueabi` Rust target.

## Results (this pass)

| Target | Result |
|---|---|
| `make determinism` (2,000,000 instructions) | PASS: stdout 1813 B and stderr 8811 B byte-identical; `PC=0xc00a83f8` |
| `make timer-probe` | PASS: guest uptime 2.03 → 10.04 s; SP804 trace present |
| `make ki8` | PASS: 1 MiB and 4 MiB full reads + `tail -n 1`; no oops |
| `make umpire-play` | PASS: all five round lines + `0x48f2082f6ae60e09` |
| `make payload-diff` | PASS: 15/15 vs `qemu-arm` |
| `make fast` | PASS |
| `make eval` | PASS: 21 tests (20 pass, 1 documented skip), 46/46 guest checks |

## Fix found by the new check

`make determinism` initially failed: the 250 ms `[sp804]` **debug snapshot** is
host-timed, so one run had an extra snapshot line. Guest-visible time was
already deterministic, but the trace was not. The snapshot is now disabled in
`HEADLESS_DETERMINISTIC_TIME=1` mode; two runs are byte-identical in stdout,
host trace, and terminal PC. This is a debug-output fix only; timer behavior is
unchanged.

Logs: `eval/last_timer_probe.log`, `eval/last_ki8.log` (gitignored).
