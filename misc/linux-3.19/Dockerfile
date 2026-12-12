# Linux 3.19.8 builder for the arm-rs Rust ARM machine.
#
# 3.19 is the last 3.x kernel. It still has NWFPE/OABI compatibility for the
# existing FPA initramfs and predates the 4.x VEXPRESS/arch-timer changes, so it
# is the lowest-risk "newer kernel" hop before 4.20.
#
# Debian stretch ships GCC 6.3 with the armel cross toolchain. 3.19 needs a
# small compiler-gcc6.h compatibility shim, added by the build script.

FROM --platform=linux/amd64 debian:stretch-slim

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8

RUN set -eux; \
    printf '%s\n' \
        'deb http://archive.debian.org/debian stretch main' \
        'deb http://archive.debian.org/debian-security stretch/updates main' \
        > /etc/apt/sources.list; \
    apt-get -o Acquire::Check-Valid-Until=false update; \
    apt-get install -y --no-install-recommends \
        build-essential \
        gcc-arm-linux-gnueabi \
        libc6-dev-armel-cross \
        bc \
        bison \
        flex \
        libssl-dev \
        libelf-dev \
        lzop \
        cpio \
        device-tree-compiler \
        xz-utils \
        wget \
        ca-certificates \
        file \
        make; \
    rm -rf /var/lib/apt/lists/*

RUN arm-linux-gnueabi-gcc --version | head -n 1 > /etc/armjs-linux-toolchain.txt \
 && cat /etc/armjs-linux-toolchain.txt

WORKDIR /work
