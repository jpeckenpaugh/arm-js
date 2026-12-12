// 3D workload selector page.
//
// Two independent paths, deliberately not conflated:
//
//   ARM guest  — the real freestanding appliance on the wasm32 A32 machine.
//                We auto-navigate to menu item 11, then feed the model tokens
//                the guest publishes. The guest owns the choice and replies
//                with a hidden `_spin:<index>` host-control token.
//
//   Host GLES sidecar — the published ldlt_gpu_web.wasm module. Only when the
//                ARM guest emits `_spin:<index>` do we call
//                gpu_run_spin(index, frame) at 10 fps. The pixels are host GPU
//                rendering, selected by the ARM app, never ARM guest rendering.

import { parseActions } from "./actions.js";
import {
  blit,
  sha256Hex,
  stripAnsi,
  u8,
  yieldToPage,
} from "./gpu-shared.js";

const FRAME_WIDTH = 320;
const FRAME_HEIGHT = 320;
const FRAME_BYTES = FRAME_WIDTH * FRAME_HEIGHT * 4;
const FRAME_COUNT = 50;
const FRAME_INTERVAL_MS = 100;

// Sidecar registry order. The guest prints the same order as menu tokens 1–4.
const MODELS = [
  {
    label: "Gem",
    expected: "5c70c72f32b2b503705eb522fe1470e2f66f8792408edb908291530447b951e7",
  },
  {
    label: "NPU",
    expected: "2f9116bee76374f3caed8143e65f6a3ce62da60a618b606e06052ed83aae8d3a",
  },
  {
    label: "Human-in-the-Loop",
    expected: "82020feb3d31751e9d35b9d3fc414b01b707db319fd55dc65ada1a9d65a2b496",
  },
  {
    label: "Buddha",
    expected: "ada1903c4c306a5edf63aa1e1fe1d83aec2c29a9f6458141bf92714dd9e4a258",
  },
];
const MODEL_LABELS = new Set(MODELS.map((model) => model.label));

const statusEl = document.getElementById("spin-status");
const selectionEl = document.getElementById("spin-selection");
const tokenEl = document.getElementById("spin-token");
const modelsEl = document.getElementById("spin-models");
const guestLogEl = document.getElementById("spin-guest-log");
const armErrorEl = document.getElementById("spin-arm-error");
const inputFormEl = document.getElementById("spin-input-form");
const inputEl = document.getElementById("spin-input");
const sendButtonEl = inputFormEl ? inputFormEl.querySelector('button[type="submit"]') : null;

const canvas = document.getElementById("spin-canvas");
const modelNameEl = document.getElementById("spin-model-name");
const sidecarStatusEl = document.getElementById("spin-sidecar-status");
const frameEl = document.getElementById("spin-frame");
const frameHashEl = document.getElementById("spin-frame-hash");
const sequenceEl = document.getElementById("spin-sequence");
const expectedEl = document.getElementById("spin-expected");
const verdictEl = document.getElementById("spin-verdict");
const counterEl = document.getElementById("spin-counter");
const toggleEl = document.getElementById("spin-toggle");
const sidecarErrorEl = document.getElementById("spin-error");

const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: false });

function setStatus(element, text) {
  element.textContent = text;
}

function showError(element, message) {
  element.textContent = message;
  element.hidden = false;
}

function clearError(element) {
  element.textContent = "";
  element.hidden = true;
}

function setVerdict(ok, text) {
  verdictEl.textContent = text;
  verdictEl.classList.toggle("gpu-verdict-match", ok === true);
  verdictEl.classList.toggle("gpu-verdict-mismatch", ok === false);
}

/* ── Host GLES sidecar ─────────────────────────────────────────────────── */

let sidecarPromise = null;

