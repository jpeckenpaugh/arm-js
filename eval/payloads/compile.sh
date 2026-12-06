#!/bin/sh
# In-container compile step for the B10 payload corpus.
# Invoked by eval/payloads/build.sh; assumes /work is this directory and the
# arm-linux-gnueabi toolchain is installed (see Dockerfile).
set -eu

CC=${CC:-arm-linux-gnueabi-gcc}
# -static + -nostdlib: freestanding, no glibc startup (see payload.h).
CFLAGS="-O2 -static -nostdlib -ffreestanding -fno-builtin \
        -fno-unwind-tables -fno-asynchronous-unwind-tables \
        -Wall -Wextra -Wno-unused-parameter"
LDFLAGS="-static -nostdlib -Wl,-z,max-page-size=4096 -lgcc"

mkdir -p build
rm -f build/*.bin

{
    printf 'cc: '
    "$CC" --version | head -n 1
    printf 'qemu: '
    qemu-arm --version | head -n 1
} > build/toolchain.txt

for src in src/*.c; do
    name=$(basename "$src" .c)
    echo "  CC  $name"
    extra=""
    # MOVW/MOVT need an ARMv7 assembler; the guest CPU is ARMv7.
    [ "$name" = "15-movt" ] && extra="-march=armv7-a"
    # shellcheck disable=SC2086
    "$CC" $CFLAGS $extra "$src" -o "build/$name.bin" $LDFLAGS
done

# Record binary sizes and hashes so a report can prove which artifacts ran.
{
    echo "name size sha256"
    for bin in build/*.bin; do
        name=$(basename "$bin" .bin)
        size=$(wc -c < "$bin" | tr -d ' ')
        sha=$(sha256sum "$bin" | cut -d' ' -f1)
        echo "$name $size $sha"
    done
} > build/artifacts.txt

echo "built $(ls build/*.bin | wc -l | tr -d ' ') payloads:"
cat build/toolchain.txt
