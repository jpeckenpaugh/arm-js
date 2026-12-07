// UMPIRE on arm-rs — minimal wasm hypervisor.
//
// This file owns no game rules. It loads the real ARM ELF into the wasm32
// machine, moves guest stdin/stdout, and schedules bounded CPU slices.

const SLICE_STEPS = 2_000_000;
const MAX_TERMINAL = 200_000;

const terminal = document.getElementById("terminal");
const statusEl = document.getElementById("status");
const pcEl = document.getElementById("pc");
const metaEl = document.getElementById("meta");
const form = document.getElementById("form");
const input = document.getElementById("input");
const seedInput = document.getElementById("seed");
const buttons = [...document.querySelectorAll("button[data-line]")];
const newButton = document.getElementById("new");

const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: false });

let machine = null;
let memory = null;
let running = false;
let exited = false;
let queue = [];
let slices = 0;

function append(text) {
  terminal.textContent += text;
  if (terminal.textContent.length > MAX_TERMINAL) {
    terminal.textContent = terminal.textContent.slice(-MAX_TERMINAL);
  }
  terminal.scrollTop = terminal.scrollHeight;
}

function setStatus(text) {
  statusEl.textContent = text;
}

function bytes(ptr, len) {
  return new Uint8Array(memory.buffer, ptr, len);
}

function drainOutput() {
  const len = machine.arm_out_len();
  if (len === 0) return;
  append(decoder.decode(bytes(machine.arm_out_ptr(), len)));
  machine.arm_out_clear();
}

function pushLine(line) {
  const data = encoder.encode(line + "\n");
  if (data.length > machine.arm_in_cap()) {
    setStatus(`input too long (${data.length} bytes)`);
    return false;
  }
  bytes(machine.arm_in_ptr(), data.length).set(data);
  const rc = machine.arm_in_push(data.length);
  if (rc !== 0) {
    setStatus(`input queue rejected (${rc})`);
    return false;
  }
  return true;
}

function stop(message) {
  exited = true;
  setStatus(message);
  input.disabled = true;
  form.querySelector("button").disabled = true;
  for (const button of buttons) button.disabled = true;
  newButton.disabled = true;
}

async function pump() {
  if (running || exited || !machine) return;
  running = true;

  try {
    while (!exited) {
      const status = machine.arm_run(SLICE_STEPS);
      slices += 1;
      drainOutput();

      if (slices % 8 === 0) {
        pcEl.textContent = `pc 0x${machine.arm_pc().toString(16).padStart(8, "0")}`;
      }

      if (status === 0) {
        // Instruction budget reached; yield so the page stays responsive.
        await new Promise((resolve) => setTimeout(resolve, 0));
        continue;
      }

      if (status === 4) {
        // Output buffer full: drain and retry the pending write.
        continue;
      }

      if (status === 1) {
        if (queue.length > 0) {
          const next = queue.shift();
          if (pushLine(next)) continue;
        }
        pcEl.textContent = `pc 0x${machine.arm_pc().toString(16).padStart(8, "0")}`;
        setStatus("waiting for input");
        return;
      }

      if (status === 2) {
        const code = machine.arm_exit_code();
        pcEl.textContent = `pc 0x${machine.arm_pc().toString(16).padStart(8, "0")}`;
        stop(`guest exited (${code})`);
        return;
      }

      if (status === 3) {
        const fault = machine.arm_fault();
        const pc = machine.arm_pc().toString(16).padStart(8, "0");
        stop(`guest fault ${fault} at pc 0x${pc}`);
        return;
      }

      stop(`unknown machine status ${status}`);
      return;
    }
  } finally {
    running = false;
    if (!exited && queue.length > 0) pump();
  }
}

function send(line) {
  const command = line.trim();
  if (!command || exited || !machine) return;
  queue.push(command);
  if (!running) pump();
}

async function boot() {
  try {
    setStatus("fetching machine…");
    const [wasmResponse, elfResponse] = await Promise.all([
      fetch("./arm-machine.wasm", { cache: "no-cache" }),
      fetch("./umpire-play.elf", { cache: "no-cache" }),
    ]);
    if (!wasmResponse.ok) throw new Error(`wasm HTTP ${wasmResponse.status}`);
    if (!elfResponse.ok) throw new Error(`elf HTTP ${elfResponse.status}`);

    const [wasmBytes, elfBytes] = await Promise.all([
      wasmResponse.arrayBuffer(),
      elfResponse.arrayBuffer(),
    ]);

    const { instance } = await WebAssembly.instantiate(wasmBytes, {});
    machine = instance.exports;
    memory = machine.memory;
    if (!memory) throw new Error("machine has no exported memory");
    if (machine.arm_abi_version() !== 1) {
      throw new Error(`machine ABI ${machine.arm_abi_version()}, expected 1`);
    }

    const elf = new Uint8Array(elfBytes);
    if (elf.length > machine.arm_elf_cap()) {
      throw new Error(`ELF ${elf.length}B exceeds staging ${machine.arm_elf_cap()}B`);
    }
    bytes(machine.arm_elf_ptr(), elf.length).set(elf);
    const rc = machine.arm_load(elf.length);
    if (rc !== 0) throw new Error(`arm_load failed (${rc})`);

    metaEl.textContent = `wasm ${wasmBytes.byteLength}B · elf ${elf.length}B`;
    setStatus("loaded");
    append(
      "# UMPIRE on arm-rs — real ARM binary on the Rust A32 core (wasm32)\n" +
        "# The hypervisor only moves bytes; the guest owns the rules.\n\n",
    );

    // Start a match so the page is immediately playable.
    queue.push(`n ${seedValue()}`);
    pump();
  } catch (error) {
    setStatus(`boot failed: ${error.message}`);
    append(`\n# boot failed: ${error.message}\n`);
  }
}

function seedValue() {
  const raw = Number(seedInput.value);
  if (!Number.isFinite(raw)) return 42;
  return Math.max(0, Math.min(0xffff_ffff, Math.floor(raw)));
}

form.addEventListener("submit", (event) => {
  event.preventDefault();
  const value = input.value;
  input.value = "";
  send(value);
});

newButton.addEventListener("click", () => send(`n ${seedValue()}`));

for (const button of buttons) {
  button.addEventListener("click", () => send(button.dataset.line));
}

window.addEventListener("keydown", (event) => {
  if (event.metaKey || event.ctrlKey || event.altKey) return;
  if (event.target instanceof HTMLInputElement) return;
  const key = event.key.toLowerCase();
  if (key === "n") {
    send(`n ${seedValue()}`);
  } else if (key === "r" || key === "p" || key === "s" || key === "x" || key === "q") {
    send(key);
  } else {
    return;
  }
  event.preventDefault();
});

boot();