async function fetchSidecar() {
  const response = await fetch("./ldlt_gpu_web.wasm", { cache: "no-cache" });
  if (!response.ok) throw new Error(`ldlt_gpu_web.wasm: HTTP ${response.status}`);
  const bytes = await response.arrayBuffer();
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const machine = instance.exports;
  if (!(machine.memory instanceof WebAssembly.Memory)) {
    throw new Error("ldlt_gpu_web.wasm does not export memory");
  }
  for (const name of [
    "gpu_abi_version",
    "gpu_run_spin",
    "gpu_spin_models",
    "gpu_spin_frames",
    "gpu_frame_ptr",
    "gpu_frame_len",
    "gpu_frame_width",
    "gpu_frame_height",
    "gpu_hash_ptr",
    "gpu_hash_len",
  ]) {
    if (typeof machine[name] !== "function") {
      throw new Error(`ldlt_gpu_web.wasm is missing ${name}`);
    }
  }
  if (machine.gpu_abi_version() !== 1) {
    throw new Error(`sidecar ABI ${machine.gpu_abi_version()}, expected 1`);
  }
  if ((machine.gpu_spin_models() >>> 0) < MODELS.length) {
    throw new Error(
      `sidecar exposes ${machine.gpu_spin_models() >>> 0} models, expected ${MODELS.length}`,
    );
  }
  if ((machine.gpu_spin_frames() >>> 0) < FRAME_COUNT) {
    throw new Error(
      `sidecar spin is ${machine.gpu_spin_frames() >>> 0} frames, expected ${FRAME_COUNT}`,
    );
  }
  return { machine };
}

function ensureSidecar() {
  if (!sidecarPromise) {
    sidecarPromise = fetchSidecar().catch((error) => {
      sidecarPromise = null;
      throw error;
    });
  }
  return sidecarPromise;
}

const state = {
  machine: null,
  model: null,
  frame: 0,
  cycle: 0,
  chunks: [],
  playing: false,
  timer: null,
  request: 0,
};

function renderFrame(frame, record) {
  const machine = state.machine;
  if (!machine || state.model === null) throw new Error("sidecar is not ready for a model");

  const rc = machine.gpu_run_spin(state.model, frame) | 0;
  if (rc !== 0) {
    throw new Error(`gpu_run_spin(${state.model}, ${frame}) returned ${rc}`);
  }

  const memory = machine.memory;
  const width = machine.gpu_frame_width() >>> 0;
  const height = machine.gpu_frame_height() >>> 0;
  const ptr = machine.gpu_frame_ptr() >>> 0;
  const len = machine.gpu_frame_len() >>> 0;
  if (width !== FRAME_WIDTH || height !== FRAME_HEIGHT) {
    throw new Error(`sidecar frame is ${width}×${height}, expected ${FRAME_WIDTH}×${FRAME_HEIGHT}`);
  }
  if (len < FRAME_BYTES) {
    throw new Error(`sidecar framebuffer is ${len}B, expected ${FRAME_BYTES}B`);
  }
  if (ptr === 0) throw new Error("sidecar framebuffer pointer is null");

  blit(canvas, memory, ptr, len, width, height, "host sidecar");

  // Copy before the next frame overwrites the shared sidecar buffer.
  const frameBytes = new Uint8Array(u8(memory, ptr, FRAME_BYTES));
  if (record) state.chunks.push(frameBytes);

  const hashLen = machine.gpu_hash_len() >>> 0;
  const hashPtr = machine.gpu_hash_ptr() >>> 0;
  const hashText = hashLen ? decoder.decode(u8(memory, hashPtr, hashLen)).trim() : "";
  frameHashEl.textContent = hashText || "—";
  frameEl.textContent = `${width} × ${height} RGBA8 · ${FRAME_BYTES} bytes · model ${state.model}`;
  counterEl.textContent = `frame ${frame + 1} / ${FRAME_COUNT} · cycle ${state.cycle}`;
  return frameBytes;
}

async function finishSequence(chunks, model, cycle, request) {
  let total = 0;
  for (const chunk of chunks) total += chunk.length;
  if (total !== FRAME_COUNT * FRAME_BYTES) {
    showError(
      sidecarErrorEl,
      `sequence has ${total}B, expected ${FRAME_COUNT * FRAME_BYTES}B`,
    );
    return;
  }
  const joined = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    joined.set(chunk, offset);
    offset += chunk.length;
  }
  try {
    const digest = await sha256Hex(joined);
    if (request !== state.request || model !== state.model) return;
    sequenceEl.textContent = digest;
    const expected = MODELS[model].expected;
    const ok = digest === expected;
    setVerdict(
      ok,
      ok
        ? `match · ${MODELS[model].label} 50-frame loop ${cycle}`
        : `mismatch · expected ${expected}`,
    );
    if (state.playing) setStatus(sidecarStatusEl, "playing · host sidecar · 10 fps");
  } catch (error) {
    if (request !== state.request || model !== state.model) return;
    sequenceEl.textContent = "SHA-256 failed";
    setVerdict(false, "sequence hash unavailable");
    showError(sidecarErrorEl, error && error.message ? error.message : String(error));
  }
}

