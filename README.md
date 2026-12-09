[![livive](docs/assets/livive-banner.png)](https://www.livive.net/)

# arm-rs-livive-net

**An ARMv7-A Versatile Express emulator, a Rust `no_std` CPU port, and a deterministic UMPIRE / game appliance.**

[![arm-rs-livive-net demo](docs/assets/demos/latest/demo.gif)](https://arm-rs.livive.net/)

This repository is a fork of [ozaki-r/arm-js](https://github.com/ozaki-r/arm-js), adding a headless Node terminal harness, a Rust `no_std` 9P engine (`rust/arm9p`), a Rust `no_std` ARMv7-A CPU core (`rust/arm-core`) compiled to `wasm32`, a two-player referee/game appliance, a deterministic GPU hypercall backed by a vendored lodolite GLES device, and an automated evaluation & differential-testing suite.

## Quick Start

```sh
make help                    # list targets
make ci-local                # fork-delta + fast eval (no Docker)
make check                   # fast + boot + 5-payload CPU gate (needs Docker)
make umpire-core             # play UMPIRE bare-metal on the Rust CPU
make gpu-app                 # ARM appliance menu -> item 10 renders the GPU demo
make gpu-check               # build the appliance and pin the 128x128 frame hash
node misc/headless.js        # boot Linux 3.10.29 headlessly
```

## Documentation

- [Documentation Index](docs/README.md) — architecture, decisions, journal, and research notes
- [Project Status](docs/status.md) — current readiness, blockers, and test state
- [Handoff Notes](HANDOFF.md) — detailed context and next steps

-----

[![Mapped by AI-Atlas](https://getaiatlas.com/api/badge/jpeckenpaugh/arm-rs-livive-net)](https://getaiatlas.com/projects/jpeckenpaugh/arm-rs-livive-net)
