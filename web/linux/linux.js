// Linux (3.19.8 or 4.19.325) on the Rust A32 core, compiled to wasm32.
//
// The wasm module owns the whole machine (64 MiB RAM, PL011, SP804, GIC) and
// the Lodolite terminal. This file only:
//   1. selects a kernel asset set from ?kernel= and the header selector,
//   2. copies the three boot blobs into the module's staging buffer,
//   3. schedules bounded `linux_run` slices,
//   4. maps browser keys to bytes and blits the framebuffer.

const KERNELS = {
  "3.19": {
    label: "3.19.8",
    image: "Image-3.19.8.gz",
    dtb: "vexpress-armjs-3.19.dtb",
    initramfs: "initramfs-3.19.8.cpio.gz",
    initramfsBase: 0x00800000,
  },
  "4.19": {
    label: "4.19.325",
    image: "Image-4.19.325.gz",
    dtb: "vexpress-armjs-4.19.dtb",
    initramfs: "initramfs-4.19.325.cpio.gz",
    initramfsBase: 0x01000000,
  },
};

const DEFAULT_KERNEL = "3.19";
const hasKernel = (key) => Object.prototype.hasOwnProperty.call(KERNELS, key);
const requestedKernel = new URLSearchParams(location.search).get("kernel");
const KERNEL_KEY = hasKernel(requestedKernel) ? requestedKernel : DEFAULT_KERNEL;
const KERNEL = KERNELS[KERNEL_KEY];

const ASSETS = [
  { file: KERNEL.dtb, kind: 0, label: "DTB" },
  { file: KERNEL.image, kind: 1, label: "kernel", gunzip: true },
  { file: KERNEL.initramfs, kind: 2, label: "initramfs" },
];

const STATUS_BUDGET = 0;
const STATUS_FAULT = 3;

const canvas = document.getElementById("screen");
const ctx = canvas.getContext("2d");
const statusEl = document.getElementById("status");
const faultEl = document.getElementById("fault");
const perfEl = document.getElementById("perf");
const hintEl = document.getElementById("hint");
const reloadButton = document.getElementById("reload");
const kernelSelect = document.getElementById("kernel");
const versionEl = document.getElementById("version");

// Reflect the selected kernel in the title, heading, and selector.
document.title = `Linux ${KERNEL.label} on arm-rs (wasm32)`;
if (versionEl) versionEl.textContent = KERNEL.label;
if (kernelSelect) {
  kernelSelect.value = KERNEL_KEY;
  kernelSelect.addEventListener("change", () => {
    const key = hasKernel(kernelSelect.value) ? kernelSelect.value : DEFAULT_KERNEL;
    const url = new URL(location.href);
    if (key === DEFAULT_KERNEL) url.searchParams.delete("kernel");
    else url.searchParams.set("kernel", key);
    location.assign(url);
  });
}

const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: false });

let wasm = null;
let mem = null;
let fbW = 0;
let fbH = 0;
let image = null;

let running = false;
let chunk = 250_000;
let lastPerfAt = 0;
let lastPerfSteps = 0;
let focused = false;

let rafPending = false;
let idleTimer = 0;
let lastOutputAt = 0;
let lastInputAt = 0;
let lastOutputSeq = 0;

// When the shell is idle the guest spins in its kernel idle loop. Keep guest
// time roughly real-time (~1M steps/s) instead of pinning a core at 30M/s.
const IDLE_AFTER_MS = 2000;
const IDLE_STEP = 250_000;
const IDLE_DELAY_MS = 250;

reloadButton.addEventListener("click", () => location.reload());
canvas.addEventListener("focus", () => {
  focused = true;
  hintEl.classList.add("hidden");
});
canvas.addEventListener("blur", () => {
  focused = false;
  hintEl.classList.remove("hidden");
});
canvas.addEventListener("pointerdown", () => canvas.focus());

