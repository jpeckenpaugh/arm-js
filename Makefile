# arm-js — reproducible scenarios
#
# Common entry points:
#   make help            list targets
#   make ci-local        fork-delta check + fast eval (mirrors CI)
#   make check           fast checks + full boot eval + CPU payload gate
#   make scenarios       deterministic + timer + KI-8 boot checks
#   make external        Docker-dependent payload corpus + guest clients
#
# Everything is also runnable directly; these targets just pin the commands.

SHELL   := /bin/sh
PYTHON  ?= python3
NODE    ?= node
DOCKER  ?= docker
IMAGE   ?= armjs-payload-builder:py312
# The payload builder is pinned by digest (see docs/fork-delta.md). The tag
# above remains usable for local rebuilds; this is the reproducible reference.
# Resolve the cached tag's digest with: make image-digest
PAYLOAD_IMAGE_DIGEST ?= sha256:94694772c85baaf5e63db7a7e55c8695aadd56072e33022efc8f70e584f31312
PAYLOAD_IMAGE ?= armjs-payload-builder@$(PAYLOAD_IMAGE_DIGEST)
SHARE   ?= ./share
STOP    ?= 2000000
STOPS   ?= 100000,300000,1000000,2000000
SEED    ?= 42
# Fast CPU subset enforced by `make check` / CI. Covers ALU/conditions,
# shifts, multiply, division, and MOVT (see eval/payloads/manifest.json).
CPU_GATE_IDS ?= 01,02,03,04,15
GAME    ?= umpire
# Pinned 128x128 GPU demo hash from arm-run --gpu-selftest (B28).
GPU_HASH ?= 0x09bf7db223e17525

.PHONY: help all ci-local fork-delta image-digest check fast eval boot cpu-gate \
        payload-gate mutation run9p payloads payload-build payload-diff umpire umpire-demo \
        umpire-play umpire-core umpire-core-check determinism determinism-envelope determinism-negative \
        timer-probe ki8 scenarios external clean-logs arm-core-test arm-core-diff \
        arm-run-check web web-check game-core-test bym-core-test referee-test referee-selftest referee-check \
        referee-demo game-app game-app-check \
        gpu-protocol-test gpu-device-test gpu-selftest gpu-selftest-negative \
        gpu-app gpu-check gpu-check-negative

