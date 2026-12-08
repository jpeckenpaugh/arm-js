// arm-rs game appliance — minimal wasm hypervisor.
//
// This file owns no game rules. It loads the real ARM ELF into the wasm32
// machine, moves guest stdin/stdout, and schedules bounded CPU slices. The ELF
// boots straight into its own text menu; the guest owns the games.

import { parseActions } from "./actions.js?v=20261207a";

const SLICE_STEPS = 2_000_000;
const MAX_TERMINAL = 200_000;

const terminal = document.getElementById("terminal");
const statusEl = document.getElementById("status");
const pcEl = document.getElementById("pc");
const metaEl = document.getElementById("meta");
const actionsEl = document.getElementById("actions");
const form = document.getElementById("debug-form");
const input = document.getElementById("input");
const submitButton = form.querySelector("button");
const debugToggle = document.getElementById("debug-toggle");
const rebootButton = document.getElementById("reboot-button");
const powerButton = document.getElementById("power-button");

const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: false });

let machine = null;
let memory = null;
let running = false;
let exited = false;
let queue = [];
let slices = 0;
let bootGeneration = 0;
let booting = false;
let rebooting = false;
let poweredOff = false;

let ansiPending = "";

// Actions published by the latest guest manifest, and the buttons rebuilt from
// them. `actionsBusy` is true while the guest is running; the row is enabled
// again when the guest reaches NeedInput.
let currentActions = [];
let actionButtons = [];
let actionsBusy = false;

// Host-paced autopilot stepping. The guest owns the `step` action; when the
// user activates it once, the host keeps sending it after each `NeedInput`
// until the action disappears (solved or manual mode) or a non-step action is
// chosen. `Take control` is the stop path — there is no host-only Pause button.
let autoStepEnabled = false;
let autoStepTimer = null;
let demoAutoSent = false;
let frameTimer = null;
let frameInFlight = false;

function hasStepAction() {
  return currentActions.some((entry) => entry.token === "step");
}

function hasDemoAction() {
  return currentActions.some((entry) => entry.token === "demo");
}

function hasFrameAction() {
  return currentActions.some((entry) => entry.token === "_frame");
}

// Presentation-only clock. Guests that publish `_frame` get a fresh view
// about four times a second without advancing the game tick.
function startFrameLoop() {
  if (frameTimer !== null) return;
  frameTimer = setInterval(() => {
    if (exited || !machine || actionsBusy || !hasFrameAction()) return;
    send("_frame");
  }, 260);
}

function clearFrameLoop() {
  if (frameTimer !== null) {
    clearInterval(frameTimer);
    frameTimer = null;
  }
}

function clearAutoStep() {
  autoStepEnabled = false;
  if (autoStepTimer !== null) {
    clearTimeout(autoStepTimer);
    autoStepTimer = null;
  }
}

// Called after the guest reaches NeedInput. Schedules the next `step` only if
// auto-stepping is still wanted and the guest still offers the action.
function scheduleAutoStep() {
  if (autoStepTimer !== null) {
    clearTimeout(autoStepTimer);
    autoStepTimer = null;
  }
  if (!autoStepEnabled || exited) return;
  if (!hasStepAction()) {
    autoStepEnabled = false;
    return;
  }
  autoStepTimer = setTimeout(() => {
    autoStepTimer = null;
    if (exited || actionsBusy || !autoStepEnabled) return;
    if (!hasStepAction()) {
      autoStepEnabled = false;
      return;
    }
    send("step");
  }, 700);
}

function appendChunk(text) {
  terminal.textContent += text;
  if (terminal.textContent.length > MAX_TERMINAL) {
    terminal.textContent = terminal.textContent.slice(-MAX_TERMINAL);
  }
  terminal.scrollTop = terminal.scrollHeight;
}

