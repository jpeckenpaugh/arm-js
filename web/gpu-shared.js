// Shared wasm framebuffer helpers for the arm-rs GPU pages.
//
// Both web/gpu.html (ARM guest 128×128 + Human sidecar card) and web/spin.html
// (ARM-selected 3D workload sidecar) copy RGBA8 frames out of wasm memory and
// hash them here. Keeping the helpers in one module avoids two subtly different
// blitters.

export function u8(memory, ptr, len) {
  const start = ptr >>> 0;
  const count = len >>> 0;
  if (start + count > memory.buffer.byteLength) {
    throw new Error(
      `wasm range 0x${start.toString(16)}+${count}B is outside ${memory.buffer.byteLength}B memory`,
    );
  }
  return new Uint8Array(memory.buffer, start, count);
}

export function fnv1a64(bytes) {
  let hash = 0xcbf29ce484222325n;
  for (const byte of bytes) {
    hash ^= BigInt(byte);
    hash = BigInt.asUintN(64, hash * 0x100000001b3n);
  }
  return hash;
}

export function hex64(value) {
  return `0x${value.toString(16).padStart(16, "0")}`;
}

export function hexBytes(bytes) {
  let text = "";
  for (const byte of bytes) text += byte.toString(16).padStart(2, "0");
  return text;
}

export function stripAnsi(text) {
  return text.replace(/\x1b\[[0-9;?]*[ -/]*[@-~]/g, "").replace(/\x1b\][^\x07]*\x07/g, "");
}

export function yieldToPage() {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

export async function sha256Hex(bytes) {
  const subtle = globalThis.crypto && globalThis.crypto.subtle;
  if (!subtle) {
    throw new Error(
      "Web Crypto SHA-256 is unavailable; serve this page over http://localhost or https://",
    );
  }
  const digest = await subtle.digest("SHA-256", bytes);
  return hexBytes(new Uint8Array(digest));
}

// Copy the RGBA8 framebuffer into the canvas. ImageData takes its own copy, so
// a later wasm memory growth or guest write cannot alias the displayed frame.
export function blit(canvas, memory, ptr, len, width, height, label) {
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