help:
	@printf '%s\n' \
	  'arm-js reproducible scenarios:' \
	  '  make ci-local        fork-delta + fast eval (CI mirror; CI_LOCAL_BOOT=1 adds boot)' \
	  '  make fork-delta      verify js/ patches and their covering artifacts' \
	  '  make image-digest    print the pinned payload image digest' \
	  '  make check           fast checks + full boot eval + CPU gate (Docker)' \
	  '  make fast            ./eval.sh --fast (Docker-free)' \
	  '  make eval            ./eval.sh (Docker-free)' \
	  '  make boot            ./eval.sh --boot (Docker-free)' \
	  '  make cpu-gate        payload subset vs qemu-arm (Docker; in check)' \
	  '  make payload-gate    full 15-payload corpus vs qemu-arm (Docker; required in CI)' \
	  '  make arm-core-test   cargo test rust/arm-core (fast; in ci-local/check)' \
	  '  make arm-core-diff   Rust core micro-traces vs the JS CPU oracle' \
	  '  make arm-run-check   validate boot images load at the vexpress addresses (fast)' \
	  '  make mutation        mutation negative control (slow, diagnostic)' \
	  '  make run9p           boot with $(SHARE) exported as /v9fs' \
	  '  make scenarios       determinism + timer + KI-8 checks' \
	  '  make determinism     two deterministic traces must match (STOP=)' \
	  '  make determinism-envelope  sweep STOPS and write eval/determinism_envelope.json' \
	  '  make determinism-negative  injected time leak must turn the check red' \
	  '  make timer-probe     SP804/uptime probe inside the guest' \
	  '  make ki8             multi-MiB /v9fs read/tail regression' \
	  '  make payload-build   build the qemu-arm payload corpus (Docker)' \
	  '  make payload-diff    15 payloads vs qemu-arm (needs build)' \
	  '  make payloads        payload-build + payload-diff' \
	  '  make umpire          build the guest JSONL/menu clients (Docker)' \
	  '  make umpire-demo     JSONL client vs expected/basic.events' \
	  '  make umpire-play     interactive menu client transcript + hash' \
	  '  make umpire-core     run share/umpire-play bare-metal on the Rust core' \
	  '  make umpire-core-check  bare-metal transcript vs qemu-arm (Docker)' \
	  '  make game-core-test  cargo test the game/referee core + vendored bym-core (fast)' \
	  '  make referee-test    referee-cli TCP + shared-folder transport tests' \
	  '  make referee-selftest  in-process UMPIRE + Checkers two-client transcripts' \
	  '  make referee-check   game-core tests + referee tests + both selftests' \
	  '  make referee-demo    two real socket clients against one referee (GAME=)' \
	  '  make game-app        build the ARM appliance menu (Docker)' \
	  '  make game-app-check  scripted menu/game transcript on the wasm machine' \
	  '  make gpu-protocol-test  GPU command protocol unit tests (fast)' \
	  '  make gpu-device-test    GPU device + reference scene tests (fast)' \
	  '  make gpu-selftest       host-only 128x128 reference render + hash' \
	  '  make gpu-app         run the appliance and choose menu item 9 (GPU demo)' \
	  '  make gpu-check       build the appliance and assert the pinned GPU hash (Docker)' \
	  '  make gpu-check-negative  corrupt-stream control must fail loudly' \
	  '  make web            build the wasm32 browser machine + site assets' \
	  '  make web-check      headless wasm machine + game appliance checks' \
	  '  make external        payloads + umpire + both demos' \
	  '  make clean-logs      remove generated eval/last_*.log artifacts'

all: check

check: arm-core-test game-core-test referee-check fast eval cpu-gate gpu-check

# Local mirror of the CI `fast` job. Set CI_LOCAL_BOOT=1 to add `./eval.sh --boot`.
ci-local: fork-delta arm-core-test arm-run-check game-core-test referee-check web-check \
          gpu-protocol-test gpu-device-test gpu-selftest
	./eval.sh --fast
	@if [ "$${CI_LOCAL_BOOT:-0}" = "1" ]; then \
		echo "==> ci-local: boot eval (CI_LOCAL_BOOT=1)" >&2; \
		./eval.sh --boot; \
	else \
		echo "==> ci-local: boot eval skipped (set CI_LOCAL_BOOT=1 to run)" >&2; \
	fi

fork-delta:
	$(PYTHON) scripts/check_fork_delta.py

image-digest:
	@printf '%s\n' "pinned:  $(PAYLOAD_IMAGE)"
	@$(DOCKER) image inspect $(IMAGE) --format '{{index .RepoDigests 0}}'

fast: arm-core-test
	./eval.sh --fast

eval:
	./eval.sh

boot:
	./eval.sh --boot

# CPU correctness in the default gate: a small, fast payload subset against
# the qemu-arm oracle. Needs Docker and prebuilt eval/payloads/build artifacts
# (`make payload-build` on a clean clone). `fast`/`eval`/`boot` stay Docker-free.
cpu-gate:
	@printf '%s\n' "==> cpu-gate: payload subset $(CPU_GATE_IDS) vs qemu-arm"
	$(PYTHON) eval/payload_diff.py --no-build --image $(PAYLOAD_IMAGE) \
	    --only $(CPU_GATE_IDS)