// Interpret the tiny escape subset the guest needs: CSI clear (`ESC[2J`,
// `ESC[3J`, `ESC[H`) and the hidden OSC action manifest (`ESC]777;...BEL`).
// Other CSI/OSC sequences are dropped. Incomplete escapes are held across
// chunks.
function applyOutput(text) {
  text = ansiPending + text;
  ansiPending = "";
  let index = 0;
  while (index < text.length) {
    const escape = text.indexOf("\x1b", index);
    if (escape === -1) {
      appendChunk(text.slice(index));
      break;
    }
    if (escape > index) appendChunk(text.slice(index, escape));
    if (escape + 1 >= text.length) {
      ansiPending = text.slice(escape);
      break;
    }
    const kind = text[escape + 1];

    if (kind === "]") {
      // OSC ... terminated by BEL (\x07) or ST (ESC \).
      let end = escape + 2;
      let payloadEnd = -1;
      let next = -1;
      while (end < text.length) {
        const ch = text[end];
        if (ch === "\x07") {
          payloadEnd = end;
          next = end + 1;
          break;
        }
        if (ch === "\x1b") {
          if (end + 1 >= text.length) break; // maybe a split ST; hold for more
          if (text[end + 1] === "\\") {
            payloadEnd = end;
            next = end + 2;
            break;
          }
          // Malformed: stop the OSC here and resume at the new escape.
          payloadEnd = end;
          next = end;
          break;
        }
        end += 1;
      }
      if (payloadEnd === -1) {
        ansiPending = text.slice(escape);
        break;
      }
      const payload = text.slice(escape + 2, payloadEnd);
      const manifest = /^777\s*;/.exec(payload);
      if (manifest) {
        setActions(parseActions(payload.slice(manifest[0].length)));
      }
      index = next;
      continue;
    }

    if (kind !== "[") {
      index = escape + 2;
      continue;
    }

    let end = escape + 2;
    while (end < text.length && /[0-9;?]/.test(text[end])) end += 1;
    if (end >= text.length) {
      ansiPending = text.slice(escape);
      break;
    }
    const final = text[end];
    const params = text.slice(escape + 2, end);
    if (final === "J" && (params === "2" || params === "3" || params === "")) {
      terminal.textContent = "";
      terminal.scrollTop = 0;
    }
    // `H` (home) and other CSI sequences need no action in a plain <pre>.
    index = end + 1;
  }
}

function setStatus(text) {
  statusEl.textContent = text;
}

// Rebuild the action row from the latest manifest. Labels come from the guest;
// the hypervisor assigns no meaning to any token.
function setActions(entries) {
  currentActions = Array.isArray(entries) ? entries.slice() : [];
  // A screen without a `demo` action is no longer waiting for an auto-start.
  if (!hasDemoAction()) demoAutoSent = false;
  // A screen without a `step` action means manual mode, solved, or the menu:
  // auto-stepping has no next move, so stop cleanly.
  if (!hasStepAction()) clearAutoStep();
  actionsEl.replaceChildren();
  actionButtons = [];
  for (const { token, label } of currentActions) {
    if (token.startsWith("_")) continue; // host-driven presentation action
    const button = document.createElement("button");
    button.type = "button";
    button.dataset.token = token;
    button.textContent = label || token;
    button.title = `send ${token}`;
    if (/help|menu|moves|quit|back/i.test(label)) {
      button.classList.add("secondary");
    }
    button.addEventListener("click", () => send(token));
    actionsEl.append(button);
    actionButtons.push(button);
  }
  refreshActionState();
}

// Buttons (and the debug form) are live only while the guest waits for input.
function refreshActionState() {
  const disabled = actionsBusy || exited;
  for (const button of actionButtons) button.disabled = disabled;
  submitButton.disabled = disabled;
  input.disabled = exited;
}

function bytes(ptr, len) {
  return new Uint8Array(memory.buffer, ptr, len);
}

function drainOutput() {
  const len = machine.arm_out_len();
  if (len === 0) return;
  applyOutput(decoder.decode(bytes(machine.arm_out_ptr(), len)));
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
  actionsBusy = false;
  clearAutoStep();
  setStatus(message);
  refreshActionState();
  input.disabled = true;
  submitButton.disabled = true;
  for (const button of actionButtons) button.disabled = true;
}

