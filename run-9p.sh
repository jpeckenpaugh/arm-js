#!/usr/bin/env bash
#
# Boot arm-js headless with a host directory exported to the guest as /v9fs.
#
#   ./run-9p.sh                 # exports ./share
#   ./run-9p.sh --share DIR     # exports DIR instead
#   ARMJS_SHARE=DIR ./run-9p.sh # same, via environment
#
# Extra arguments are passed through to misc/headless.js, e.g.:
#   ./run-9p.sh --image Image-3.10.29 --initrd initramfs.cpio.lzo
#
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SHARE="${ARMJS_SHARE:-$ROOT/share}"

if [[ "${1:-}" == "--share" ]]; then
    if [[ -z "${2:-}" ]]; then
        echo "usage: $0 [--share DIR] [headless options...]" >&2
        exit 2
    fi
    SHARE="$2"
    shift 2
fi

mkdir -p "$SHARE"
SHARE="$(cd "$SHARE" && pwd)"

WASM="$ROOT/rust/arm9p-wasm/target/wasm32-unknown-unknown/release/arm9p_wasm.wasm"
if [[ ! -f "$WASM" ]]; then
    echo "arm-js: building arm9p wasm..." >&2
    cargo build --manifest-path "$ROOT/rust/arm9p-wasm/Cargo.toml" \
        --release --target wasm32-unknown-unknown
fi

echo "arm-js: exporting $SHARE to the guest as /v9fs" >&2
echo "arm-js: at the guest prompt try: mount; ls -l /v9fs" >&2

exec node "$ROOT/misc/headless.js" --9p "$SHARE" "$@"
