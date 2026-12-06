# 0001 — Headless Node harness instead of headless Chrome

**Status:** accepted (2026-12-05)

## Context

We needed to boot the stock arm-js image in a terminal and attach the guest
UART, as a baseline/oracle for a future Rust port. Options considered:

1. Headless Chrome/Puppeteer driving `arm-js.html`.
2. Node + jsdom + jQuery.
3. Node + tiny shims, loading the ES5 core into a `vm` context.

The emulator core is global-scope ES5 scripts. At boot it touches the browser
in only a few places: binary loading (`$.get`), display logging, the Chrome
FileSystem API, localStorage, and `setTimeout`.

## Decision

Use Node with `vm.runInThisContext` and shim only those edges. Do not modify
the emulator core.

## Consequences

- Zero changes to the CPU/MMU/devices; the harness is a trustworthy oracle.
- No browser download or DOM emulation.
- Browser-only features (save/restore, 9P host FS) are stubbed or disabled.
- The harness becomes the foundation for `--9p` and the eval suite.
