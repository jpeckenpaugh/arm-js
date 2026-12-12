// GPU framebuffer demo.
//
// Two independent paths, deliberately not conflated:
//
//   ARM card   — real freestanding ARM guest on the wasm32 A32 machine. The
//                guest selects menu item 10 and submits a 128×128 RGBA8 frame
//                through syscall 400. We only copy the guest framebuffer and
//                read the hash exported by arm-wasm.
//
//   Human card — the published ldlt-gpu-web host sidecar. It renders the
//                Human-in-the-Loop model spin at 320×320; this is host GPU
//                rendering, not ARM guest rendering.

const ARM_WIDTH = 128;
const ARM_HEIGHT = 128;
const ARM_BYTES = ARM_WIDTH * ARM_HEIGHT * 4;
const ARM_EXPECTED = 0x09bf7db223e17525n;
const ARM_EXPECTED_TEXT = "0x09bf7db223e17525";

const HUMAN_MODEL = 2; // registry order: gem, npu, human, buddha
const HUMAN_WIDTH = 320;
const HUMAN_HEIGHT = 320;
const HUMAN_BYTES = HUMAN_WIDTH * HUMAN_HEIGHT * 4;
const HUMAN_FRAMES = 50;
const HUMAN_INTERVAL_MS = 100;
const HUMAN_EXPECTED =
  "82020feb3d31751e9d35b9d3fc414b01b707db319fd55dc65ada1a9d65a2b496";

const armCanvas = document.getElementById("arm-canvas");
const armStatus = document.getElementById("arm-status");
const armDims = document.getElementById("arm-dims");
const armHash = document.getElementById("arm-hash");
const armVerdict = document.getElementById("arm-verdict");
const armRunButton = document.getElementById("arm-run");
const armError = document.getElementById("arm-error");

const humanCanvas = document.getElementById("human-canvas");
const humanStatus = document.getElementById("human-status");
const humanDims = document.getElementById("human-dims");
const humanHash = document.getElementById("human-hash");
const humanSequence = document.getElementById("human-sequence");
const humanVerdict = document.getElementById("human-verdict");
const humanCounter = document.getElementById("human-counter");
const humanToggle = document.getElementById("human-toggle");
const humanError = document.getElementById("human-error");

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

function verdict(element, ok, text) {
  element.textContent = text;
  element.classList.toggle("gpu-verdict-match", ok === true);
  element.classList.toggle("gpu-verdict-mismatch", ok === false);
}

function stripAnsi(text) {
  return text.replace(/\x1b\[[0-9;?]*[ -/]*[@-~]/g, "").replace(/\x1b\][^\x07]*\x07/g, "");
}

function u8(memory, ptr, len) {
  const start = ptr >>> 0;
  const count = len >>> 0;
  if (start + count > memory.buffer.byteLength) {
    throw new Error(
      `wasm range 0x${start.toString(16)}+${count}B is outside ${memory.buffer.byteLength}B memory`,
    );
  }
  return new Uint8Array(memory.buffer, start, count);
}

function fnv1a64(bytes) {
  let hash = 0xcbf29ce484222325n;
  for (const byte of bytes) {
    hash ^= BigInt(byte);
    hash = BigInt.asUintN(64, hash * 0x100000001b3n);
  }
  return hash;
}

function hex64(value) {
  return `0x${value.toString(16).padStart(16, "0")}`;
}

function hexBytes(bytes) {
  let text = "";
  for (const byte of bytes) text += byte.toString(16).padStart(2, "0");
  return text;
}

