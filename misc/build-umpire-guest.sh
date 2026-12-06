#!/bin/sh
# Build the freestanding ARM UMPIRE guest client.
#
#   misc/build-umpire-guest.sh
#
# Produces:
#   rust/umpire-guest/target/umpire-guest.arm
#   share/umpire-guest                     (for ./run-9p.sh)
#
# Requires: host cargo + the armv7-unknown-linux-gnueabi target, and Docker
# with the cached B10 toolchain image (armjs-payload-builder:py312).
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
IMAGE=${ARMJS_PAYLOAD_IMAGE:-armjs-payload-builder:py312}
TARGET=armv7-unknown-linux-gnueabi
OUT="$ROOT/rust/umpire-guest/target/umpire-guest.arm"
LIB="$ROOT/rust/umpire-guest/target/$TARGET/release/libumpire_guest.a"

echo "==> rust staticlib ($TARGET)"
if ! rustup target list --installed 2>/dev/null | grep -qx "$TARGET"; then
    echo "installing rust target $TARGET"
    rustup target add "$TARGET"
fi
if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
    echo "missing Docker image $IMAGE" >&2
    echo "build it once with: sh eval/payloads/build.sh" >&2
    exit 1
fi
RUSTFLAGS="-C force-unwind-tables=no" \
cargo build --release --target "$TARGET" \
    --manifest-path "$ROOT/rust/umpire-guest/Cargo.toml"

if [ ! -f "$LIB" ]; then
    echo "missing $LIB" >&2
    exit 1
fi

echo "==> link freestanding ARM client"
mkdir -p "$(dirname "$OUT")"
docker run --rm \
    -v "$ROOT":/w \
    -w /w \
    "$IMAGE" \
    arm-linux-gnueabi-gcc \
    -O2 -static -nostdlib -ffreestanding -fno-builtin -fno-stack-protector \
    -march=armv7-a -mfloat-abi=soft \
    -Wl,-e,_start -Wl,--build-id=none \
    -o /w/rust/umpire-guest/target/umpire-guest.arm \
    misc/umpire-guest.c \
    rust/umpire-guest/target/$TARGET/release/libumpire_guest.a \
    -lgcc

if command -v file >/dev/null 2>&1; then
    file "$OUT"
fi

mkdir -p "$ROOT/share"
cp "$OUT" "$ROOT/share/umpire-guest"
echo "==> $OUT"
echo "==> $ROOT/share/umpire-guest"
