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
# Reference Lokarta checkout for the World Maker generator/oracle gate.
WORLD_MAKER_REF ?= ../lokarta
# Pinned 128x128 GPU demo hash from arm-run --gpu-selftest (B28).
GPU_HASH ?= 0x09bf7db223e17525

.PHONY: help all ci-local fork-delta image-digest check fast eval boot cpu-gate \
        payload-gate mutation run9p payloads payload-build payload-diff umpire umpire-demo \
        umpire-play umpire-core umpire-core-check determinism determinism-envelope determinism-negative \
        timer-probe ki8 scenarios external clean-logs arm-core-diff \
        arm-run-check arm9p-native-test instruction-census rust-boot rust-boot-check rust-9p-check rust-eval \
        linux-3.19-build linux-3.19-share linux-3.19-boot linux-3.19-check \
        linux-4.19-build linux-4.19-share linux-4.19-boot linux-4.19-check \
        linux-wasm linux-wasm-check linux-wasm-serve linux-4.19-wasm-check \
        web web-check game-core-test referee-test referee-selftest referee-check \
        referee-demo game-app game-app-check world-maker-check \
        gpu-protocol-test gpu-device-test gpu-selftest gpu-selftest-negative \
        gpu-app gpu-check gpu-check-negative gpu-frame-check spin-page-check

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
	  '  make arm-core-diff   published ldlt-arm-core micro-traces vs the JS CPU oracle' \
	  '  make arm-run-check   validate boot images load at the vexpress addresses (fast)' \
	  '  make arm9p-native-test  cargo test the native 9P HostFs (fast)' \
	  '  make rust-boot       boot Linux 3.10 on the Rust CPU (interactive, unlimited)' \
	  '  make rust-boot-check scripted boot to the guest shell on the Rust CPU' \
	  '  make rust-9p-check   boot with a host share and read/write /v9fs on the Rust CPU' \
	  '  make rust-eval       run the full 46-check guest suite on the Rust boot + /v9fs' \
	  '  make linux-3.19-build  build Linux 3.19.8 in the pinned Docker builder' \
	  '  make linux-3.19-boot   boot 3.19.8 with $(LINUX_319_SHARE) at /v9fs (unlimited)' \
	  '  make linux-3.19-check  scripted 3.19.8 boot to the guest shell' \
	  '  make linux-4.19-build  build Linux 4.19.325 with the pinned builder' \
	  '  make linux-4.19-boot   boot 4.19.325 with $(SHARE) at /v9fs (unlimited)' \
	  '  make linux-4.19-check  scripted 4.19.325 boot to the guest shell' \
	  '  make linux-wasm       build the browser console + both kernel assets' \
	  '  make linux-wasm-check headless 3.19 browser-console boot gate' \
	  '  make linux-4.19-wasm-check headless 4.19 browser-console boot gate' \
	  '  make linux-wasm-serve serve web/ at http://localhost:8080/linux/' \
	  '  make instruction-census  decode census of a full boot to the guest shell (Docker-free)' \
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
	  '  make game-core-test  cargo test the game/referee core (fast)' \
	  '  make referee-test    referee-cli TCP + shared-folder transport tests' \
	  '  make referee-selftest  in-process UMPIRE + Checkers two-client transcripts' \
	  '  make referee-check   game-core tests + referee tests + both selftests' \
	  '  make referee-demo    two real socket clients against one referee (GAME=)' \
	  '  make game-app        build the ARM appliance menu (Docker)' \
	  '  make game-app-check  scripted menu/game transcript on the wasm machine' \
	  '  make world-maker-check  World Maker data drift + reference oracle (WORLD_MAKER_REF=$(WORLD_MAKER_REF))' \
	  '  make gpu-protocol-test  GPU command protocol unit tests (fast)' \
	  '  make gpu-device-test    sibling ldlt-gpu-device + reference scene tests (fast)' \
	  '  make gpu-selftest       host-only 128x128 reference render + hash' \
	  '  make gpu-app         run the appliance and choose menu item 10 (GPU demo)' \
	  '  make gpu-check       build the appliance and assert the pinned GPU hash (Docker)' \
	  '  make gpu-check-negative  corrupt-stream control must fail loudly' \
	  '  make gpu-frame-check  browser wasm GPU framebuffer path + pinned hash' \
	  '  make spin-page-check  headless Chrome 3D workload selector + pinned hashes (local Chrome)' \
	  '  make web            build the wasm32 browser machine + site assets' \
	  '  make web-check      headless wasm machine + game appliance checks' \
	  '  make external        payloads + umpire + both demos' \
	  '  make clean-logs      remove generated eval/last_*.log artifacts'

