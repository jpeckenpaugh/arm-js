#!/bin/sh
# Build (or rebuild) the B10/B11 ARM payload corpus.
#
#   eval/payloads/build.sh            # build image (cached) + cross-compile
#   ARMJS_PAYLOAD_IMAGE=tag build.sh  # use a different image tag
#
# The Docker image only holds apt-installed toolchain packages; payload sources
# are bind-mounted, so changing a .c file does not rebuild the image (apt layer
# stays in Docker's cache).
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
IMAGE=${ARMJS_PAYLOAD_IMAGE:-armjs-payload-builder:py312}

echo "==> docker build $IMAGE"
docker build -t "$IMAGE" "$HERE"

echo "==> cross-compile payloads (-O2 -static -nostdlib, libgcc for division)"
docker run --rm \
    --user "$(id -u):$(id -g)" \
    -v "$HERE":/work \
    -w /work \
    "$IMAGE" sh ./compile.sh

echo "==> done: $HERE/build"
