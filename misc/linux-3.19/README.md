# Linux 3.19.8 for the arm-rs Rust ARM machine

3.19.8 is the last 3.x kernel. It is a low-risk step between the stock
3.10.29 image and a 4.x kernel:

- it still has `OABI_COMPAT` + `FPE_NWFPE` for the existing FPA initramfs,
- `ARCH_VEXPRESS` selects `ARM_TIMER_SP804` (no arch-timer model needed),
- the generic ARMv7 processor entry matches the synthetic `MIDR`,
- the 3.19 VExpress DT still fits the custom `misc/vexpress-armjs.dts` shape.

The terminal result on the Rust CPU is:

```text
Unpacking initramfs...
...
Freeing unused kernel memory: 188K (c05b9000 - c05e8000)
Mounting procfs
Mounting v9fs at /v9fs
9pnet_virtio: no channels available
mount: mounting armjs on /v9fs failed: No such file or directory
~ #
```

## Build

```sh
make linux-3.19-build
```

This runs `misc/linux-3.19/build.sh`, which builds and runs a pinned
Debian stretch (GCC 6.3, amd64 host) container. Outputs:

```text
build/linux-3.19/Image-3.19.8
build/linux-3.19/vexpress-armjs-3.19.dtb
build/linux-3.19/vexpress-armjs-3.19.dts   (generated from the .dts.in)
build/linux-3.19/initramfs-3.19.8.cpio.gz
build/linux-3.19/config-3.19.8
build/linux-3.19/build-info.txt
```

## Boot

```sh
make linux-3.19-boot
make linux-3.19-check
```

The boot reuses the stock initramfs, repacked as gzip. 3.19's LZO initrd path
rejects the stock lzop file (`Initramfs unpacking failed: file corrupted`);
the same cpio stream as gzip unpacks cleanly.

The initramfs also mounts the virtio-9P share at **`/v9fs`**. The make target
creates and chmods `./share` automatically and exports it:

```sh
make linux-3.19-boot
# guest:
ls /v9fs
```

Put files in `./share` to see them in the guest. Override the host directory
with `LINUX_319_SHARE=/path` or pass an explicit `--9p` in
`RUST_BOOT_ARGS`.

Interactive boots are unlimited by default (`--max-steps 0`). The Linux idle
loop keeps retiring instructions while the shell sits still, so a fixed
instruction cap would eventually stop an otherwise healthy session. Pass
`RUST_BOOT_ARGS="--max-steps N"` or set `LINUX_319_MAX_STEPS=N` to impose one.

3.19's 9P client defaults to 9P2000.L. The emulated `ldlt-arm9p` server speaks
9P2000.u, so the build patches the initramfs mount line to
`trans=virtio,version=9p2000.u`. Without a share the DTB node still exists but
the machine provides a silent stub, which is why a shareless boot reports
`Wrong magic value 0x00000000` and `9pnet_virtio: no channels available`.

The DTB hands the initramfs over with `/chosen/linux,initrd-start` and
`linux,initrd-end`. The end address is generated from the actual gzip size by
the build script; do not hand-edit it.

## Config choices

Starting from `vexpress_defconfig`, the builder changes:

| Setting | Value | Why |
|---|---|---|
| `SMP`, `NR_CPUS` | off, 1 | single core; no SCU/TWD/PSCI |
| `VMSPLIT_2G` → `VMSPLIT_3G` | 3G | `arm-core` implements `TTBCR.N=0` only |
| `VFP`, `NEON` | off | no VFP/NEON hardware |
| `OABI_COMPAT`, `FPE_NWFPE` | on | existing FPA/OABI userspace |
| `KUSER_HELPERS` | on | old userspace expects the vector page |
| `CPU_IDLE` | off | `WFI`/`WFE` are not decoded |
| `ARM_ARCH_TIMER` | off | custom DTB has SP804 only |
| `THUMB2_KERNEL`, `ARM_LPAE` | off | ARM state, short descriptors |
| `CC_STACKPROTECTOR` | off | deterministic boot |

## Required CPU-core fixes

These are in the local `ldlt-arm-core` checkout and are picked up through the
`[patch.crates-io]` entry in `rust/arm-run/Cargo.toml`:

1. **CP15 identification registers.** 3.19 reads `ID_ISAR3` (and can read the
   rest of `ID_PFR1`, `ID_DFR0`, `ID_AFR0`, `ID_MMFR2/3`, `ID_ISAR1–5`).
   The core previously trapped them as undefined instructions.
2. **DSB/DMB/ISB option nibble.** 3.19 uses `dsb ishst` (`0xf57ff04a`), not
   only the option-`0xf` encoding the decoder accepted.
3. **CP14 debug probe.** `get_debug_arch()` reads the debug coprocessor.
   `arm-run` now treats CP14 as a zero-valued, write-ignoring debug unit
   instead of vectoring it as an undefined instruction.

## Loader additions

`arm-run --boot` accepts explicit boot blobs:

```text
--image FILE
--dtb FILE
--initramfs FILE
--initramfs-base ADDR
```

The stock 3.10 boot still uses the canonical names under `--root`.

## Notes

- The raw `Image` is 6.34 MB, loaded at `0x8000`. It ends below the initramfs
  at `0x0080_0000`.
- The DTB is compiled with the container's `dtc`, not `make dtbs`, so it can
  stay outside the kernel tree.
- The container is `linux/amd64` because Debian's armel cross packages are
  amd64-host packages.
