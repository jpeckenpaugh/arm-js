#!/usr/bin/env node
// Browser smoke check for web/gpu.html.
//
// Serves web/ over local HTTP, launches headless Chrome, waits for both
// framebuffer cards, asserts the pinned hashes/dimensions, reads canvas pixels
// to prove something was actually drawn, and writes a screenshot.
//
//   node scripts/gpu-demo-browser-check.mjs [--out PATH]
//
// This is a local tool (it needs Chrome), not part of the Docker-free CI gate.

import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import net from "node:net";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const WEB = join(ROOT, "web");
const ARM_HASH = "0x09bf7db223e17525";
const HUMAN_SEQUENCE =
  "82020feb3d31751e9d35b9d3fc414b01b707db319fd55dc65ada1a9d65a2b496";

const args = process.argv.slice(2);
let outPath = join(tmpdir(), `arm-rs-gpu-demo-${Date.now()}.png`);
for (let i = 0; i < args.length; i += 1) {
  if (args[i] === "--out") outPath = resolve(args[++i]);
  else if (args[i] === "-h" || args[i] === "--help") {
    console.log("usage: node scripts/gpu-demo-browser-check.mjs [--out screenshot.png]");
    process.exit(0);
  } else throw new Error(`unknown argument: ${args[i]}`);
}

function chromePath() {
  const candidates = [
    process.env.CHROME,
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "google-chrome",
    "google-chrome-stable",
    "chromium",
    "chromium-browser",
  ].filter(Boolean);
  for (const candidate of candidates) {
    if (candidate.includes("/") && existsSync(candidate)) return candidate;
  }
  // PATH lookup for the short names.
  for (const name of ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"]) {
    const found = which(name);
    if (found) return found;
  }
  return null;
}

// Tiny `which` without spawning a shell.
function which(name) {
  for (const dir of (process.env.PATH || "").split(":")) {
    if (!dir) continue;
    const candidate = join(dir, name);
    if (existsSync(candidate)) return candidate;
  }
  return null;
}

function freePort() {
  return new Promise((resolvePort, reject) => {
    const server = net.createServer();
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolvePort(port));
    });
  });
}

function sleep(ms) {
  return new Promise((resolveSleep) => setTimeout(resolveSleep, ms));
}

async function waitHttp(url, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const response = await fetch(url);
      if (response.ok) return response;
    } catch (_) {
      /* server still starting */
    }
    await sleep(100);
  }
  throw new Error(`timed out waiting for ${url}`);
}

const chrome = chromePath();
if (!chrome) {
  console.error("gpu-demo-browser-check: Chrome/Chromium not found (set CHROME=...)");
  process.exit(2);
}

const port = await freePort();
const base = `http://127.0.0.1:${port}`;
const profile = mkdtempSync(join(tmpdir(), "arm-rs-gpu-demo-profile-"));
let server = null;
let browser = null;

function cleanup() {
  if (browser) browser.kill("SIGTERM");
  if (server) server.kill("SIGTERM");
  try {
    rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  } catch (_) {
    // Chrome may still be releasing its profile; a temp directory is harmless.
  }
}