async function pump() {
  if (running || exited || !machine) return;
  const generation = bootGeneration;
  running = true;
  actionsBusy = true;
  refreshActionState();
  if (!frameInFlight) setStatus("running…");

  try {
    while (!exited && generation === bootGeneration) {
      const status = machine.arm_run(SLICE_STEPS);
      slices += 1;
      drainOutput();
      if (generation !== bootGeneration) return;

      if (slices % 8 === 0) {
        pcEl.textContent = `pc 0x${machine.arm_pc().toString(16).padStart(8, "0")}`;
      }

      if (status === 0) {
        // Instruction budget reached; yield so the page stays responsive.
        await new Promise((resolve) => setTimeout(resolve, 0));
        if (generation !== bootGeneration) return;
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
        actionsBusy = false;
        refreshActionState();
        pcEl.textContent = `pc 0x${machine.arm_pc().toString(16).padStart(8, "0")}`;
        // Demo modes publish a one-shot `demo` action. Start it automatically;
        // the guest then replaces it with `step`, which the auto-step timer
        // continues until the run ends or the player takes control.
        if (hasDemoAction() && !demoAutoSent) {
          demoAutoSent = true;
          setStatus("starting demo…");
          send("demo");
          return;
        }
        if (autoStepEnabled && hasStepAction()) {
          if (!frameInFlight) setStatus("autopilot stepping…");
          if (autoStepTimer === null) scheduleAutoStep();
        } else if (!frameInFlight) {
          setStatus("waiting for input");
        }
        frameInFlight = false;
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

      if (status === 7) {
        stop("guest coprocessor trap");
        return;
      }

      stop(`unknown machine status ${status}`);
      return;
    }
  } finally {
    running = false;
    if (!exited && generation === bootGeneration && queue.length > 0) pump();
  }
}

function send(line) {
  const command = line.trim();
  if (!command || exited || !machine || actionsBusy) return;
  // The seed action opens a one-line seed prompt. Queue the command and the
  // chosen value so the guest sees its normal prompt followed by the input.
  if (command === "seed") {
    const answer = window.prompt("Board seed (decimal or 0x hex):", "42");
    if (answer === null) return;
    const seed = answer.trim();
    if (!seed) return;
    queue.push("seed");
    queue.push(seed);
    frameInFlight = false;
    actionsBusy = true;
    refreshActionState();
    if (!running) pump();
    return;
  }
  // Activating `auto` (enter Autopilot) or `step` starts continuous
  // auto-stepping; any other action (in particular `manual`/Take control)
  // stops it. No other token is special.
  if (command === "_frame") {
    // Presentation frames must not stop an active demo/autopilot.
  } else if (command === "step" || command === "auto" || command === "demo") {
    autoStepEnabled = true;
    if (autoStepTimer !== null) {
      clearTimeout(autoStepTimer);
      autoStepTimer = null;
    }
  } else {
    clearAutoStep();
  }
  frameInFlight = command === "_frame";
  queue.push(command);
  actionsBusy = true;
  refreshActionState();
  if (!running) pump();
}

async function boot() {
  if (booting) return;
  booting = true;
  if (powerButton) powerButton.disabled = true;
  try {
    setStatus("fetching machine…");
    const [wasmResponse, elfResponse] = await Promise.all([
      fetch("./arm-machine.wasm", { cache: "no-cache" }),
      fetch("./game-appliance.elf", { cache: "no-cache" }),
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
    applyOutput(
      "# arm-rs game appliance — real ARM binary on the Rust A32 core (wasm32)\n" +
        "# The hypervisor only moves bytes; the guest menu and rules live in the ARM binary.\n\n",
    );

    // The guest prints its own menu; do not pre-seed any commands.
    startFrameLoop();
    pump();
  } catch (error) {
    clearAutoStep();
    clearFrameLoop();
    setStatus(`boot failed: ${error.message}`);
    applyOutput(`\n# boot failed: ${error.message}\n`);
  } finally {
    booting = false;
    if (powerButton) powerButton.disabled = poweredOff;
  }
}

function resetClientState() {
  clearAutoStep();
  clearFrameLoop();
  queue = [];
  currentActions = [];
  actionButtons = [];
  actionsEl.replaceChildren();
  ansiPending = "";
  actionsBusy = false;
  frameInFlight = false;
  demoAutoSent = false;
  slices = 0;
  terminal.textContent = "";
  statusEl.textContent = "rebooting…";
  pcEl.textContent = "";
  metaEl.textContent = "";
  input.value = "";
  input.disabled = true;
  submitButton.disabled = true;
  setActions([]);
  showDebug(false);
}

async function haltMachine() {
  bootGeneration += 1;
  exited = true;
  resetClientState();
  // Let an in-flight slice notice the generation change and release `running`.
  for (let i = 0; i < 100 && running; i += 1) {
    await new Promise((resolve) => setTimeout(resolve, 5));
  }
  machine = null;
  memory = null;
}

async function reboot() {
  if (rebooting || booting || poweredOff) return;
  rebooting = true;
  if (rebootButton) rebootButton.disabled = true;
  await haltMachine();
  exited = false;
  setStatus("rebooting…");
  await boot();
  if (rebootButton) rebootButton.disabled = false;
  rebooting = false;
}

function updatePowerUi() {
  document.body.classList.toggle("powered-off", poweredOff);
  if (powerButton) {
    powerButton.setAttribute(
      "aria-label",
      poweredOff ? "Power on appliance" : "Power off appliance",
    );
    powerButton.title = poweredOff ? "Power on appliance" : "Power off appliance";
    powerButton.setAttribute("aria-pressed", poweredOff ? "true" : "false");
    powerButton.classList.toggle("off", poweredOff);
  }
  if (rebootButton) rebootButton.disabled = poweredOff || booting || rebooting;
}

async function powerOff() {
  if (poweredOff || booting || rebooting) return;
  poweredOff = true;
  await haltMachine();
  terminal.textContent =
    "\n  POWER OFF\n\n  The ARM appliance is powered down.\n  Press the power button to boot it again.\n";
  setStatus("appliance off");
  updatePowerUi();
}

async function powerOn() {
  if (!poweredOff) return;
  poweredOff = false;
  updatePowerUi();
  exited = false;
  setStatus("booting…");
  await boot();
}

function showDebug(show) {
  form.hidden = !show;
  debugToggle.setAttribute("aria-expanded", show ? "true" : "false");
  debugToggle.classList.toggle("on", show);
  if (show) {
    input.focus();
  } else {
    input.blur();
  }
}

form.addEventListener("submit", (event) => {
  event.preventDefault();
  if (actionsBusy || exited) return;
  const value = input.value;
  input.value = "";
  send(value);
});

debugToggle.addEventListener("click", () => {
  showDebug(form.hidden);
});

if (rebootButton) {
  rebootButton.addEventListener("click", () => {
    reboot();
  });
}

if (powerButton) {
  powerButton.addEventListener("click", () => {
    if (poweredOff) powerOn();
    else powerOff();
  });
}

input.addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    event.preventDefault();
    showDebug(false);
  }
});

