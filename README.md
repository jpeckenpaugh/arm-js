Arm-js
======

Arm-js is an ARM emulator written in Javascript. It emulates ARMv7-A
and some peripherals of Versatile Express. It can boot Linux 3.10.29
and run busybox processes.

Emulator Features
---

* Suspend/resume (Chrome only)
  * You can restore emulator states at any time
* Persistent storage (Chrome only)
  * Guest can access part of browser [filesystem](http://www.w3.org/TR/file-system-api/) via virtio-9p
* Many debugging functions

Tested Browsers
---

* Chrome 33 beta (recommended)
* Firefox 27

Get Started
---

1. Download the source code
   1. git clone git://github.com/ozaki-r/arm-js.git
   2. cd arm-js/
   2. git submodule init
   3. git submodule update
2. Execute ruby misc/simple-http-server.rb on terminal
3. Access http://localhost:8080/arm-js.html
4. Push Boot button at the top-left corner to start the emulator

Further Information
---

See the [wiki](https://github.com/ozaki-r/arm-js/wiki).

Local development (headless + Rust port)
---

This checkout also contains local work that is not part of the upstream
project: a headless Node terminal harness, a Rust `no_std` 9P engine compiled
to wasm, a host-directory share mounted at `/v9fs`, and an automated eval
suite.

- Start here for agents: [`AGENTS.md`](AGENTS.md)
- Durable docs: [`docs/README.md`](docs/README.md)
- Boot with `./share` exported to the guest: `./run-9p.sh`
- Run tests: `./eval.sh` (or `./eval.sh --fast`)
