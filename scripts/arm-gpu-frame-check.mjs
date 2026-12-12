#!/usr/bin/env node
// Headless gate for the B28d browser GPU framebuffer path.
//
// Loads the wasm32 machine and the real ARM game appliance, selects menu item
// 10, runs until a frame is presented through syscall 400, and checks the
// exported framebuffer metadata plus the pinned 128x128 reference hash.
//
//   node scripts/arm-gpu-frame-check.mjs [--wasm PATH] [--elf PATH]
//
// This is the browser machine minus the DOM: no rendering or game rules live
// here. Exits 0 only on the exact expected frame.

import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const DEFAULTS = {
  wasm: resolve(ROOT, "web/arm-machine.wasm"),
  elf: resolve(ROOT, "web/game-appliance.elf"),
};

const WIDTH = 128;
const HEIGHT = 128;
const FB_BYTES = WIDTH * HEIGHT * 4;
const FRAME_HASH = 0x09bf7db223e17525n;

function parseArgs(argv) {
  const opts = { ...DEFAULTS };
  for (let i = 0; i < argv.length; i += 1) {
    switch (argv[i]) {
      case "--wasm":
        opts.wasm = resolve(argv[++i]);
        break;
      case "--elf":
        opts.elf = resolve(argv[++i]);
        break;
      case "-h":
      case "--help":
        console.log("usage: node scripts/arm-gpu-frame-check.mjs [--wasm F] [--elf F]");
        process.exit(0);
        break;
      default:
        throw new Error(`unknown argument: ${argv[i]}`);
    }
  }
  return opts;
}

function u8(memory, ptr, len) {
  return new Uint8Array(memory.buffer, ptr, len);
}

function fnv1a64(bytes) {
  let hash = 0xcbf29ce484222325n;
  for (const byte of bytes) {
    hash ^= BigInt(byte);
    hash = BigInt.asUintN(64, hash * 0x100000001b3n);
  }
  return hash;
}

function hex(value) {
  return `0x${value.toString(16).padStart(16, "0")}`;
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const { instance } = await WebAssembly.instantiate(readFileSync(opts.wasm), {});
  const e = instance.exports;
  const memory = e.memory;
  if (!memory) throw new Error("arm_wasm: missing exported memory");
  if (e.arm_abi_version() !== 1) {
    throw new Error(`arm_wasm: ABI ${e.arm_abi_version()}, expected 1`);
  }
  if (e.arm_gpu_available() !== 1) {
    throw new Error("arm_wasm: GPU device is not available");
  }

  const elf = readFileSync(opts.elf);
  if (elf.length > e.arm_elf_cap()) {
    throw new Error(`ELF ${elf.length}B exceeds staging ${e.arm_elf_cap()}B`);
  }
  u8(memory, e.arm_elf_ptr(), elf.length).set(elf);
  const loaded = e.arm_load(elf.length);
  if (loaded !== 0) throw new Error(`arm_load failed: ${loaded}`);

  const encoder = new TextEncoder();
  const decoder = new TextDecoder("utf-8", { fatal: false });
  const input = "10\n";
  let inputPos = 0;
  let output = "";

  const drain = () => {
    const len = e.arm_out_len();
    if (len) {
      output += decoder.decode(u8(memory, e.arm_out_ptr(), len));
      e.arm_out_clear();
    }
  };

  let presented = false;
  for (let guard = 0; guard < 1_000_000; guard += 1) {
    const status = e.arm_run(2_000_000);
    drain();
    if (e.arm_gpu_present_seq() > 0) presented = true;
    if (status === 0) continue;
    if (status === 4) continue;
    if (status === 1) {
      // Once presented, let the guest finish printing its preview/hash and
      // stop at the demo's "Press Enter" prompt instead of feeding it.
      if (presented || inputPos >= input.length) break;
      const nl = input.indexOf("\n", inputPos);
      const end = nl === -1 ? input.length : nl + 1;
      const chunk = encoder.encode(input.slice(inputPos, end));
      inputPos = end;
      u8(memory, e.arm_in_ptr(), chunk.length).set(chunk);
      const pushed = e.arm_in_push(chunk.length);
      if (pushed !== 0) throw new Error(`arm_in_push failed: ${pushed}`);
      continue;
    }
    if (status === 2) break;
    if (status === 3) {
      throw new Error(
        `guest fault ${e.arm_fault()} at pc 0x${e.arm_pc().toString(16)}`,
      );
    }
    throw new Error(`unknown status ${status}`);
  }

  if (!presented) {
    const clean = output.replace(/\x1b\[[0-9;]*m/g, "");
    throw new Error(`no GPU frame presented; guest output:\n${clean}`);
  }

  const seq = e.arm_gpu_present_seq();
  const ptr = e.arm_gpu_fb_ptr();
  const len = e.arm_gpu_fb_len();
  const width = e.arm_gpu_fb_width();
  const height = e.arm_gpu_fb_height();

  if (seq !== 1) throw new Error(`present sequence ${seq}, expected 1`);
  if (width !== WIDTH || height !== HEIGHT) {
    throw new Error(`frame ${width}x${height}, expected ${WIDTH}x${HEIGHT}`);
  }
  if (len !== FB_BYTES) {
    throw new Error(`framebuffer length ${len}, expected ${FB_BYTES}`);
  }
  if (ptr === 0 || ptr + len > memory.buffer.byteLength) {
    throw new Error(
      `framebuffer pointer 0x${ptr.toString(16)} + ${len}B outside wasm memory`,
    );
  }

  const fb = u8(memory, ptr, len);
  const hash = fnv1a64(fb);
  const exportedHash = e.arm_gpu_fnv1a64();
  if (hash !== FRAME_HASH) {
    throw new Error(`frame hash ${hex(hash)}, expected ${hex(FRAME_HASH)}`);
  }
  if (exportedHash !== hash) {
    throw new Error(
      `arm_gpu_fnv1a64 ${hex(exportedHash)}, framebuffer ${hex(hash)}`,
    );
  }

  if (!output.includes("GPU OK")) {
    throw new Error("guest did not report GPU OK");
  }

  process.stdout.write(
    `[gpu-frame] ${width}x${height} bytes=${len} ptr=0x${ptr.toString(16)} ` +
      `seq=${seq} hash=${hex(hash)}\n`,
  );
}

main().catch((error) => {
  console.error(`arm-gpu-frame-check: ${error.message}`);
  process.exit(1);
});
