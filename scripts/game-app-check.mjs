#!/usr/bin/env node
// Headless check for the arm-rs game appliance on the wasm32 machine.
//
// Loads the real ARM menu ELF into `arm_wasm.wasm`, feeds a scripted menu
// transcript, and prints the guest stdout. This is the browser hypervisor minus
// the DOM: no game rules live here.
//
//   node scripts/game-app-check.mjs [--wasm PATH] [--elf PATH] [--input TEXT]
//
// Default transcript: game menu -> RPS 1P (seed 42, R/P/S/R/P) -> Checkers 2P
// (legal opening 20 16 / 8 12) -> Theseus 1P (autopilot on, step, take control,
// manual east) -> Lokarta (title, adventurer, name, fortune) -> Chess 1P
// (e2/e4 + AI reply) -> Minesweeper (first reveal) -> Colour Cube (U) ->
// Byte-Y-Mice demo (demo/step/seed 43/manual) -> quit. Exits 0 only if the guest ran to
// exit_group(0), printed all eight game names, and reached the UMPIRE hash.

import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

const DEFAULT_INPUT = [
  "1", // game: Rock, Paper, Scissors
  "1", // mode: 1P vs computer
  "r",
  "p",
  "s",
  "r",
  "p",
  "q", // back to game menu
  "2", // game: Checkers
  "1", // mode: 2P hot-seat
  "20 16",
  "8 12",
  "q", // back to game menu
  "3", // game: Theseus
  "1", // mode: 1P autopilot puzzle
  "auto", // hand over to the mouse's relay-memory autopilot
  "step", // advance one autopilot decision
  "manual", // take control back (manual N/E/S/W return)
  "e", // manual step east
  "q", // back to game menu
  "4", // game: Lokarta
  "1", // mode: 1P story
  "confirm", // title -> choose adventurer
  "1", // Guy
  "1", // default name
  "1", // fortune
  "q", // back to game menu
  "5", // game: Chess
  "1", // mode: 1P vs computer
  "e2", // select white pawn
  "e4", // play e2e4; the computer replies
  "q", // back to game menu
  "6", // game: Minesweeper
  "1", // mode: 1P classic
  "reveal", // first reveal is safe
  "q", // back to game menu
  "7", // game: Colour Cube
  "1", // mode: 1P puzzle
  "U", // one face turn
  "q", // back to game menu
  "8", // game: Byte-Y-Mice
  "2", // mode: demo auto-play
  "demo", // start the guest demo policy
  "step", // one demo tick
  "seed", // request a new board with an explicit seed
  "43", // generated (non-demo) board
  "manual", // take control back
  "q", // back to game menu
  "9", "1", "n", "s", "1", "b", "f", "f", "m", "2", "y", "t", "q",
  "9", "1", "c", "o", "1", "q", // World Maker combat and resume
  "11", // game: 3D Workloads (host GLES sidecar selector)
  "1", // model: Gem
  "2", // model: NPU
  "q", // back to game menu
  "q", // quit
].join("\n") + "\n";

const DEFAULTS = {
  wasm: resolve(
    ROOT,
    "rust/arm-wasm/target/wasm32-unknown-unknown/release/arm_wasm.wasm",
  ),
  elf: resolve(ROOT, "share/game-appliance"),
  input: DEFAULT_INPUT,
};

const EXPECT = {
  exit: 0,
  strings: [
    "Rock, Paper, Scissors",
    "Checkers",
    "Theseus",
    "Lokarta",
    "Lokarta: Crow's Curse",
    "/#/",
    "[Guy]",
    "[Gal]",
    "Chess",
    "Minesweeper",
    "Colour Cube",
    "Byte-Y-Mice",
    "Lokarta: World Maker | Town Shop",
    "Lokarta: World Maker | Forest",
    "Purchased.",
    "Boost Spark?",
    "Victory! Loot collected.",
    "Used item.",
    "0x48f2082f6ae60e09",
    "3D Workloads",
    "Choose a game (1-11 or Q)",
    "Gem",
    "NPU",
    "Human-in-the-Loop",
    "Buddha",
    "Selected: Gem (model 0)",
    "Selected: NPU (model 1)",
  ],
  // Raw OSC manifests include hidden host-control tokens the browser watches
  // for. The cleaned transcript above cannot show them.
  osc: ["_spin:0|Gem", "_spin:1|NPU"],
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
        console.log(
          "usage: node scripts/game-app-check.mjs [--wasm F] [--elf F] [--input S]",
        );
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
    if (status === 0) continue; // instruction budget reached; keep going
    if (status === 4) continue; // output drained; retry the pending write
    if (status === 1) {
      // NeedInput: push the next input line, or signal EOF.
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
      const clean = output.replace(
        /\x1b\][^\x07]*(?:\x07|\x1b\\)|\x1b\[[0-9;?]*[A-Za-z]/g,
        "",
      );
      process.stdout.write(clean);
      process.stderr.write(
        `\n[game-app] exit ${code}, pc 0x${e.arm_pc().toString(16)}\n`,
      );
      if (code !== EXPECT.exit) process.exit(1);
      for (const text of EXPECT.osc) {
        if (!output.includes(text)) {
          process.stderr.write(`[game-app] expected OSC token missing: ${text}\n`);
          process.exit(1);
        }
      }
      for (const text of EXPECT.strings) {
        if (!clean.includes(text)) {
          process.stderr.write(`[game-app] expected output missing: ${text}\n`);
          process.exit(1);
        }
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
  console.error(`game-app-check: ${error.message}`);
  process.exit(1);
});