function tick() {
  if (!state.playing || state.model === null) return;
  try {
    const frame = state.frame;
    renderFrame(frame, true);
    state.frame = frame + 1;
    if (state.frame >= FRAME_COUNT) {
      state.frame = 0;
      state.cycle += 1;
      const chunks = state.chunks;
      state.chunks = [];
      const model = state.model;
      const cycle = state.cycle;
      const request = state.request;
      setStatus(sidecarStatusEl, `verifying ${MODELS[model].label} loop ${cycle}…`);
      finishSequence(chunks, model, cycle, request);
    }
  } catch (error) {
    pauseRendering();
    setStatus(sidecarStatusEl, "error");
    showError(sidecarErrorEl, error && error.message ? error.message : String(error));
  }
}

function startTimer() {
  if (state.timer !== null) clearInterval(state.timer);
  state.timer = setInterval(tick, FRAME_INTERVAL_MS);
  state.playing = true;
  toggleEl.textContent = "Pause";
  toggleEl.setAttribute("aria-pressed", "true");
}

function pauseRendering() {
  state.playing = false;
  if (state.timer !== null) {
    clearInterval(state.timer);
    state.timer = null;
  }
  toggleEl.textContent = "Play";
  toggleEl.setAttribute("aria-pressed", "false");
  if (sidecarStatusEl.textContent !== "error") {
    setStatus(sidecarStatusEl, "paused");
  }
}

function playRendering() {
  if (state.model === null || state.machine === null) return;
  clearError(sidecarErrorEl);
  setStatus(sidecarStatusEl, "playing · host sidecar · 10 fps");
  startTimer();
}

function toggleRendering() {
  if (state.playing) pauseRendering();
  else playRendering();
}

function updateActiveButtons() {
  for (const button of modelsEl.querySelectorAll("button[data-model]")) {
    const index = Number(button.dataset.model);
    button.setAttribute("aria-pressed", index === state.model ? "true" : "false");
  }
}

async function selectModel(index, label) {
  if (!Number.isInteger(index) || index < 0 || index >= MODELS.length) {
    throw new Error(`guest requested unknown model index ${index}`);
  }
  const request = ++state.request;
  const name = label && MODEL_LABELS.has(label) ? label : MODELS[index].label;

  if (!seenSpinTokens.includes(`_spin:${index}`)) {
    seenSpinTokens.push(`_spin:${index}`);
    document.body.dataset.spinTokens = seenSpinTokens.join(",");
  }
  document.body.dataset.model = String(index);
  selectionEl.textContent = `${name} (model ${index})`;
  tokenEl.textContent = `_spin:${index}`;
  setStatus(statusEl, `guest selected ${name} · host sidecar starting`);

  try {
    const sidecar = await ensureSidecar();
    if (request !== state.request) return;
    state.machine = sidecar.machine;
    state.model = index;
    state.frame = 0;
    state.cycle = 0;
    state.chunks = [];
    clearError(sidecarErrorEl);

    modelNameEl.textContent = `${name} · model ${index}`;
    expectedEl.textContent = MODELS[index].expected;
    sequenceEl.textContent = "waiting for a full 50-frame loop…";
    setVerdict(null, "—");
    toggleEl.disabled = false;
    updateActiveButtons();

    renderFrame(0, true);
    state.frame = 1;
    setStatus(sidecarStatusEl, "playing · host sidecar · 10 fps");
    startTimer();
  } catch (error) {
    if (request !== state.request) return;
    pauseRendering();
    setStatus(sidecarStatusEl, "error");
    showError(sidecarErrorEl, error && error.message ? error.message : String(error));
  }
}

/* ── ARM guest ─────────────────────────────────────────────────────────── */

