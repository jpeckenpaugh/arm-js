#!/usr/bin/env node
// Headless check for the wasm32 machine: load the real UMPIRE ARM ELF, feed a
// scripted transcript, and print the guest stdout. This is the browser's
// hypervisor minus the DOM.
//
//   node scripts/arm-wasm-check.mjs [--wasm PATH] [--elf PATH] [--input TEXT]
//
// Exits 0 only if the guest ran to exit_group(0) and (for the default
// transcript) printed the five-round hash.

import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const DEFAULTS = {
  wasm: resolve(
    ROOT,
    "rust/arm-wasm/target/wasm32-unknown-unknown/release/arm_wasm.wasm",
  ),
  elf: resolve(ROOT, "share/umpire-play"),
  input: "n\nr\np\ns\nr\np\nq\n",
};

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
      case "--input":
        opts.input = argv[++i];
        break;
      case "-h":
      case "--help":
        console.log("usage: node scripts/arm-wasm-check.mjs [--wasm F] [--elf F] [--input S]");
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

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  const { instance } = await WebAssembly.instantiate(readFileSync(opts.wasm), {});
  const e = instance.exports;
  const memory = e.memory;
  if (!memory) throw new Error("arm_wasm: missing exported memory");
  if (e.arm_abi_version() !== 1) {
    throw new Error(`arm_wasm: ABI ${e.arm_abi_version()}, expected 1`);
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
  let inputPos = 0;
  let output = "";
  let steps = 0;

  const drain = () => {
    const len = e.arm_out_len();
    if (len) {
      output += decoder.decode(u8(memory, e.arm_out_ptr(), len));
      e.arm_out_clear();
    }
  };

  for (let guard = 0; guard < 1_000_000; guard += 1) {
    const status = e.arm_run(2_000_000);
    drain();
    if (status === 0) {
      steps += 2_000_000;
      continue;
    }
    if (status === 4) continue; // drained; retry the pending write
    if (status === 1) {
      if (inputPos >= opts.input.length) {
        e.arm_in_eof();
      } else {
        const nl = opts.input.indexOf("\n", inputPos);
        const end = nl === -1 ? opts.input.length : nl + 1;
        const chunk = encoder.encode(opts.input.slice(inputPos, end));
        inputPos = end;
        u8(memory, e.arm_in_ptr(), chunk.length).set(chunk);
        const pushed = e.arm_in_push(chunk.length);
        if (pushed !== 0) throw new Error(`arm_in_push failed: ${pushed}`);
      }
      continue;
    }
    if (status === 2) {
      const code = e.arm_exit_code();
      process.stdout.write(output);
      process.stderr.write(`\n[arm-wasm] exit ${code}, pc 0x${e.arm_pc().toString(16)}\n`);
      if (code !== 0) process.exit(1);
      if (!output.includes("FINAL score 1-2-2  hash 0x48f2082f6ae60e09")) {
        process.stderr.write("[arm-wasm] expected five-round hash missing\n");
        process.exit(1);
      }
      return;
    }
    if (status === 3) {
      throw new Error(
        `guest fault ${e.arm_fault()} at pc 0x${e.arm_pc().toString(16)}`,
      );
    }
    if (status === 7) {
      throw new Error("guest coprocessor trap");
    }
    throw new Error(`unknown status ${status}`);
  }
  throw new Error("step budget exceeded");
}

main().catch((error) => {
  console.error(`arm-wasm-check: ${error.message}`);
  process.exit(1);
});
