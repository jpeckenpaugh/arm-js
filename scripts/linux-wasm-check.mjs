#!/usr/bin/env node
// Headless gate for the wasm32 Linux boot: load the three blobs, drive the
// machine until the BusyBox prompt, then run a couple of commands.  If
// DIR/v9fs.bin exists it is loaded as the read-only /v9fs share; otherwise
// the built-in DemoFs (README + hello.txt) is used.
//
//   node scripts/linux-wasm-check.mjs [--dir build/linux-wasm]
//
// Exits 0 only if the guest reaches `~ #` and answers `busybox` and shell
// arithmetic correctly.

import { existsSync, readFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const DEFAULTS = {
  dir: resolve(ROOT, "web/linux"),
  kernel: "3.19",
  chunks: 240,
  chunk: 500_000,
};

// Kernel asset sets. `base` is the initramfs load address (hex) the wasm
// module must be told about before `linux_load`.
const KERNELS = {
  "3.19": {
    label: "3.19.8",
    base: "0x00800000",
    assets: [
      { file: "vexpress-armjs-3.19.dtb", kind: 0, label: "dtb" },
      { file: "Image-3.19.8.gz", kind: 1, label: "kernel", gunzip: true },
      { file: "initramfs-3.19.8.cpio.gz", kind: 2, label: "initramfs" },
    ],
  },
  "4.19": {
    label: "4.19.325",
    base: "0x01000000",
    assets: [
      { file: "vexpress-armjs-4.19.dtb", kind: 0, label: "dtb" },
      { file: "Image-4.19.325.gz", kind: 1, label: "kernel", gunzip: true },
      { file: "initramfs-4.19.325.cpio.gz", kind: 2, label: "initramfs" },
    ],
  },
};

function parseArgs(argv) {
  const opts = { ...DEFAULTS };
  for (let i = 0; i < argv.length; i += 1) {
    switch (argv[i]) {
      case "--dir":
        opts.dir = resolve(argv[++i]);
        break;
      case "--kernel":
        opts.kernel = argv[++i];
        break;
      case "--chunks":
        opts.chunks = Number(argv[++i]);
        break;
      case "--chunk":
        opts.chunk = Number(argv[++i]);
        break;
      case "-h":
      case "--help":
        console.log("usage: node scripts/linux-wasm-check.mjs [--dir DIR] [--kernel 3.19|4.19]");
        process.exit(0);
        break;
      default:
        console.error(`unknown argument: ${argv[i]}`);
        process.exit(2);
    }
  }
  if (!KERNELS[opts.kernel]) {
    console.error(`unknown kernel: ${opts.kernel} (expected 3.19 or 4.19)`);
    process.exit(2);
  }
  return opts;
}

const decoder = new TextDecoder("utf-8", { fatal: false });

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const kernel = KERNELS[opts.kernel];
  const off = (name) => resolve(opts.dir, name);

  console.log(`kernel: Linux ${kernel.label} (initramfs base ${kernel.base})`);

  const wasmBytes = readFileSync(off("linux-machine.wasm"));
  const { instance } = await WebAssembly.instantiate(wasmBytes, {});
  const w = instance.exports;

  if (typeof w.linux_set_initramfs_base === "function") {
    const rc = w.linux_set_initramfs_base(Number(kernel.base));
    if (rc !== 0) throw new Error(`linux_set_initramfs_base(${kernel.base}) returned ${rc}`);
  } else if (kernel.base !== "0x00800000") {
    throw new Error("wasm module has no linux_set_initramfs_base export");
  }

  const mem = () => new Uint8Array(w.memory.buffer);
  const screen = () => {
    const n = w.term_text(w.scratch_cap());
    return decoder.decode(new Uint8Array(w.memory.buffer, w.scratch_ptr(), n));
  };
  const send = (text) => {
    const bytes = new TextEncoder().encode(text);
    if (bytes.length > w.scratch_cap()) throw new Error("input too long");
    new Uint8Array(w.memory.buffer, w.scratch_ptr(), bytes.length).set(bytes);
    w.term_input(bytes.length);
  };

  for (const asset of kernel.assets) {
    let bytes = readFileSync(off(asset.file));
    if (asset.gunzip) bytes = gunzipSync(bytes);
    if (bytes.length > w.linux_asset_cap()) {
      throw new Error(`${asset.label} does not fit the staging buffer`);
    }
    mem().set(bytes, w.linux_asset_ptr());
    const rc = w.linux_load(asset.kind, bytes.length);
    if (rc !== 0) throw new Error(`${asset.label}: linux_load returned ${rc}`);
  }

  let shareLoaded = false;
  const sharePath = off("v9fs.bin");
  if (existsSync(sharePath) && typeof w.linux_share_cap === "function") {
    const bytes = readFileSync(sharePath);
    if (bytes.length > w.linux_share_cap()) {
      throw new Error(`v9fs.bin is ${bytes.length} bytes (cap ${w.linux_share_cap()})`);
    }
    mem().set(bytes, w.linux_share_ptr());
    const rc = w.linux_share_load(bytes.length);
    if (rc !== 0) throw new Error(`linux_share_load returned ${rc}`);
    shareLoaded = true;
    console.log(`v9fs: loaded ${bytes.length} bytes from ${sharePath}`);
  }

  if (w.linux_boot() !== 0) throw new Error("linux_boot failed");

  const started = Date.now();
  let text = "";
  let chunks = 0;
  let sawPrompt = false;
  for (; chunks < opts.chunks; chunks += 1) {
    const status = w.linux_run(opts.chunk);
    if (status === 3) {
      throw new Error(`guest fault ${w.linux_fault()} at pc 0x${w.linux_pc().toString(16)}`);
    }
    if (chunks % 2 === 0) {
      text = screen();
      if (text.includes("~ #")) {
        sawPrompt = true;
        break;
      }
    }
  }
  // One more slice so the auto-`stty echo` injection lands.
  w.linux_run(opts.chunk);
  text = screen();

  const bootMs = Date.now() - started;
  const steps = w.linux_steps();
  const mips = steps / 1e6 / (bootMs / 1000);

  if (!sawPrompt) {
    console.error("did not reach the shell prompt. last screen:\n" + text);
    process.exit(1);
  }
  console.log(
    `reached shell: ${(steps / 1e6).toFixed(1)}M steps in ${(bootMs / 1000).toFixed(1)}s ` +
      `(${mips.toFixed(1)}M steps/s)`,
  );

  const expectations = [
    { input: "busybox 2>&1 | head -n 1\r", want: /BusyBox v1\.38\.0/ },
    { input: "echo MATH=$((2+3*4))\r", want: /MATH=14/ },
    ...(shareLoaded
      ? [
          { input: "ls /v9fs\r", want: /mcroot/ },
          { input: "ls /v9fs/mcroot/usr/bin/mc\r", want: /usr\/bin\/mc/ },
        ]
      : [
          { input: "ls /v9fs\r", want: /hello\.txt/ },
          { input: "cat /v9fs/hello.txt\r", want: /Hello from the wasm32 host share!/ },
        ]),
    { input: "echo RUST_WASM_OK\r", want: /RUST_WASM_OK/ },
  ];

  for (const check of expectations) {
    send(check.input);
    for (let i = 0; i < 8; i += 1) w.linux_run(opts.chunk);
    text = screen();
    if (!check.want.test(text)) {
      console.error(`missing ${check.want} after ${JSON.stringify(check.input)}\n` + text);
      process.exit(1);
    }
    console.log(`ok: ${check.want}`);
  }

  // With guest echo back on, the typed line should be visible too.
  if (!/echo RUST_WASM_OK/.test(text)) {
    console.error("guest echo did not come back:\n" + text);
    process.exit(1);
  }
  console.log("ok: guest tty echo is on");

  console.log("--- screen ---");
  console.log(text.trimEnd());
}

main().catch((error) => {
  console.error(error.stack || String(error));
  process.exit(1);
});