// Only visible, single-character action tokens get keyboard shortcuts. The
// guest decides the vocabulary; nothing is hardcoded here. Space is the
// conventional accelerator for the guest's `step` action when it is visible.
window.addEventListener("keydown", (event) => {
  if (event.metaKey || event.ctrlKey || event.altKey) return;
  if (event.target instanceof HTMLInputElement) return;
  if (document.querySelector("dialog[open]")) return;

  // Physical arrow keys map to the guest's directional vocabulary when that
  // action is currently valid. Byte-Y-Mice/Minesweeper use up/down/left/right;
  // Theseus and other games use compass letters.
  const arrowTokens = {
    ArrowUp: ["up", "n", "north"],
    ArrowDown: ["down", "s", "south"],
    ArrowLeft: ["left", "w", "west"],
    ArrowRight: ["right", "e", "east"],
  };
  const directions = arrowTokens[event.key];
  if (directions) {
    const action = currentActions.find((entry) =>
      directions.includes(entry.token.toLowerCase()),
    );
    if (action) {
      event.preventDefault();
      send(action.token);
      return;
    }
  }

  if (event.key === " " || event.key === "Spacebar" || event.code === "Space") {
    const step = currentActions.find((entry) => entry.token === "step");
    if (!step) return;
    event.preventDefault();
    send(step.token);
    return;
  }
  const key = event.key.toLowerCase();
  if (key.length !== 1) return;
  const action = currentActions.find(
    (entry) => entry.token.length === 1 && entry.token.toLowerCase() === key,
  );
  if (!action) return;
  event.preventDefault();
  send(action.token);
});

// Drop any pending auto-step when the page goes away.
window.addEventListener("pagehide", () => {
  clearAutoStep();
  clearFrameLoop();
});

boot();