# Required full CPU gate: every payload against the qemu-arm oracle. CI runs
# this on push after building the corpus; locally it needs prebuilt
# eval/payloads/build artifacts and the pinned image. `cpu-gate` stays the fast
# local subset.
payload-gate:
	@printf '%s\n' "==> payload-gate: all payloads vs qemu-arm (required gate)"
	$(PYTHON) eval/payload_diff.py --no-build --image $(PAYLOAD_IMAGE)

# Mutation negative control: seeds 20 semantic JS-core mutations, requires
# >=18/20 killed by the deterministic 300k-instruction trace. Not in `check`
# (slower; diagnostic), run it after instruction/bitops changes.
mutation:
	$(PYTHON) scripts/mutation_test.py

# Rust core unit tests (no_std crate; std only for the test harness).
arm-core-test:
	cargo test --manifest-path rust/arm-core/Cargo.toml

# Differential micro-program traces: rust/arm-core vs the JS CPU oracle.
# Writes eval/armcore_diff.json and exits nonzero on any divergence.
arm-core-diff:
	$(PYTHON) scripts/armcore_diff.py

# Loader skeleton (Sprint 4.5): validate the three boot blobs at their
# vexpress load addresses. Fast, Docker-free, part of `make ci-local`.
arm-run-check:
	cargo run --quiet --manifest-path rust/arm-run/Cargo.toml -- --check

run9p:
	./run-9p.sh --share $(SHARE)

scenarios: determinism determinism-negative timer-probe ki8

determinism:
	$(PYTHON) misc/deterministic-check.py --stop $(STOP)

# Measured envelope: every stop in STOPS is run twice and compared byte-for-byte.
# Kept out of `scenarios` so the cheap gate does not depend on the full sweep;
# CI runs this target in the boot job.
determinism-envelope:
	$(PYTHON) misc/determinism-envelope.py --stops $(STOPS)

# Negative control: inject a host-clock leak on the guest-visible time path and
# require the determinism check to fail, then require a clean pass.
determinism-negative:
	$(PYTHON) misc/determinism-negative-control.py

timer-probe:
	$(PYTHON) misc/timer-probe.py

ki8:
	$(PYTHON) misc/ki8-check.py

payload-build:
	ARMJS_PAYLOAD_IMAGE=$(IMAGE) sh eval/payloads/build.sh

payload-diff:
	$(PYTHON) eval/payload_diff.py --no-build --image $(PAYLOAD_IMAGE)

payloads: payload-build payload-diff

umpire:
	ARMJS_PAYLOAD_IMAGE=$(PAYLOAD_IMAGE) sh misc/build-umpire-guest.sh

umpire-demo:
	$(PYTHON) misc/umpire-guest-demo.py

umpire-play:
	$(PYTHON) misc/umpire-play-demo.py

# Bare-metal UMPIRE: run the freestanding menu client on the Rust core with the
# flat-RAM ELF loader and syscall shim. Interactive stdin/stdout; pipe keys in
# for a scripted transcript.
UMPIRE_PLAY ?= ./share/umpire-play
umpire-core:
	@if [ ! -f "$(UMPIRE_PLAY)" ]; then \
		echo "umpire-core: $(UMPIRE_PLAY) is missing"; \
		echo "  build it first with: make umpire"; \
		exit 1; \
	fi
	cargo run --quiet --manifest-path rust/arm-run/Cargo.toml -- \
	    --baremetal $(UMPIRE_PLAY)

# Differential: bare-metal transcript vs qemu-arm over scripted key sequences.
# Needs Docker and the pinned payload image; writes eval/umpire_core_diff.json.
umpire-core-check:
	$(PYTHON) scripts/umpire_core_diff.py --image $(PAYLOAD_IMAGE)

external: payloads umpire umpire-demo umpire-play umpire-core-check

# Two-player referee: no_std game core + one authority, two line clients.
game-core-test: bym-core-test
	cargo test --manifest-path rust/game-core/Cargo.toml

