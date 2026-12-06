# Toolchain + QEMU oracle for the B10 ARM payload corpus.
#
# Debian trixie (python:3.12-slim) ships:
#   gcc-arm-linux-gnueabi      14.2.0
#   qemu-user (qemu-arm)       10.0.13
#
# Build (also done by eval/payloads/build.sh):
#   docker build -t armjs-payload-builder:py312 eval/payloads
#
# The image only carries the toolchain; sources are bind-mounted at run time,
# so editing a payload does not rebuild the image (apt layer stays cached).

FROM python:3.12-slim

ENV DEBIAN_FRONTEND=noninteractive \
    LANG=C.UTF-8

RUN apt-get update \
 && apt-get install -y --no-install-recommends \
        gcc-arm-linux-gnueabi \
        libc6-dev-armel-cross \
        qemu-user \
        file \
        make \
        ca-certificates \
 && rm -rf /var/lib/apt/lists/*

# Record the exact tool versions in the image so reports can cite them.
RUN arm-linux-gnueabi-gcc --version | head -n 1 > /etc/armjs-toolchain.txt \
 && qemu-arm --version | head -n 1 >> /etc/armjs-toolchain.txt \
 && cat /etc/armjs-toolchain.txt

WORKDIR /work
