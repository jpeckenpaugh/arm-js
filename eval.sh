#!/usr/bin/env bash
#
# Run the arm-js eval suite.
#
#   ./eval.sh                        # fast protocol checks + one boot/guest eval session
#   ./eval.sh --fast                 # skip the boot, run cargo + wasm 9P checks only
#   ./eval.sh --boot                 # boot/guest suite only (skip cargo/node checks)
#   ./eval.sh --json PATH            # full run, write a machine-readable JSON report
#   ./eval.sh --fast --json PATH     # fast checks only, JSON report
#   ./eval.sh --boot --json PATH     # boot suite only, JSON report
#   ./eval.sh --timeout SECONDS      # boot/script timeout for this run
#
# Environment:
#   ARMJS_BOOT_TIMEOUT=180     seconds to wait for the guest prompt
#   ARMJS_SCRIPT_TIMEOUT=240   seconds to wait for the guest eval script
#   ARMJS_KEEP_SHARE=1         keep the temporary 9P share for inspection
#
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WASM="$ROOT/rust/arm9p-wasm/target/wasm32-unknown-unknown/release/arm9p_wasm.wasm"

FAST_ONLY=0
BOOT_ONLY=0
JSON_PATH=""
TIMEOUT=""

usage() {
    cat >&2 <<'EOF'
Run the arm-js eval suite.

  ./eval.sh                        # fast protocol checks + one boot/guest eval session
  ./eval.sh --fast                 # skip the boot, run cargo + wasm 9P checks only
  ./eval.sh --boot                 # boot/guest suite only (skip cargo/node checks)
  ./eval.sh --json PATH            # full run, write a machine-readable JSON report
  ./eval.sh --fast --json PATH     # fast checks only, JSON report
  ./eval.sh --boot --json PATH     # boot suite only, JSON report
  ./eval.sh --timeout SECONDS      # boot/script timeout for this run

Environment:
  ARMJS_BOOT_TIMEOUT=180     seconds to wait for the guest prompt
  ARMJS_SCRIPT_TIMEOUT=240   seconds to wait for the guest eval script
  ARMJS_KEEP_SHARE=1         keep the temporary 9P share for inspection
EOF
}

while (( $# )); do
    case "$1" in
        --fast) FAST_ONLY=1; shift ;;
        --boot) BOOT_ONLY=1; shift ;;
        --json)
            [[ $# -ge 2 ]] || { echo "[eval] --json needs a path" >&2; exit 2; }
            JSON_PATH="$2"; shift 2 ;;
        --timeout)
            [[ $# -ge 2 ]] || { echo "[eval] --timeout needs seconds" >&2; exit 2; }
            TIMEOUT="$2"; shift 2 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "[eval] unknown argument: $1" >&2; usage >&2; exit 2 ;;
    esac
done

if (( FAST_ONLY && BOOT_ONLY )); then
    echo "[eval] --fast and --boot are mutually exclusive" >&2
    exit 2
fi

if [[ -n "$TIMEOUT" ]]; then
    export ARMJS_BOOT_TIMEOUT="$TIMEOUT"
    export ARMJS_SCRIPT_TIMEOUT="$TIMEOUT"
fi

if [[ ! -f "$WASM" ]]; then
    echo "[eval] building arm9p wasm..." >&2
    cargo build --manifest-path "$ROOT/rust/arm9p-wasm/Cargo.toml" \
        --release --target wasm32-unknown-unknown
fi

MODE="all"
if (( FAST_ONLY )); then MODE="fast"; fi
if (( BOOT_ONLY )); then MODE="boot"; fi

if [[ -n "$JSON_PATH" ]]; then
    echo "[eval] mode $MODE; JSON report -> $JSON_PATH" >&2
    cd "$ROOT"
    RUNNER_ARGS=(--mode "$MODE" --json "$JSON_PATH")
    if [[ -n "$TIMEOUT" ]]; then
        RUNNER_ARGS+=(--timeout "$TIMEOUT")
    fi
    exec python3 "$ROOT/eval/runner.py" "${RUNNER_ARGS[@]}"
fi

if (( FAST_ONLY )); then
    echo "[eval] rust protocol tests" >&2
    cargo test --manifest-path "$ROOT/rust/arm9p/Cargo.toml"
    echo "[eval] wasm 9P bridge selftest" >&2
    node "$ROOT/misc/rust9p-selftest.js"
    echo "[eval] virtio used-ring wrap test" >&2
    node "$ROOT/misc/virtio-usedring-test.js"
    echo "[eval] fast checks passed" >&2
    exit 0
fi

if (( BOOT_ONLY )); then
    echo "[eval] booting guest eval suite only (typically 60-90s)..." >&2
    cd "$ROOT"
    exec python3 -m unittest discover -s "$ROOT/eval" -p 'test_*.py' -v
fi

echo "[eval] rust protocol tests" >&2
cargo test --manifest-path "$ROOT/rust/arm9p/Cargo.toml"

echo "[eval] wasm 9P bridge selftest" >&2
node "$ROOT/misc/rust9p-selftest.js"

echo "[eval] virtio used-ring wrap test" >&2
node "$ROOT/misc/virtio-usedring-test.js"

echo "[eval] booting guest eval suite (typically 60-90s)..." >&2
cd "$ROOT"
exec python3 -m unittest discover -s "$ROOT/eval" -p 'test_*.py' -v