async function fetchBytes(url, label, onProgress) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${label}: HTTP ${response.status}`);

  // GitHub Pages gzips application/wasm, so `content-length` is the encoded
  // size while the browser hands back the decoded body. Never size the output
  // from that header; accumulate the chunks the stream actually yields.
  const total = response.headers.has("content-encoding")
    ? 0
    : Number(response.headers.get("content-length") || 0);

  if (!response.body) {
    const buf = new Uint8Array(await response.arrayBuffer());
    onProgress?.(buf.length, buf.length);
    return buf;
  }

  const reader = response.body.getReader();
  const chunks = [];
  let received = 0;
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    chunks.push(value);
    received += value.length;
    onProgress?.(received, total);
  }

  const out = new Uint8Array(received);
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.length;
  }
  return out;
}

// GitHub Pages serves the 3.19 Image as a static .gz (6.3 MB -> 3.2 MB),
// but a proxy that adds Content-Encoding may already have decoded it.
async function gunzip(bytes) {
  if (bytes.length < 2 || bytes[0] !== 0x1f || bytes[1] !== 0x8b) {
    return bytes; // already a raw kernel image
  }
  if (typeof DecompressionStream === "undefined") {
    throw new Error(
      "this browser cannot decompress the kernel; use Chrome 80+, Firefox 113+, or Safari 16.4+",
    );
  }
  const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip"));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

function setStatus(text, ready = false) {
  statusEl.textContent = text;
  statusEl.classList.toggle("ready", ready);
}

function bytesView(ptr, len) {
  return new Uint8Array(mem.buffer, ptr, len);
}

async function boot() {
  setStatus("loading machine…");
  const wasmBytes = await fetchBytes("./linux-machine.wasm", "wasm");
  const { instance } = await WebAssembly.instantiate(wasmBytes, {});
  wasm = instance.exports;
  mem = wasm.memory;
  if (!mem) throw new Error("wasm module did not export memory");

  // The 3.19 initramfs sits at 8 MiB; 4.19 needs 16 MiB for a larger Image.
  // Tell the module before any blob is loaded.
  if (typeof wasm.linux_set_initramfs_base === "function") {
    const rc = wasm.linux_set_initramfs_base(KERNEL.initramfsBase);
    if (rc !== 0) {
      throw new Error(`linux_set_initramfs_base(0x${KERNEL.initramfsBase.toString(16)}) returned ${rc}`);
    }
  } else if (KERNEL.initramfsBase !== KERNELS[DEFAULT_KERNEL].initramfsBase) {
    throw new Error("wasm module has no linux_set_initramfs_base export");
  }

  const assetPtr = wasm.linux_asset_ptr();
  const assetCap = wasm.linux_asset_cap();

  for (const asset of ASSETS) {
    let bytes = await fetchBytes(asset.file, asset.label, (done, total) => {
      setStatus(
        total
          ? `loading ${asset.label}… ${Math.floor((done / total) * 100)}%`
          : `loading ${asset.label}… ${(done / 1048576).toFixed(1)} MB`,
      );
    });
    if (asset.gunzip) {
      setStatus(`unpacking ${asset.label}…`);
      bytes = await gunzip(bytes);
    }
    if (bytes.length > assetCap) {
      throw new Error(`${asset.label} is ${bytes.length} bytes (cap ${assetCap})`);
    }
    bytesView(assetPtr, bytes.length).set(bytes);
    const rc = wasm.linux_load(asset.kind, bytes.length);
    if (rc !== 0) throw new Error(`${asset.label}: linux_load returned ${rc}`);
  }

  // Optional: a packed copy of the host share/ directory.  The local
  // `make linux-wasm` writes web/linux/v9fs.bin; a deployed build without it
  // keeps the built-in DemoFs (README + hello.txt).
  if (typeof wasm.linux_share_cap === "function") {
    try {
      setStatus("loading /v9fs…");
      const bytes = await fetchBytes("./v9fs.bin", "v9fs");
      const cap = wasm.linux_share_cap();
      if (bytes.length > cap) {
        throw new Error(`v9fs bundle is ${bytes.length} bytes (cap ${cap})`);
      }
      bytesView(wasm.linux_share_ptr(), bytes.length).set(bytes);
      const loaded = wasm.linux_share_load(bytes.length);
      if (loaded !== 0) throw new Error(`linux_share_load returned ${loaded}`);
    } catch (err) {
      console.info(`v9fs bundle not loaded: ${err.message}`);
    }
  }

  const rc = wasm.linux_boot();
  if (rc !== 0) throw new Error(`linux_boot returned ${rc}`);

  fbW = wasm.term_fb_width();
  fbH = wasm.term_fb_height();
  canvas.width = fbW;
  canvas.height = fbH;
  image = ctx.createImageData(fbW, fbH);
  ctx.fillStyle = "#101216";
  ctx.fillRect(0, 0, fbW, fbH);

  canvas.focus();
  running = true;
  lastOutputAt = lastInputAt = performance.now();
  lastOutputSeq = 0;
  setStatus(`booting Linux ${KERNEL.label}…`);
  schedule();

  // Cursor blink, independent of guest output.
  let phase = false;
  setInterval(() => {
    if (!running) return;
    phase = !phase;
    wasm.term_blink(phase ? 1 : 0);
    blit();
  }, 530);
}

function blit() {
  if (!wasm || !running) return;
  if (!wasm.term_render()) return;
  const pixels = new Uint8ClampedArray(mem.buffer, wasm.term_fb_ptr(), fbW * fbH * 4);
  image.data.set(pixels);
  ctx.putImageData(image, 0, 0);
}

function schedule() {
  if (!running || rafPending) return;
  rafPending = true;
  requestAnimationFrame(() => {
    rafPending = false;
    pump();
  });
}

function wake() {
  if (idleTimer) {
    clearTimeout(idleTimer);
    idleTimer = 0;
  }
  schedule();
}

function pump() {
  if (!running) return;
  const frameStart = performance.now();

  const seq = wasm.linux_output_seq();
  if (seq !== lastOutputSeq) {
    lastOutputSeq = seq;
    lastOutputAt = frameStart;
  }

  if (
    frameStart - lastOutputAt > IDLE_AFTER_MS &&
    frameStart - lastInputAt > IDLE_AFTER_MS
  ) {
    wasm.linux_run(IDLE_STEP);
    blit();
    report(STATUS_BUDGET);
    idleTimer = setTimeout(() => {
      idleTimer = 0;
      schedule();
    }, IDLE_DELAY_MS);
    return;
  }

  let slices = 0;
  let status = STATUS_BUDGET;

  do {
    const t0 = performance.now();
    status = wasm.linux_run(chunk);
    const dt = Math.max(0.05, performance.now() - t0);
    // Aim each slice at ~8 ms so typing stays responsive.
    if (slices < 2) {
      chunk = Math.min(4_000_000, Math.max(20_000, Math.round(chunk * (8 / dt))));
    }
    slices += 1;
    if (status === STATUS_FAULT) break;
  } while (performance.now() - frameStart < 11 && slices < 400);

  blit();
  report(status);

  if (status === STATUS_FAULT) {
    running = false;
    const code = wasm.linux_fault();
    faultEl.textContent = `guest fault ${code} at pc 0x${wasm.linux_pc().toString(16)}`;
    setStatus("stopped");
    return;
  }

  schedule();
}

function report(status) {
  const steps = wasm.linux_steps();
  const now = performance.now();
  if (now - lastPerfAt > 250) {
    const dps = lastPerfAt ? steps - lastPerfSteps : 0;
    const rate = lastPerfAt ? (dps / ((now - lastPerfAt) / 1000)) / 1e6 : 0;
    perfEl.textContent = `${(steps / 1e6).toFixed(1)}M steps · ${rate.toFixed(1)}M/s`;
    lastPerfAt = now;
    lastPerfSteps = steps;
  }
  if (status === STATUS_BUDGET && steps > 1_000_000) {
    setStatus("running · click the terminal and type", true);
  }
}

function send(bytes) {
  if (!running || !bytes || bytes.length === 0) return;
  const cap = wasm.scratch_cap();
  if (bytes.length > cap) bytes = bytes.subarray(0, cap);
  bytesView(wasm.scratch_ptr(), bytes.length).set(bytes);
  wasm.term_input(bytes.length);
  lastInputAt = performance.now();
  wake();
}

function keyToBytes(event) {
  const { key, ctrlKey, altKey, metaKey } = event;
  if (metaKey) return null;

  if (ctrlKey && !altKey && key.length === 1) {
    const code = key.toUpperCase().charCodeAt(0);
    if (code >= 0x40 && code <= 0x5f) {
      // Ctrl+Space, Ctrl+@ etc. collapse to 0; keep the common letters.
      return Uint8Array.of(code === 0x40 ? 0x00 : code - 0x40);
    }
    if (key === " ") return Uint8Array.of(0x00);
  }

  switch (key) {
    case "Enter":
      return Uint8Array.of(0x0d);
    case "Backspace":
      return Uint8Array.of(0x7f);
    case "Tab":
      return Uint8Array.of(0x09);
    case "Escape":
      return Uint8Array.of(0x1b);
    case "ArrowUp":
      return encoder.encode("\x1b[A");
    case "ArrowDown":
      return encoder.encode("\x1b[B");
    case "ArrowRight":
      return encoder.encode("\x1b[C");
    case "ArrowLeft":
      return encoder.encode("\x1b[D");
    case "Home":
      return encoder.encode("\x1b[H");
    case "End":
      return encoder.encode("\x1b[F");
    case "PageUp":
      return encoder.encode("\x1b[5~");
    case "PageDown":
      return encoder.encode("\x1b[6~");
    case "Delete":
      return encoder.encode("\x1b[3~");
    case "Insert":
      return encoder.encode("\x1b[2~");
    default:
      break;
  }

  if (key.length === 1) {
    if (altKey) return encoder.encode(`\x1b${key}`);
    return encoder.encode(key);
  }
  return null;
}

window.addEventListener("keydown", (event) => {
  if (!running) return;
  if (event.target instanceof HTMLInputElement) return;
  const bytes = keyToBytes(event);
  if (!bytes) return;
  event.preventDefault();
  if (!focused && event.target !== canvas) canvas.focus();
  send(bytes);
});

window.addEventListener("paste", (event) => {
  if (!running) return;
  const text = event.clipboardData?.getData("text");
  if (!text) return;
  event.preventDefault();
  const bytes = encoder.encode(text);
  const cap = wasm.scratch_cap();
  const trimmed = bytes.length > cap ? bytes.subarray(0, cap) : bytes;
  bytesView(wasm.scratch_ptr(), trimmed.length).set(trimmed);
  wasm.term_paste(trimmed.length);
});

boot().catch((error) => {
  console.error(error);
  running = false;
  setStatus("failed to start");
  faultEl.textContent = String(error.message || error);
});