all: check

check: arm9p-native-test game-core-test referee-check fast eval rust-boot-check rust-9p-check rust-eval cpu-gate world-maker-check gpu-check

# Local mirror of the CI `fast` job. Set CI_LOCAL_BOOT=1 to add `./eval.sh --boot`.
ci-local: fork-delta arm9p-native-test arm-run-check rust-boot-check rust-9p-check rust-eval game-core-test referee-check web-check world-maker-check \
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

fast:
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

# Differential micro-program traces: published ldlt-arm-core via arm-cli vs
# the JS CPU oracle. Writes eval/armcore_diff.json.
arm-core-diff:
	$(PYTHON) scripts/armcore_diff.py

# Loader skeleton (Sprint 4.5): validate the three boot blobs at their
# vexpress load addresses. Fast, Docker-free, part of `make ci-local`.
arm-run-check:
	cargo run --quiet --manifest-path rust/arm-run/Cargo.toml -- --check

# Native (std) HostFs backing the Rust virtio-9p device.
arm9p-native-test:
	cargo test --manifest-path rust/arm9p-native/Cargo.toml

# Boot the stock Linux image on the Rust CPU. Interactive; pass extra flags in
# RUST_BOOT_ARGS (e.g. RUST_BOOT_ARGS="--max-steps 2000000 --trace-pc 100000").
RUST_BOOT_ARGS ?=
# Interactive boots are unlimited by default. The guest keeps executing its
# idle loop while the shell sits still, so a finite instruction cap would
# eventually kick an interactive session out. Pass RUST_BOOT_ARGS="--max-steps N"
# to impose one.
RUST_BOOT_MAX_STEPS ?= 0
rust-boot:
	cargo run --release --quiet --manifest-path rust/arm-run/Cargo.toml -- \
	    --boot --max-steps $(RUST_BOOT_MAX_STEPS) $(RUST_BOOT_ARGS)

# Scripted P0 gate: boot to `~ #` on the Rust CPU and echo a marker.
rust-boot-check:
	$(PYTHON) scripts/rust_boot_check.py --timeout $${RUST_BOOT_TIMEOUT:-240}

# Linux 3.19.8: last 3.x kernel, built in a pinned Debian buster container.
# The DTB is the custom arm-rs vexpress tree with DT initrd handoff.
LINUX_319_DIR ?= build/linux-3.19
LINUX_319_IMAGE ?= $(LINUX_319_DIR)/Image-3.19.8
LINUX_319_DTB ?= $(LINUX_319_DIR)/vexpress-armjs-3.19.dtb
LINUX_319_INITRAMFS ?= $(LINUX_319_DIR)/initramfs-3.19.8.cpio.gz
# The 3.19 initramfs always mounts the virtio-9P tag at /v9fs. Default the
# host side to ./share so `make linux-3.19-boot` works out of the box.
LINUX_319_SHARE ?= $(SHARE)
LINUX_319_9P_ARGS ?= --9p $(LINUX_319_SHARE)
LINUX_319_MAX_STEPS ?= 0

linux-3.19-build:
	./misc/linux-3.19/build.sh

linux-3.19-share:
	@if [ -n "$(LINUX_319_SHARE)" ]; then \
	    mkdir -p "$(LINUX_319_SHARE)"; \
	    chmod 0755 "$(LINUX_319_SHARE)"; \
	fi

linux-3.19-boot: linux-3.19-share
	cargo run --release --quiet --manifest-path rust/arm-run/Cargo.toml -- \
	    --boot --image $(LINUX_319_IMAGE) --dtb $(LINUX_319_DTB) \
	    --initramfs $(LINUX_319_INITRAMFS) --max-steps $(LINUX_319_MAX_STEPS) \
	    $(LINUX_319_9P_ARGS) $(RUST_BOOT_ARGS)

linux-3.19-check: linux-3.19-share
	$(PYTHON) scripts/rust_boot_check.py --timeout $${RUST_BOOT_TIMEOUT:-300} \
	    --image $(LINUX_319_IMAGE) --dtb $(LINUX_319_DTB) \
	    --initramfs $(LINUX_319_INITRAMFS) $(LINUX_319_9P_ARGS)