# Vendored Byte-Y-Mice engine tests (path dependency; not run by game-core's tests).
bym-core-test:
	cargo test --manifest-path vendor/bym-livive-net/Cargo.toml

referee-test:
	cargo test --manifest-path rust/referee-cli/Cargo.toml

referee-selftest:
	cargo run --quiet --manifest-path rust/referee-cli/Cargo.toml -- --game umpire --selftest
	cargo run --quiet --manifest-path rust/referee-cli/Cargo.toml -- --game checkers --selftest

referee-check: game-core-test referee-test referee-selftest

# ARM appliance: one text menu, no framebuffer, games compiled into the guest.
referee-demo:
	cargo build --quiet --manifest-path rust/referee-cli/Cargo.toml
	$(PYTHON) scripts/referee-demo.py --game $(GAME)

game-app:
	sh misc/build-game-app.sh

game-app-check: web
	node scripts/game-app-check.mjs \
	    --wasm web/arm-machine.wasm --elf web/game-appliance.elf

# GPU appliance (B28): syscall 400 + vendored lodolite GLES device.
gpu-protocol-test:
	cargo test --manifest-path rust/gpu-protocol/Cargo.toml

gpu-device-test:
	cargo test --manifest-path rust/gpu-device/Cargo.toml

gpu-selftest:
	cargo run --quiet --manifest-path rust/arm-run/Cargo.toml -- --gpu-selftest

gpu-selftest-negative:
	@if cargo run --quiet --manifest-path rust/arm-run/Cargo.toml -- --gpu-selftest-negative; then \
	    echo "gpu-selftest-negative: FAIL (corrupt stream was accepted)" >&2; \
	    exit 1; \
	else \
	    echo "gpu-selftest-negative: PASS (corrupt stream rejected)"; \
	fi

gpu-app: game-app
	cargo run --quiet --manifest-path rust/arm-run/Cargo.toml -- \
	    --baremetal share/game-appliance

gpu-check: game-app
	@if [ "$${GPU_EXPECT_NEGATIVE:-0}" = "1" ]; then \
	    $(PYTHON) scripts/gpu-check.py --negative; \
	else \
	    $(PYTHON) scripts/gpu-check.py --elf share/game-appliance --hash $(GPU_HASH); \
	fi

gpu-check-negative:
	$(PYTHON) scripts/gpu-check.py --negative

# Browser machine: arm-core + ELF loader + syscall shim compiled to wasm32.
# The site is served from web/ (GitHub Pages, main:/web).
web:
	cargo build --manifest-path rust/arm-wasm/Cargo.toml \
	    --release --target wasm32-unknown-unknown
	cp rust/arm-wasm/target/wasm32-unknown-unknown/release/arm_wasm.wasm \
	    web/arm-machine.wasm
	@if [ -f share/game-appliance ]; then \
		cp share/game-appliance web/game-appliance.elf; \
	elif [ -f web/game-appliance.elf ]; then \
		echo "web: using committed web/game-appliance.elf"; \
	else \
		echo "web: no game appliance ELF (run: make game-app)"; \
		exit 1; \
	fi
	@if [ -f share/umpire-play ]; then \
		cp share/umpire-play web/umpire-play.elf; \
	elif [ -f web/umpire-play.elf ]; then \
		echo "web: using committed web/umpire-play.elf"; \
	else \
		echo "web: no UMPIRE ELF (run: make umpire)"; \
		exit 1; \
	fi

web-check: web
	node web/actions.check.mjs
	node scripts/arm-wasm-check.mjs \
	    --wasm web/arm-machine.wasm --elf web/umpire-play.elf
	node scripts/game-app-check.mjs \
	    --wasm web/arm-machine.wasm --elf web/game-appliance.elf

clean-logs:
	rm -f eval/last_boot.log eval/last_failure.md eval/last_coverage.json \
	      eval/last_timer_probe.log eval/last_ki8.log \
	      eval/payloads/last_diff.json eval/armcore_diff.json
