# Architecture Decision Records

Short records of choices that are expensive to reverse. Format: Context /
Decision / Alternatives / Consequences.

| ADR | Title | Status |
|---|---|---|
| [0001](0001-headless-node-harness.md) | Headless Node harness instead of headless Chrome | accepted |
| [0002](0002-rust-9p-engine.md) | Rust `no_std` 9P engine with synchronous HostFs | accepted |
| [0003](0003-wasm-node-hostfs.md) | wasm C ABI + JS HostFs for integration | accepted |
| [0004](0004-unittest-eval.md) | stdlib `unittest` for the eval suite | accepted |
| [0005](0005-virtio-scatter-replies.md) | Scatter/gather replies in Virtio9P | accepted |
| [0006](0006-virtio-descriptor-chains.md) | Traverse virtio descriptor chains for 9P | accepted |
| [0007](0007-guest-time-model.md) | Free-running SP804 + deterministic time mode | accepted |
| [0008](0008-cpu-differential-corpus.md) | qemu-arm differential payload corpus as CPU gate | accepted |
| [0009](0009-reproducible-gate.md) | CI, pinned toolchains, image digest, and fork-delta inventory | accepted |
| [0010](0010-determinism-envelope.md) | Determinism as a measured envelope with a leak control | accepted |
| [0011](0011-cpu-gate-and-mutation.md) | CPU corpus in the green gate plus mutation negative control | accepted |
| [0012](0012-arm-core-skeleton.md) | `arm-core` `no_std` skeleton and JS micro-oracle differential | accepted |
| [0013](0013-arm-run-loader.md) | `arm-run` boot loader seam before CPU/devices | accepted |
| [0014](0014-baremetal-umpire.md) | Bare-metal UMPIRE on `arm-core` via ELF loader + syscall shim | accepted |
| [0015](0015-gpu-hypercall.md) | GPU hypercall (`syscall 400`) with a vendored deterministic GLES device | proposed |