# Linux 4.19.325: LTS with the same vexpress board/boot protocol. The
# initramfs is the 3.19 BusyBox rootfs loaded at 16 MiB (a 4.19 Image is
# larger than 3.19's 6.3 MiB).
LINUX_419_DIR ?= build/linux-4.19
LINUX_419_IMAGE ?= $(LINUX_419_DIR)/Image-4.19.325
LINUX_419_DTB ?= $(LINUX_419_DIR)/vexpress-armjs-4.19.dtb
LINUX_419_INITRAMFS ?= $(LINUX_419_DIR)/initramfs-4.19.325.cpio.gz
LINUX_419_INITRAMFS_BASE ?= 0x01000000
LINUX_419_SHARE ?= $(SHARE)
LINUX_419_9P_ARGS ?= --9p $(LINUX_419_SHARE)
LINUX_419_MAX_STEPS ?= 0

linux-4.19-build:
	./misc/linux-4.19/build.sh

linux-4.19-share: linux-3.19-share

linux-4.19-boot: linux-4.19-share
	cargo run --release --quiet --manifest-path rust/arm-run/Cargo.toml -- \
	    --boot --image $(LINUX_419_IMAGE) --dtb $(LINUX_419_DTB) \
	    --initramfs $(LINUX_419_INITRAMFS) \
	    --initramfs-base $(LINUX_419_INITRAMFS_BASE) \
	    --max-steps $(LINUX_419_MAX_STEPS) $(LINUX_419_9P_ARGS) $(RUST_BOOT_ARGS)

linux-4.19-check: linux-4.19-share
	$(PYTHON) scripts/rust_boot_check.py --timeout $${RUST_BOOT_TIMEOUT:-300} \
	    --image $(LINUX_419_IMAGE) --dtb $(LINUX_419_DTB) \
	    --initramfs $(LINUX_419_INITRAMFS) \
	    --initramfs-base $(LINUX_419_INITRAMFS_BASE) $(LINUX_419_9P_ARGS)

# Browser demo: the same 3.19 image booted by the wasm32 machine, with the
# Lodolite terminal linked straight into the module's PL011. Artifacts are
# staged in web/linux/ so the local server and the Pages deploy are identical.
LINUX_WASM_WEB ?= web/linux
# Optional host share packed into web/linux/v9fs.bin for the browser.  Set
# LINUX_WASM_SHARE=empty to skip and keep the built-in DemoFs.
LINUX_WASM_SHARE ?= $(SHARE)
LINUX_WASM_ARTIFACT := rust/arm-linux-wasm/target/wasm32-unknown-unknown/release/arm_linux_wasm.wasm

linux-wasm:
	cargo build --manifest-path rust/arm-linux-wasm/Cargo.toml \
	    --release --target wasm32-unknown-unknown
	@mkdir -p $(LINUX_WASM_WEB)
	cp $(LINUX_WASM_ARTIFACT) $(LINUX_WASM_WEB)/linux-machine.wasm
	gzip -9 -n -c $(LINUX_319_IMAGE) > $(LINUX_WASM_WEB)/Image-3.19.8.gz
	cp $(LINUX_319_DTB) $(LINUX_319_INITRAMFS) $(LINUX_WASM_WEB)/
	@if [ -f "$(LINUX_419_IMAGE)" ]; then \
	    gzip -9 -n -c $(LINUX_419_IMAGE) > $(LINUX_WASM_WEB)/Image-4.19.325.gz; \
	    cp $(LINUX_419_DTB) $(LINUX_WASM_WEB)/vexpress-armjs-4.19.dtb; \
	    cp $(LINUX_419_INITRAMFS) $(LINUX_WASM_WEB)/initramfs-4.19.325.cpio.gz; \
	fi
	@if [ -d "$(LINUX_WASM_SHARE)" ]; then \
	    python3 scripts/pack-v9fs.py --dir "$(LINUX_WASM_SHARE)" \
	        --out "$(LINUX_WASM_WEB)/v9fs.bin"; \
	else \
	    rm -f "$(LINUX_WASM_WEB)/v9fs.bin"; \
	fi

linux-wasm-check: linux-wasm
	$(NODE) scripts/linux-wasm-check.mjs --dir $(LINUX_WASM_WEB)

linux-4.19-wasm-check: linux-wasm
	$(NODE) scripts/linux-wasm-check.mjs --dir $(LINUX_WASM_WEB) --kernel 4.19

linux-wasm-serve: linux-wasm
	python3 -m http.server $${LINUX_WASM_PORT:-8080} --directory web

# P1 gate: boot with a temporary host share, then read and write /v9fs.
rust-9p-check:
	$(PYTHON) scripts/rust_9p_check.py --timeout $${RUST_BOOT_TIMEOUT:-240}

