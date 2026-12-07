#!/bin/sh
# Build the freestanding ARM game appliance (game/mode menu + seven games).
#
#   sh misc/build-game-app.sh
#
# Produces:
#   rust/game-guest/target/game-appliance.arm   ELF32 ARM executable
#   share/game-appliance                        (for ./run-9p.sh / arm-run)
#   web/game-appliance.elf                      (browser asset)
#
# Requires: host cargo + the armv7-unknown-linux-gnueabi target, and Docker
# with the cached payload toolchain image (armjs-payload-builder:py312).
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
IMAGE=${ARMJS_PAYLOAD_IMAGE:-armjs-payload-builder:py312}
TARGET=armv7-unknown-linux-gnueabi
LIB_REL="rust/game-guest/target/$TARGET/release/libgame_guest.a"
OUT_REL="rust/game-guest/target/game-appliance.arm"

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

# `-C target-feature=-v6`: the Rust A32 core implements UXTB/UXTH but not the
# ARMv6 extend-and-add form (UXTAB) that LLVM forms for u16 range checks. The
# guest is otherwise plain ARMv7.
RUSTFLAGS="-C force-unwind-tables=no -C target-feature=-v6" \
    cargo build --release --target "$TARGET" \
        --manifest-path "$ROOT/rust/game-guest/Cargo.toml"

if [ ! -f "$ROOT/$LIB_REL" ]; then
    echo "missing $LIB_REL" >&2
    exit 1
fi

echo "==> link freestanding ARM appliance"
mkdir -p "$ROOT/rust/game-guest/target" "$ROOT/share" "$ROOT/web"

docker run --rm \
    -v "$ROOT":/w \
    -w /w \
    "$IMAGE" \
    arm-linux-gnueabi-gcc \
    -O2 -static -nostdlib -ffreestanding -fno-builtin -fno-stack-protector \
    -march=armv7-a -mfloat-abi=soft \
    -Wl,-e,_start -Wl,--build-id=none \
    -o "/w/$OUT_REL" \
    misc/game-app.c \
    "$LIB_REL" \
    -lgcc

OUT="$ROOT/$OUT_REL"
if command -v file >/dev/null 2>&1; then
    file "$OUT"
fi

cp "$OUT" "$ROOT/share/game-appliance"
chmod +x "$ROOT/share/game-appliance"
cp "$OUT" "$ROOT/web/game-appliance.elf"

echo "==> $OUT"
echo "==> $ROOT/share/game-appliance"
echo "==> $ROOT/web/game-appliance.elf"
