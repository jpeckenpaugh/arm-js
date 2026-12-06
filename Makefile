# arm-js — reproducible scenarios
#
# Common entry points:
#   make help            list targets
#   make check           fast checks + full boot eval (green gate)
#   make scenarios       deterministic + timer + KI-8 boot checks
#   make external        Docker-dependent payload corpus + guest clients
#
# Everything is also runnable directly; these targets just pin the commands.

SHELL   := /bin/sh
PYTHON  ?= python3
NODE    ?= node
DOCKER  ?= docker
IMAGE   ?= armjs-payload-builder:py312
SHARE   ?= ./share
STOP    ?= 2000000
SEED    ?= 42

.PHONY: help all check fast eval boot run9p payloads payload-build payload-diff \
        umpire umpire-demo umpire-play determinism timer-probe ki8 scenarios \
        external clean-logs

help:
	@printf '%s\n' \
	  'arm-js reproducible scenarios:' \
	  '  make check           fast checks + full boot eval' \
	  '  make fast            ./eval.sh --fast' \
	  '  make eval            ./eval.sh' \
	  '  make boot            ./eval.sh --boot' \
	  '  make run9p           boot with $(SHARE) exported as /v9fs' \
	  '  make scenarios       determinism + timer + KI-8 checks' \
	  '  make determinism     two deterministic traces must match (STOP=)' \
	  '  make timer-probe     SP804/uptime probe inside the guest' \
	  '  make ki8             multi-MiB /v9fs read/tail regression' \
	  '  make payload-build   build the qemu-arm payload corpus (Docker)' \
	  '  make payload-diff    15 payloads vs qemu-arm (needs build)' \
	  '  make payloads        payload-build + payload-diff' \
	  '  make umpire          build the guest JSONL/menu clients (Docker)' \
	  '  make umpire-demo     JSONL client vs expected/basic.events' \
	  '  make umpire-play     interactive menu client transcript + hash' \
	  '  make external        payloads + umpire + both demos' \
	  '  make clean-logs      remove generated eval/last_*.log artifacts'

all: check

check: fast eval

fast:
	./eval.sh --fast

eval:
	./eval.sh

boot:
	./eval.sh --boot

run9p:
	./run-9p.sh --share $(SHARE)

scenarios: determinism timer-probe ki8

determinism:
	$(PYTHON) misc/deterministic-check.py --stop $(STOP)

timer-probe:
	$(PYTHON) misc/timer-probe.py

ki8:
	$(PYTHON) misc/ki8-check.py

payload-build:
	ARMJS_PAYLOAD_IMAGE=$(IMAGE) sh eval/payloads/build.sh

payload-diff:
	$(PYTHON) eval/payload_diff.py --no-build --image $(IMAGE)

payloads: payload-build payload-diff

umpire:
	ARMJS_PAYLOAD_IMAGE=$(IMAGE) sh misc/build-umpire-guest.sh

umpire-demo:
	$(PYTHON) misc/umpire-guest-demo.py

umpire-play:
	$(PYTHON) misc/umpire-play-demo.py

external: payloads umpire umpire-demo umpire-play

clean-logs:
	rm -f eval/last_boot.log eval/last_failure.md eval/last_coverage.json \
	      eval/last_timer_probe.log eval/last_ki8.log \
	      eval/payloads/last_diff.json