# P1 full gate: the same guest suite the JS boot runs, on the Rust appliance.
rust-eval:
	$(PYTHON) scripts/rust_guest_eval.py --timeout $${RUST_EVAL_TIMEOUT:-300}

# Decode census: boot the real kernel/initramfs/dtb and histogram every
# decoded A32 mnemonic until the guest shell prompt. Docker-free; writes
# eval/instruction-census.json (override with CENSUS_OUT=).
instruction-census:
	HEADLESS_DETERMINISTIC_TIME=1 $(NODE) misc/instruction-census.js \
	    --max-insns $${HEADLESS_CENSUS_MAX_INSNS:-600000000} \
	    --out $${CENSUS_OUT:-eval/instruction-census.json} --quiet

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
game-core-test:
	cargo test --manifest-path rust/game-core/Cargo.toml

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

# World Maker reference gate. Requires the owner's Lokarta checkout because
# the generated tables and the rules oracle both read its data packs. CI has
# no ../lokarta; the workflow runs this only when the checkout is present and
# says so explicitly. Locally, a missing checkout is an error, not a skip.
world-maker-check:
	@if [ ! -f "$(WORLD_MAKER_REF)/data/scenes.json" ]; then \
	    echo "world-maker-check: reference checkout not found at $(WORLD_MAKER_REF)"; \
	    echo "  set WORLD_MAKER_REF=/path/to/lokarta"; \
	    exit 1; \
	fi
	@tmp=$$(mktemp "$${TMPDIR:-/tmp}/world-maker-data.XXXXXX"); \
	    trap 'rm -f "$$tmp"' EXIT; \
	    $(PYTHON) scripts/generate-world-maker.py "$(WORLD_MAKER_REF)" > "$$tmp"; \
	    if ! diff -u rust/game-core/src/world_maker_data.rs "$$tmp"; then \
	        echo "world-maker-check: generated data is stale; regenerate with:"; \
	        echo "  python3 scripts/generate-world-maker.py $(WORLD_MAKER_REF) > rust/game-core/src/world_maker_data.rs"; \
	        exit 1; \
	    fi
	$(PYTHON) scripts/world-maker-oracle.py "$(WORLD_MAKER_REF)"

# GPU appliance (B28): syscall 400 + published ldlt-gles device.
# The protocol and device now live in standalone crates. Point these at the
# sibling checkouts (override GPU_PROTOCOL_DIR / GPU_DEVICE_DIR if needed).
GPU_PROTOCOL_DIR ?= ../ldlt-gpu-protocol
GPU_DEVICE_DIR ?= ../ldlt-gpu-device

gpu-protocol-test:
	@test -f "$(GPU_PROTOCOL_DIR)/Cargo.toml" || { \
	    echo "gpu-protocol-test: missing $(GPU_PROTOCOL_DIR); set GPU_PROTOCOL_DIR to the ldlt-gpu-protocol checkout" >&2; \
	    exit 1; \
	}
	cargo test --manifest-path "$(GPU_PROTOCOL_DIR)/Cargo.toml"

gpu-device-test:
	@test -f "$(GPU_DEVICE_DIR)/Cargo.toml" || { \
	    echo "gpu-device-test: missing $(GPU_DEVICE_DIR); set GPU_DEVICE_DIR to the ldlt-gpu-device checkout" >&2; \
	    exit 1; \
	}
	cargo test --manifest-path "$(GPU_DEVICE_DIR)/Cargo.toml"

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

# Browser GPU path (B28d): syscall 400 serviced by the wasm machine.
gpu-frame-check: web
	node scripts/arm-gpu-frame-check.mjs \
	    --wasm web/arm-machine.wasm --elf web/game-appliance.elf

# Headless Chrome smoke check for the 3D workload selector. Local only (Chrome).
SPIN_PAGE_SHOT ?= $(or $(TMPDIR),/tmp)/arm-rs-spin-page.png
spin-page-check: web
	node scripts/spin-page-check.mjs --out $(SPIN_PAGE_SHOT)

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
	node scripts/arm-gpu-frame-check.mjs \
	    --wasm web/arm-machine.wasm --elf web/game-appliance.elf

clean-logs:
	rm -f eval/last_boot.log eval/last_failure.md eval/last_coverage.json \
	      eval/last_timer_probe.log eval/last_ki8.log \
	      eval/payloads/last_diff.json eval/armcore_diff.json