let armGeneration = 0;
let armAssetsPromise = null;
const inputQueue = [];
const seenSpinTokens = [];
let navSent = false;
let buttonsSignature = "";
let guestLogText = "";
let oscPending = "";

function fetchArmAssets() {
  return Promise.all([
    fetch("./arm-machine.wasm", { cache: "no-cache" }),
    fetch("./game-appliance.elf", { cache: "no-cache" }),
  ]).then(async ([wasmResponse, elfResponse]) => {
    if (!wasmResponse.ok) throw new Error(`arm-machine.wasm: HTTP ${wasmResponse.status}`);
    if (!elfResponse.ok) throw new Error(`game-appliance.elf: HTTP ${elfResponse.status}`);
    return {
      wasm: await wasmResponse.arrayBuffer(),
      elf: new Uint8Array(await elfResponse.arrayBuffer()),
    };
  });
}

function armAssets() {
  if (!armAssetsPromise) {
    armAssetsPromise = fetchArmAssets().catch((error) => {
      armAssetsPromise = null;
      throw error;
    });
  }
  return armAssetsPromise;
}

function sendLine(text) {
  inputQueue.push(`${text}\n`);
}

function pushInput(machine, line) {
  const chunk = encoder.encode(line);
  if (chunk.length > (machine.arm_in_cap() >>> 0)) {
    throw new Error(`input ${chunk.length}B exceeds guest staging`);
  }
  u8(machine.memory, machine.arm_in_ptr(), chunk.length).set(chunk);
  const pushed = machine.arm_in_push(chunk.length);
  if (pushed !== 0) throw new Error(`arm_in_push failed (${pushed})`);
}

function setInputEnabled(enabled) {
  if (inputEl) inputEl.disabled = !enabled;
  if (sendButtonEl) sendButtonEl.disabled = !enabled;
}

function updateModelButtons(menu) {
  const signature = menu.map((model) => `${model.token}:${model.label}`).join("|");
  if (signature === buttonsSignature) return;
  buttonsSignature = signature;

  modelsEl.replaceChildren();
  for (const model of menu) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "spin-model";
    button.dataset.model = String(model.index);
    button.setAttribute("aria-pressed", "false");

    const index = document.createElement("span");
    index.className = "spin-model-index";
    index.textContent = `Model ${model.index} · token ${model.token}`;

    const name = document.createElement("span");
    name.className = "spin-model-name";
    name.textContent = model.label;

    button.append(index, name);
    button.addEventListener("click", () => {
      setStatus(statusEl, `sent token ${model.token} to the ARM guest · waiting for _spin:${model.index}`);
      sendLine(model.token);
    });
    modelsEl.append(button);
  }
  updateActiveButtons();
}

function modelMenu(entries) {
  const byIndex = new Map();
  for (const entry of entries) {
    if (!/^[1-4]$/.test(entry.token)) continue;
    const index = Number(entry.token) - 1;
    if (MODEL_LABELS.has(entry.label)) byIndex.set(index, { ...entry, index });
  }
  return [...byIndex.values()].sort((a, b) => a.index - b.index);
}

function handleActions(entries) {
  if (!entries.length) return;

  // Hidden host-control token: only the guest's selection drives the sidecar.
  for (const entry of entries) {
    if (!entry.token.startsWith("_spin:")) continue;
    const index = Number.parseInt(entry.token.slice("_spin:".length), 10);
    selectModel(index, entry.label).catch((error) => {
      setStatus(sidecarStatusEl, "error");
      showError(sidecarErrorEl, error && error.message ? error.message : String(error));
    });
  }

  const menu = modelMenu(entries);
  if (menu.length === MODELS.length) {
    updateModelButtons(menu);
    setInputEnabled(true);
    setStatus(statusEl, "3D Workloads menu · type 1–4 (or Q) and press Enter");
    if (!document.activeElement || document.activeElement === document.body) {
      inputEl.focus();
    }
  }

  if (!navSent && entries.some((entry) => entry.token === "11")) {
    navSent = true;
    setStatus(statusEl, "main menu · entering 3D Workloads (11)");
    sendLine("11");
  }
}

