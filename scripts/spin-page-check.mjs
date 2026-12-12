#!/usr/bin/env node
// Browser smoke check for web/spin.html.
//
// Serves web/ over local HTTP, launches headless Chrome, waits for the real ARM
// guest to auto-select Gem, then clicks Human-in-the-Loop. Asserts the guest
// menu item 11 and four `_spin:` selections reached the page, the pinned
// 50-frame Human sequence, canvas pixels, model switching, and the responsive
// layout. Writes a screenshot.
//
//   node scripts/spin-page-check.mjs [--out PATH]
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

const GEM_SEQUENCE =
  "5c70c72f32b2b503705eb522fe1470e2f66f8792408edb908291530447b951e7";
const HUMAN_SEQUENCE =
  "82020feb3d31751e9d35b9d3fc414b01b707db319fd55dc65ada1a9d65a2b496";

const args = process.argv.slice(2);
let outPath = join(tmpdir(), `arm-rs-spin-page-${Date.now()}.png`);
for (let i = 0; i < args.length; i += 1) {
  if (args[i] === "--out") outPath = resolve(args[++i]);
  else if (args[i] === "-h" || args[i] === "--help") {
    console.log("usage: node scripts/spin-page-check.mjs [--out screenshot.png]");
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
  console.error("spin-page-check: Chrome/Chromium not found (set CHROME=...)");
  process.exit(2);
}

const port = await freePort();
const base = `http://127.0.0.1:${port}`;
const profile = mkdtempSync(join(tmpdir(), "arm-rs-spin-page-profile-"));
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
  await waitHttp(`${base}/spin.html`, 10_000);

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
  await send("Page.navigate", { url: `${base}/spin.html` });
  await waitFor('document.readyState === "complete"', 15_000, "page load");

  // The guest menu has four model shortcuts after auto-navigating to item 11.
  await waitFor(
    'document.querySelectorAll("#spin-models button[data-model]").length === 4',
    45_000,
    "four guest model shortcuts",
  );
  await waitFor(
    'document.getElementById("spin-input") && !document.getElementById("spin-input").disabled',
    10_000,
    "ARM input enabled",
  );

  async function sendArmInput(value) {
    await evaluate(`(() => {
      const input = document.getElementById("spin-input");
      input.value = ${JSON.stringify(value)};
      input.form.requestSubmit();
    })()`);
  }

  // Drive the ARM guest the primary way: type menu item 1 and press Enter.
  await sendArmInput("1");
  await waitFor(
    'document.getElementById("spin-selection").textContent.includes("Gem (model 0)")',
    45_000,
    "Gem selected by ARM input",
  );
  await waitFor(
    `document.getElementById("spin-sequence").textContent === "${GEM_SEQUENCE}"`,
    45_000,
    "Gem sequence hash",
  );

  const gem = await evaluate(`(() => ({
    model: document.body.dataset.model,
    tokens: document.body.dataset.spinTokens || "",
    selection: document.getElementById("spin-selection").textContent,
    token: document.getElementById("spin-token").textContent,
    name: document.getElementById("spin-model-name").textContent,
    sequence: document.getElementById("spin-sequence").textContent,
    frameHash: document.getElementById("spin-frame-hash").textContent,
    verdict: document.getElementById("spin-verdict").textContent,
    log: document.getElementById("spin-guest-log").textContent,
    buttons: [...document.querySelectorAll("#spin-models button[data-model]")].map((button) => ({
      index: Number(button.dataset.model),
      name: button.querySelector(".spin-model-name").textContent,
    })),
  }))()`);

  // Switch to Human by typing menu item 3. Only the guest's `_spin:2` reply
  // may drive the sidecar.
  await sendArmInput("3");
  await waitFor(
    'document.getElementById("spin-selection").textContent.includes("Human-in-the-Loop (model 2)")',
    45_000,
    "Human selection from the ARM guest",
  );
  await waitFor(
    `document.getElementById("spin-sequence").textContent === "${HUMAN_SEQUENCE}"`,
    45_000,
    "Human sequence hash",
  );

  const human = await evaluate(`(() => {
    const canvas = document.getElementById("spin-canvas");
    const data = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height).data;
    let nonZero = 0;
    let opaque = 0;
    let sum = 0;
    for (let i = 0; i < data.length; i += 4) {
      if (data[i] || data[i + 1] || data[i + 2] || data[i + 3]) nonZero += 1;
      if (data[i + 3] === 255) opaque += 1;
      sum = (sum + data[i] * 3 + data[i + 1] * 5 + data[i + 2] * 7 + data[i + 3]) >>> 0;
    }
    return {
      model: document.body.dataset.model,
      tokens: document.body.dataset.spinTokens || "",
      selection: document.getElementById("spin-selection").textContent,
      token: document.getElementById("spin-token").textContent,
      name: document.getElementById("spin-model-name").textContent,
      sequence: document.getElementById("spin-sequence").textContent,
      frameHash: document.getElementById("spin-frame-hash").textContent,
      frame: document.getElementById("spin-frame").textContent,
      counter: document.getElementById("spin-counter").textContent,
      verdict: document.getElementById("spin-verdict").textContent,
      log: document.getElementById("spin-guest-log").textContent,
      width: canvas.width,
      height: canvas.height,
      nonZero,
      opaque,
      sum,
      armError: document.getElementById("spin-arm-error").hidden
        ? ""
        : document.getElementById("spin-arm-error").textContent,
      sidecarError: document.getElementById("spin-error").hidden
        ? ""
        : document.getElementById("spin-error").textContent,
    };
  })()`);

  const failures = [];
  const check = (condition, message) => {
    if (!condition) failures.push(message);
  };

  check(gem.buttons.length === 4, `Gem menu has ${gem.buttons.length} model buttons`);
  check(
    gem.buttons.map((button) => button.name).join(",") ===
      "Gem,NPU,Human-in-the-Loop,Buddha",
    `model button order: ${gem.buttons.map((button) => button.name).join(",")}`,
  );
  check(gem.selection.includes("Gem (model 0)"), `Gem selection: ${gem.selection}`);
  check(gem.token === "_spin:0", `Gem host token: ${gem.token}`);
  check(gem.sequence === GEM_SEQUENCE, `Gem sequence ${gem.sequence}, expected ${GEM_SEQUENCE}`);
  check(/match/.test(gem.verdict), `Gem verdict: ${gem.verdict}`);
  check(gem.tokens.includes("_spin:0"), `page did not record Gem token: ${gem.tokens}`);
  check(/^[0-9a-f]{64}$/.test(gem.frameHash), `Gem frame hash: ${gem.frameHash}`);
  check(/Gem/.test(gem.name), `Gem model label: ${gem.name}`);
  check(/3D Workloads/.test(gem.log), "guest log does not show the 3D Workloads menu");
  check(
    gem.log.includes("3D Workloads") && gem.log.includes("Choose"),
    `guest log does not show an input prompt: ${gem.log.slice(-300)}`,
  );

  check(human.selection.includes("Human-in-the-Loop (model 2)"), `Human selection: ${human.selection}`);
  check(human.token === "_spin:2", `Human host token: ${human.token}`);
  check(human.model === "2", `body data-model is ${human.model}, expected 2`);
  check(human.tokens.includes("_spin:2"), `page did not record Human token: ${human.tokens}`);
  check(
    human.sequence === HUMAN_SEQUENCE,
    `Human sequence ${human.sequence}, expected ${HUMAN_SEQUENCE}`,
  );
  check(/match/.test(human.verdict), `Human verdict: ${human.verdict}`);
  check(/^[0-9a-f]{64}$/.test(human.frameHash), `Human frame hash: ${human.frameHash}`);
  check(/Human-in-the-Loop/.test(human.name), `Human model label: ${human.name}`);
  check(human.width === 320 && human.height === 320, `canvas ${human.width}x${human.height}`);
  check(human.nonZero > 5_000, `canvas has only ${human.nonZero} non-zero pixels`);
  check(human.nonZero < 320 * 320, `canvas is not transparent around the model (${human.nonZero})`);
  check(/320 × 320/.test(human.frame), `frame dimensions: ${human.frame}`);
  check(/frame \d+ \/ 50/.test(human.counter), `frame counter: ${human.counter}`);
  check(!human.armError, `ARM error: ${human.armError}`);
  check(!human.sidecarError, `sidecar error: ${human.sidecarError}`);
  check(errors.length === 0, `browser errors: ${errors.join(" | ")}`);

  const shot = await send("Page.captureScreenshot", {
    format: "png",
    fromSurface: true,
    captureBeyondViewport: true,
  });
  writeFileSync(outPath, Buffer.from(shot.data, "base64"));

  // Exercise the remaining models through the ARM input, then verify the
  // optional shortcut buttons still send the same guest tokens.
  for (const [value, index] of [["2", 1], ["4", 3]]) {
    await sendArmInput(value);
    await waitFor(
      `document.body.dataset.spinTokens.includes("_spin:${index}")`,
      20_000,
      `_spin:${index} from the ARM guest`,
    );
    await waitFor(
      `document.body.dataset.model === "${index}"`,
      20_000,
      `model ${index} activated`,
    );
  }
  await evaluate('document.querySelector(\'button[data-model="0"]\').click()');
  await waitFor(
    'document.body.dataset.model === "0"',
    20_000,
    "model 0 activated by optional shortcut",
  );
  const allTokens = await evaluate(
    '({ tokens: document.body.dataset.spinTokens || "", selection: document.getElementById("spin-selection").textContent })',
  );
  for (const index of [0, 1, 2, 3]) {
    check(allTokens.tokens.includes(`_spin:${index}`), `missing _spin:${index}: ${allTokens.tokens}`);
  }

  // Responsive check: the cards stack, model buttons fit, page must not overflow.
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
    cards: [...document.querySelectorAll('.gpu-card')].map((card) => card.getBoundingClientRect().width),
    buttons: [...document.querySelectorAll('#spin-models button[data-model]')].map((button) => button.getBoundingClientRect().width)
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
  check(
    mobile.buttons.every((width) => width <= mobile.innerWidth),
    `phone model buttons exceed viewport: ${mobile.buttons.join(", ")}`,
  );
  const phonePath = outPath.replace(/\.png$/i, "-phone.png");
  const phoneShot = await send("Page.captureScreenshot", {
    format: "png",
    fromSurface: true,
    captureBeyondViewport: true,
  });
  writeFileSync(phonePath, Buffer.from(phoneShot.data, "base64"));

  // The other pages still exist and link here.
  await send("Page.navigate", { url: `${base}/` });
  await waitFor('document.readyState === "complete"', 15_000, "terminal page load");
  const terminal = await evaluate(`(() => ({
    spinLink: !!document.querySelector('a[href="./spin.html"]'),
    gpuLink: !!document.querySelector('a[href="./gpu.html"]'),
    terminal: !!document.getElementById("terminal"),
    scrollWidth: document.documentElement.scrollWidth,
    innerWidth: window.innerWidth
  }))()`);
  check(terminal.terminal, "terminal appliance controls are missing");
  check(terminal.spinLink, "terminal page has no link to spin.html");
  check(terminal.gpuLink, "terminal page has no link to gpu.html");
  check(
    terminal.scrollWidth <= terminal.innerWidth,
    `terminal page overflows at 390px: scrollWidth ${terminal.scrollWidth} > innerWidth ${terminal.innerWidth}`,
  );

  await send("Page.navigate", { url: `${base}/gpu.html` });
  await waitFor('document.readyState === "complete"', 15_000, "gpu page load");
  const gpu = await evaluate(`(() => ({
    spinLink: !!document.querySelector('a[href="./spin.html"]'),
    arm: !!document.getElementById("arm-canvas"),
    human: !!document.getElementById("human-canvas")
  }))()`);
  check(gpu.spinLink, "gpu page has no link to spin.html");
  check(gpu.arm && gpu.human, "gpu page cards are missing");

  if (failures.length) {
    console.error("spin-page-check: FAIL");
    for (const failure of failures) console.error(`  - ${failure}`);
    process.exitCode = 1;
  } else {
    console.log(`[spin] gem model=${gem.token} sequence=${gem.sequence}`);
    console.log(`[spin] human model=${human.token} frame=${human.frameHash}`);
    console.log(`[spin] human sequence=${human.sequence}`);
    console.log(`[spin] tokens=${allTokens.tokens}`);
    console.log(`[spin] screenshot=${outPath}`);
    console.log(`[spin] phone screenshot=${phonePath}`);
  }
  ws.close();
} finally {
  cleanup();
}
process.exit(process.exitCode || 0);