function yieldToPage() {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

// Copy the RGBA8 framebuffer into the canvas. ImageData takes its own copy, so
// a later wasm memory growth or guest write cannot alias the displayed frame.
function blit(canvas, memory, ptr, len, width, height, label) {
  const need = width * height * 4;
  if (width <= 0 || height <= 0) {
    throw new Error(`${label}: zero frame dimensions ${width}×${height}`);
  }
  if (len < need) {
    throw new Error(`${label}: framebuffer is ${len}B, expected ${need}B for ${width}×${height}`);
  }
  if (canvas.width !== width) canvas.width = width;
  if (canvas.height !== height) canvas.height = height;
  const source = new Uint8ClampedArray(u8(memory, ptr, need));
  const image = new ImageData(source, width, height);
  const context = canvas.getContext("2d", { alpha: true });
  if (!context) throw new Error(`${label}: 2D canvas context unavailable`);
  context.putImageData(image, 0, 0);
  return need;
}

/* ── ARM guest 128×128 ─────────────────────────────────────────────────── */

let armAssetsPromise = null;

async function fetchArmAssets() {
  const [wasmResponse, elfResponse] = await Promise.all([
    fetch("./arm-machine.wasm", { cache: "no-cache" }),
    fetch("./game-appliance.elf", { cache: "no-cache" }),
  ]);
  if (!wasmResponse.ok) throw new Error(`arm-machine.wasm: HTTP ${wasmResponse.status}`);
  if (!elfResponse.ok) throw new Error(`game-appliance.elf: HTTP ${elfResponse.status}`);
  return {
    wasm: await wasmResponse.arrayBuffer(),
    elf: new Uint8Array(await elfResponse.arrayBuffer()),
  };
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

let armGeneration = 0;

async function runArmDemo() {
  const generation = ++armGeneration;
  armRunButton.disabled = true;
  armRunButton.textContent = "Running…";
  clearError(armError);
  verdict(armVerdict, null, "—");
  armHash.textContent = "—";
  armDims.textContent = "128 × 128 RGBA8";
  setStatus(armStatus, "loading wasm machine…");

  try {
    const assets = await armAssets();
    if (generation !== armGeneration) return;

    setStatus(armStatus, "instantiating arm-wasm…");
    const { instance } = await WebAssembly.instantiate(assets.wasm, {});
    if (generation !== armGeneration) return;
    const machine = instance.exports;
    const memory = machine.memory;
    if (!(memory instanceof WebAssembly.Memory)) {
      throw new Error("arm-machine.wasm does not export memory");
    }
    if (machine.arm_abi_version() !== 1) {
      throw new Error(`arm-wasm ABI ${machine.arm_abi_version()}, expected 1`);
    }
    if (machine.arm_gpu_available() !== 1) {
      throw new Error("arm-wasm reports the GPU device is unavailable");
    }

    const elf = assets.elf;
    if (elf.length > (machine.arm_elf_cap() >>> 0)) {
      throw new Error(`ELF ${elf.length}B exceeds staging ${machine.arm_elf_cap() >>> 0}B`);
    }
    u8(memory, machine.arm_elf_ptr(), elf.length).set(elf);
    const loaded = machine.arm_load(elf.length);
    if (loaded !== 0) throw new Error(`arm_load failed (${loaded})`);

    setStatus(armStatus, "booting guest · selecting menu item 10…");

    let fedMenuChoice = false;
    let presented = false;
    let output = "";
    let seq = 0;
    const deadline = performance.now() + 45_000;

    for (let guard = 0; guard < 200_000; guard += 1) {
      if (generation !== armGeneration) return;
      if (performance.now() > deadline) {
        throw new Error("timed out waiting for the guest to present a GPU frame");
      }

      const status = machine.arm_run(2_000_000) | 0;

      const outLen = machine.arm_out_len() >>> 0;
      if (outLen !== 0) {
        output = (output + decoder.decode(u8(memory, machine.arm_out_ptr(), outLen))).slice(-8000);
        machine.arm_out_clear();
      }

      seq = machine.arm_gpu_present_seq() >>> 0;
      if (seq > 0) {
        presented = true;
        break;
      }

      if (status === 0 || status === 4) {
        await yieldToPage();
        continue;
      }

      if (status === 1) {
        // The appliance menu is line-oriented. Feed the two-digit GPU choice
        // once; the gate stops before the demo's final "Press Enter" prompt.
        if (!fedMenuChoice) {
          fedMenuChoice = true;
          const chunk = encoder.encode("10\n");
          if (chunk.length > (machine.arm_in_cap() >>> 0)) {
            throw new Error(`input ${chunk.length}B exceeds guest staging`);
          }
          u8(memory, machine.arm_in_ptr(), chunk.length).set(chunk);
          const pushed = machine.arm_in_push(chunk.length);
          if (pushed !== 0) throw new Error(`arm_in_push failed (${pushed})`);
          setStatus(armStatus, "guest accepted menu item 10 · rendering…");
          continue;
        }
        throw new Error(
          `guest asked for input before presenting a frame\n${stripAnsi(output).slice(-1200)}`,
        );
      }

      if (status === 2) {
        throw new Error(`guest exited (${machine.arm_exit_code()}) before presenting a frame`);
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

    if (!presented) throw new Error("guest did not present a GPU frame");

    const width = machine.arm_gpu_fb_width() >>> 0;
    const height = machine.arm_gpu_fb_height() >>> 0;
    const ptr = machine.arm_gpu_fb_ptr() >>> 0;
    const len = machine.arm_gpu_fb_len() >>> 0;

    if (width !== ARM_WIDTH || height !== ARM_HEIGHT) {
      throw new Error(`guest frame is ${width}×${height}, expected ${ARM_WIDTH}×${ARM_HEIGHT}`);
    }
    if (len !== ARM_BYTES) {
      throw new Error(`guest framebuffer is ${len}B, expected ${ARM_BYTES}B`);
    }
    if (ptr === 0) throw new Error("guest framebuffer pointer is null");

    blit(armCanvas, memory, ptr, len, width, height, "ARM guest");
    const frameBytes = u8(memory, ptr, len);
    const localHash = fnv1a64(frameBytes);
    const exportedRaw = machine.arm_gpu_fnv1a64();
    const exportedHash = typeof exportedRaw === "bigint" ? exportedRaw : BigInt(exportedRaw);

    armHash.textContent = hex64(exportedHash);
    armDims.textContent = `${width} × ${height} RGBA8 · ${len} bytes · present seq ${seq}`;

    const ok = exportedHash === ARM_EXPECTED && localHash === ARM_EXPECTED;
    verdict(
      armVerdict,
      ok,
      ok
        ? `match · frame and exported hash equal ${ARM_EXPECTED_TEXT}`
        : `mismatch · expected ${ARM_EXPECTED_TEXT}`,
    );
    if (exportedHash !== localHash) {
      throw new Error(
        `exported hash ${hex64(exportedHash)} disagrees with framebuffer ${hex64(localHash)}`,
      );
    }
    if (!ok) {
      throw new Error(`guest frame hash ${hex64(localHash)}, expected ${ARM_EXPECTED_TEXT}`);
    }
    setStatus(armStatus, `frame presented · seq ${seq} · 128×128 guest framebuffer`);
  } catch (error) {
    if (generation !== armGeneration) return;
    setStatus(armStatus, "error");
    showError(armError, error && error.message ? error.message : String(error));
  } finally {
    if (generation === armGeneration) {
      armRunButton.disabled = false;
      armRunButton.textContent = "Run again";
    }
  }
}

/* ── Human-in-the-Loop host sidecar 320×320 ────────────────────────────── */

async function sha256Hex(bytes) {
  const subtle = globalThis.crypto && globalThis.crypto.subtle;
  if (!subtle) {
    throw new Error(
      "Web Crypto SHA-256 is unavailable; serve this page over http://localhost or https://",
    );
  }
  const digest = await subtle.digest("SHA-256", bytes);
  return hexBytes(new Uint8Array(digest));
}

let human = null;

function humanRenderFrame(frame, record) {
  const state = human;
  if (!state) throw new Error("host sidecar is not loaded");
  const machine = state.machine;
  const rc = machine.gpu_run_spin(HUMAN_MODEL, frame) | 0;
  if (rc !== 0) {
    throw new Error(`gpu_run_spin(${HUMAN_MODEL}, ${frame}) returned ${rc}`);
  }

  const memory = machine.memory;
  const width = machine.gpu_frame_width() >>> 0;
  const height = machine.gpu_frame_height() >>> 0;
  const ptr = machine.gpu_frame_ptr() >>> 0;
  const len = machine.gpu_frame_len() >>> 0;
  if (width !== HUMAN_WIDTH || height !== HUMAN_HEIGHT) {
    throw new Error(`sidecar frame is ${width}×${height}, expected ${HUMAN_WIDTH}×${HUMAN_HEIGHT}`);
  }
  if (len < HUMAN_BYTES) {
    throw new Error(`sidecar framebuffer is ${len}B, expected ${HUMAN_BYTES}B`);
  }

  blit(humanCanvas, memory, ptr, len, width, height, "host sidecar");

  // Copy before the next frame overwrites the shared sidecar buffer.
  const frameBytes = new Uint8Array(u8(memory, ptr, HUMAN_BYTES));
  if (record) state.chunks.push(frameBytes);

  const hashLen = machine.gpu_hash_len() >>> 0;
  const hashPtr = machine.gpu_hash_ptr() >>> 0;
  const hashText = hashLen ? decoder.decode(u8(memory, hashPtr, hashLen)).trim() : "";
  humanHash.textContent = hashText || "—";
  humanDims.textContent = `${width} × ${height} RGBA8 · ${HUMAN_BYTES} bytes · model ${HUMAN_MODEL}`;
  humanCounter.textContent = `frame ${frame + 1} / ${HUMAN_FRAMES} · cycle ${state.cycle}`;
  return frameBytes;
}

async function finishHumanSequence(chunks, cycle) {
  let total = 0;
  for (const chunk of chunks) total += chunk.length;
  if (total !== HUMAN_FRAMES * HUMAN_BYTES) {
    showError(humanError, `sequence has ${total}B, expected ${HUMAN_FRAMES * HUMAN_BYTES}B`);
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
    humanSequence.textContent = digest;
    const ok = digest === HUMAN_EXPECTED;
    verdict(
      humanVerdict,
      ok,
      ok ? `match · full 50-frame loop ${cycle}` : `mismatch · expected ${HUMAN_EXPECTED}`,
    );
  } catch (error) {
    humanSequence.textContent = "SHA-256 failed";
    verdict(humanVerdict, false, "sequence hash unavailable");
    showError(humanError, error && error.message ? error.message : String(error));
  }
}

function humanTick() {
  const state = human;
  if (!state || !state.playing) return;
  try {
    const frame = state.frame;
    humanRenderFrame(frame, true);
    state.frame = (frame + 1) % HUMAN_FRAMES;
    if (state.frame === 0) {
      state.cycle += 1;
      const chunks = state.chunks;
      state.chunks = [];
      const cycle = state.cycle;
      setStatus(humanStatus, `playing · verifying loop ${cycle}…`);
      finishHumanSequence(chunks, cycle).then(() => {
        if (state.playing) setStatus(humanStatus, "playing · host sidecar · 10 fps");
      });
    }
  } catch (error) {
    pauseHuman();
    setStatus(humanStatus, "error");
    showError(humanError, error && error.message ? error.message : String(error));
  }
}

function startHuman() {
  const state = human;
  if (!state || state.playing) return;
  clearError(humanError);
  state.playing = true;
  state.timer = setInterval(humanTick, HUMAN_INTERVAL_MS);
  humanToggle.textContent = "Pause";
  humanToggle.setAttribute("aria-pressed", "true");
  setStatus(humanStatus, "playing · host sidecar · 10 fps");
}

function pauseHuman() {
  const state = human;
  if (!state) return;
  state.playing = false;
  if (state.timer !== null) {
    clearInterval(state.timer);
    state.timer = null;
  }
  humanToggle.textContent = "Play";
  humanToggle.setAttribute("aria-pressed", "false");
  if (humanStatus.textContent !== "error") setStatus(humanStatus, "paused");
}

function toggleHuman() {
  const state = human;
  if (!state) return;
  if (state.playing) pauseHuman();
  else startHuman();
}

async function setupHuman() {
  setStatus(humanStatus, "loading host sidecar…");
  try {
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
    if ((machine.gpu_spin_models() >>> 0) <= HUMAN_MODEL) {
      throw new Error(`sidecar has no model ${HUMAN_MODEL}`);
    }
    if ((machine.gpu_spin_frames() >>> 0) < HUMAN_FRAMES) {
      throw new Error(`sidecar spin is ${machine.gpu_spin_frames() >>> 0} frames, expected ${HUMAN_FRAMES}`);
    }

    human = {
      machine,
      frame: 0,
      cycle: 0,
      chunks: [],
      playing: false,
      timer: null,
    };

    // Draw frame 0 immediately so the card is never an empty rectangle.
    humanRenderFrame(0, false);
    humanCounter.textContent = `frame 1 / ${HUMAN_FRAMES} · cycle 0`;
    setStatus(humanStatus, "ready · host sidecar · 10 fps");
    startHuman();
  } catch (error) {
    setStatus(humanStatus, "error");
    showError(humanError, error && error.message ? error.message : String(error));
    humanToggle.disabled = true;
  }
}

/* ── Wiring ────────────────────────────────────────────────────────────── */

armRunButton.addEventListener("click", () => {
  runArmDemo();
});
humanToggle.addEventListener("click", toggleHuman);

window.addEventListener("pagehide", () => {
  armGeneration += 1;
  if (human && human.timer !== null) {
    clearInterval(human.timer);
    human.timer = null;
    human.playing = false;
  }
});

runArmDemo();
setupHuman();