try {
  server = spawn("python3", ["-m", "http.server", String(port), "--bind", "127.0.0.1"], {
    cwd: WEB,
    stdio: "ignore",
  });
  await waitHttp(`${base}/gpu.html`, 10_000);

  browser = spawn(
    chrome,
    [
      "--headless=new",
      "--disable-gpu",
      "--no-sandbox",
      "--hide-scrollbars",
      "--no-first-run",
      "--no-default-browser-check",
      "--remote-debugging-port=0",
      `--user-data-dir=${profile}`,
      "about:blank",
    ],
    { stdio: "ignore" },
  );

  const devtoolsFile = join(profile, "DevToolsActivePort");
  const devtoolsDeadline = Date.now() + 20_000;
  while (!existsSync(devtoolsFile)) {
    if (Date.now() > devtoolsDeadline) throw new Error("Chrome did not open a DevTools port");
    await sleep(100);
  }
  const cdpPort = readFileSync(devtoolsFile, "utf8").split("\n")[0].trim();

  const targets = await (await fetch(`http://127.0.0.1:${cdpPort}/json/list`)).json();
  const page = targets.find((target) => target.type === "page");
  if (!page) throw new Error("Chrome exposed no page target");
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((resolveOpen, reject) => {
    ws.onopen = resolveOpen;
    ws.onerror = reject;
  });

  let nextId = 1;
  const waiting = new Map();
  const errors = [];
  ws.onmessage = (event) => {
    const message = JSON.parse(event.data);
    if (message.id && waiting.has(message.id)) {
      const pending = waiting.get(message.id);
      waiting.delete(message.id);
      if (message.error) pending.reject(new Error(JSON.stringify(message.error)));
      else pending.resolve(message.result);
      return;
    }
    if (message.method === "Runtime.exceptionThrown") {
      const details = message.params.exceptionDetails || {};
      errors.push(
        `exception: ${details.text || (details.exception && details.exception.description) || "unknown"}`,
      );
    } else if (message.method === "Runtime.consoleAPICalled" && message.params.type === "error") {
      errors.push(
        `console.error: ${(message.params.args || [])
          .map((arg) => arg.value || arg.description || "")
          .join(" ")}`,
      );
    }
  };

  const send = (method, params = {}) =>
    new Promise((resolveSend, reject) => {
      const id = nextId++;
      waiting.set(id, { resolve: resolveSend, reject });
      ws.send(JSON.stringify({ id, method, params }));
    });

  async function evaluate(expression, awaitPromise = false) {
    const result = await send("Runtime.evaluate", {
      expression,
      returnByValue: true,
      awaitPromise,
    });
    if (result.exceptionDetails) {
      throw new Error(`evaluate failed: ${JSON.stringify(result.exceptionDetails)}`);
    }
    return result.result && result.result.value;
  }

  async function waitFor(expression, timeoutMs, label) {
    const deadline = Date.now() + timeoutMs;
    let last;
    while (Date.now() < deadline) {
      try {
        last = await evaluate(expression);
        if (last) return last;
      } catch (_) {
        /* navigation or module still loading */
      }
      await sleep(150);
    }
    throw new Error(`timed out waiting for ${label}; last=${JSON.stringify(last)}`);
  }

  await send("Page.enable");
  await send("Runtime.enable");
  await send("Emulation.setDeviceMetricsOverride", {
    width: 1200,
    height: 1500,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await send("Page.navigate", { url: `${base}/gpu.html` });
  await waitFor('document.readyState === "complete"', 15_000, "page load");

  await waitFor(
    'document.getElementById("arm-status").textContent.includes("frame presented")',
    45_000,
    "ARM guest frame",
  );
  await waitFor(
    `document.getElementById("human-sequence").textContent === "${HUMAN_SEQUENCE}"`,
    45_000,
    "Human sequence hash",
  );

  const observed = await evaluate(`(() => {
    const stats = (id) => {
      const canvas = document.getElementById(id);
      const data = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height).data;
      let nonZero = 0;
      let opaque = 0;
      let sum = 0;
      for (let i = 0; i < data.length; i += 4) {
        if (data[i] || data[i + 1] || data[i + 2] || data[i + 3]) nonZero += 1;
        if (data[i + 3] === 255) opaque += 1;
        sum = (sum + data[i] * 3 + data[i + 1] * 5 + data[i + 2] * 7 + data[i + 3]) >>> 0;
      }
      return { width: canvas.width, height: canvas.height, nonZero, opaque, sum };
    };
    return {
      arm: stats("arm-canvas"),
      human: stats("human-canvas"),
      armHash: document.getElementById("arm-hash").textContent,
      armVerdict: document.getElementById("arm-verdict").textContent,
      armDims: document.getElementById("arm-dims").textContent,
      humanHash: document.getElementById("human-hash").textContent,
      humanSequence: document.getElementById("human-sequence").textContent,
      humanVerdict: document.getElementById("human-verdict").textContent,
      humanDims: document.getElementById("human-dims").textContent,
      armError: document.getElementById("arm-error").hidden
        ? ""
        : document.getElementById("arm-error").textContent,
      humanError: document.getElementById("human-error").hidden
        ? ""
        : document.getElementById("human-error").textContent,
    };
  })()`);

  const failures = [];
  const check = (condition, message) => {
    if (!condition) failures.push(message);
  };

  check(observed.armHash === ARM_HASH, `ARM hash ${observed.armHash}, expected ${ARM_HASH}`);
  check(/match/.test(observed.armVerdict), `ARM verdict: ${observed.armVerdict}`);
  check(observed.arm.width === 128 && observed.arm.height === 128, `ARM canvas ${observed.arm.width}x${observed.arm.height}`);
  check(observed.arm.nonZero === 128 * 128, `ARM canvas has ${observed.arm.nonZero} non-zero pixels`);
  check(observed.arm.opaque > 0, "ARM canvas is fully transparent");
  check(/128 × 128/.test(observed.armDims), `ARM dimensions: ${observed.armDims}`);

  check(
    observed.humanSequence === HUMAN_SEQUENCE,
    `Human sequence ${observed.humanSequence}, expected ${HUMAN_SEQUENCE}`,
  );
  check(/^[0-9a-f]{64}$/.test(observed.humanHash), `Human frame hash: ${observed.humanHash}`);
  check(/match/.test(observed.humanVerdict), `Human verdict: ${observed.humanVerdict}`);
  check(observed.human.width === 320 && observed.human.height === 320, `Human canvas ${observed.human.width}x${observed.human.height}`);
  check(observed.human.nonZero > 5_000, `Human canvas has only ${observed.human.nonZero} non-zero pixels`);
  check(observed.human.nonZero < 320 * 320, `Human canvas is not transparent around the model (${observed.human.nonZero} pixels)`);
  check(/320 × 320/.test(observed.humanDims), `Human dimensions: ${observed.humanDims}`);
  check(!observed.armError, `ARM error: ${observed.armError}`);
  check(!observed.humanError, `Human error: ${observed.humanError}`);
  check(errors.length === 0, `browser errors: ${errors.join(" | ")}`);

  const shot = await send("Page.captureScreenshot", {
    format: "png",
    fromSurface: true,
    captureBeyondViewport: true,
  });
  writeFileSync(outPath, Buffer.from(shot.data, "base64"));

  // Responsive check: the two cards stack and the page must not overflow.
  await send("Emulation.setDeviceMetricsOverride", {
    width: 390,
    height: 844,
    deviceScaleFactor: 1,
    mobile: true,
  });
  await send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
  await sleep(250);
  const mobile = await evaluate(`(() => ({
    innerWidth: window.innerWidth,
    scrollWidth: document.documentElement.scrollWidth,
    cards: [...document.querySelectorAll('.gpu-card')].map((card) => card.getBoundingClientRect().width)
  }))()`);
  check(
    mobile.scrollWidth <= mobile.innerWidth,
    `phone layout overflows: scrollWidth ${mobile.scrollWidth} > innerWidth ${mobile.innerWidth}`,
  );
  check(mobile.cards.length === 2, `phone layout has ${mobile.cards.length} cards`);
  check(
    mobile.cards.every((width) => width <= mobile.innerWidth),
    `phone cards exceed viewport: ${mobile.cards.join(", ")}`,
  );
  const phonePath = outPath.replace(/\.png$/i, "-phone.png");
  const phoneShot = await send("Page.captureScreenshot", {
    format: "png",
    fromSurface: true,
    captureBeyondViewport: true,
  });
  writeFileSync(phonePath, Buffer.from(phoneShot.data, "base64"));

  // The existing terminal page remains intact and links to the GPU demo.
  await send("Page.navigate", { url: `${base}/` });
  await waitFor('document.readyState === "complete"', 15_000, "terminal page load");
  const terminal = await evaluate(`(() => ({
    innerWidth: window.innerWidth,
    scrollWidth: document.documentElement.scrollWidth,
    gpuLink: !!document.querySelector('a[href="./gpu.html"]'),
    terminal: !!document.getElementById("terminal"),
    actions: !!document.getElementById("actions")
  }))()`);
  check(terminal.terminal && terminal.actions, "terminal appliance controls are missing");
  check(terminal.gpuLink, "terminal page has no link to gpu.html");
  check(
    terminal.scrollWidth <= terminal.innerWidth,
    `terminal page overflows at 390px: scrollWidth ${terminal.scrollWidth} > innerWidth ${terminal.innerWidth}`,
  );

  if (failures.length) {
    console.error("gpu-demo-browser-check: FAIL");
    for (const failure of failures) console.error(`  - ${failure}`);
    process.exitCode = 1;
  } else {
    console.log(`[gpu-demo] arm ${observed.arm.width}x${observed.arm.height} hash=${observed.armHash}`);
    console.log(
      `[gpu-demo] human ${observed.human.width}x${observed.human.height} frame=${observed.humanHash}`,
    );
    console.log(`[gpu-demo] human sequence=${observed.humanSequence}`);
    console.log(`[gpu-demo] screenshot=${outPath}`);
  }
  ws.close();
} finally {
  cleanup();
}
process.exit(process.exitCode || 0);