function feedOutput(machine) {
  const len = machine.arm_out_len() >>> 0;
  if (!len) return;
  const text = decoder.decode(u8(machine.memory, machine.arm_out_ptr(), len));
  machine.arm_out_clear();

  guestLogText = (guestLogText + text).slice(-4000);
  const clean = stripAnsi(guestLogText).trim();
  guestLogEl.textContent = clean.slice(-1800) || "(no guest output)";
  guestLogEl.scrollTop = guestLogEl.scrollHeight;

  oscPending += text;
  const marker = "\x1b]777;";
  for (;;) {
    const start = oscPending.indexOf(marker);
    if (start === -1) {
      if (oscPending.length > 64) oscPending = oscPending.slice(-64);
      break;
    }
    const bel = oscPending.indexOf("\x07", start + marker.length);
    if (bel === -1) {
      oscPending = oscPending.slice(start);
      break;
    }
    const payload = oscPending.slice(start + marker.length, bel);
    oscPending = oscPending.slice(bel + 1);
    handleActions(parseActions(payload));
  }
}

async function runArm() {
  const generation = ++armGeneration;
  try {
    setStatus(statusEl, "loading wasm machine…");
    const assets = await armAssets();
    if (generation !== armGeneration) return;

    setStatus(statusEl, "instantiating arm-wasm…");
    const { instance } = await WebAssembly.instantiate(assets.wasm, {});
    if (generation !== armGeneration) return;
    const machine = instance.exports;
    if (!(machine.memory instanceof WebAssembly.Memory)) {
      throw new Error("arm-machine.wasm does not export memory");
    }
    if (machine.arm_abi_version() !== 1) {
      throw new Error(`arm-wasm ABI ${machine.arm_abi_version()}, expected 1`);
    }

    const elf = assets.elf;
    if (elf.length > (machine.arm_elf_cap() >>> 0)) {
      throw new Error(`ELF ${elf.length}B exceeds staging ${machine.arm_elf_cap() >>> 0}B`);
    }
    u8(machine.memory, machine.arm_elf_ptr(), elf.length).set(elf);
    const loaded = machine.arm_load(elf.length);
    if (loaded !== 0) throw new Error(`arm_load failed (${loaded})`);

    setStatus(statusEl, "booting guest · navigating to menu item 11…");

    for (let guard = 0; guard < 2_000_000; guard += 1) {
      if (generation !== armGeneration) return;
      const status = machine.arm_run(2_000_000) | 0;
      feedOutput(machine);

      if (status === 0 || status === 4) continue;
      if (status === 1) {
        if (inputQueue.length) {
          const line = inputQueue.shift();
          pushInput(machine, line);
        } else {
          await yieldToPage();
        }
        continue;
      }
      if (status === 2) {
        throw new Error(`guest exited (${machine.arm_exit_code()}) before a model was selected`);
      }
      if (status === 3) {
        throw new Error(
          `guest fault ${machine.arm_fault()} at pc 0x${(machine.arm_pc() >>> 0)
            .toString(16)
            .padStart(8, "0")}`,
        );
      }
      throw new Error(`unknown machine status ${status}`);
    }
    throw new Error("ARM step budget exceeded");
  } catch (error) {
    if (generation !== armGeneration) return;
    setStatus(statusEl, "error");
    showError(armErrorEl, error && error.message ? error.message : String(error));
  }
}

/* ── Wiring ────────────────────────────────────────────────────────────── */

toggleEl.addEventListener("click", toggleRendering);

if (inputFormEl) {
  inputFormEl.addEventListener("submit", (event) => {
    event.preventDefault();
    const value = inputEl.value.trim();
    if (!value) return;
    setStatus(statusEl, `sent ${JSON.stringify(value)} to the ARM guest`);
    sendLine(value);
    inputEl.value = "";
    inputEl.focus();
  });
}

window.addEventListener("pagehide", () => {
  armGeneration += 1;
  pauseRendering();
});

// Start both paths immediately; the sidecar is only driven when the guest
// publishes a `_spin:<index>` selection.
runArm();
ensureSidecar()
  .then(() => {
    if (!sidecarStatusEl.textContent.startsWith("playing")) {
      setStatus(sidecarStatusEl, "ready · waiting for the ARM selection");
    }
  })
  .catch((error) => {
    setStatus(sidecarStatusEl, "error");
    showError(sidecarErrorEl, error && error.message ? error.message : String(error));
  });
