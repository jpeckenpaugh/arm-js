#!/usr/bin/env node
/*
 * Headless terminal harness for arm-js.
 *
 * Boots the vendor kernel/initrd/dtb in Node and attaches the guest's
 * UART0 console to this process's stdin/stdout, i.e. roughly:
 *
 *     docker run -it <image> /bin/sh
 *
 * Only the browser-facing edges are shimmed; the emulator core
 * (cpu/mmu/cp15/devices/9p) is loaded unmodified.
 *
 * Usage:
 *     node misc/headless.js [--image F] [--initrd F] [--dtb F] [--9p DIR]
 *                           [--stop-counter N] [--count] [--coverage-out F]
 *
 * --9p DIR exports DIR to the guest as the virtio-9p share tagged "armjs"
 * (mounted at /v9fs by the initramfs). The 9P protocol engine is the Rust
 * crate in rust/arm9p, compiled to wasm; build it first with:
 *
 *     cargo build --manifest-path rust/arm9p-wasm/Cargo.toml \
 *         --release --target wasm32-unknown-unknown
 *
 * Environment:
 *     HEADLESS_MAX_SECONDS=60   exit after N seconds (CI smoke test)
 *     HEADLESS_DEBUG=1          show host/core diagnostics on stderr
 *     HEADLESS_PROBE=1          log CPU state every 5s on stderr
 *     HEADLESS_NO_AUTOEXIT=1    do not detach when the guest dies
 *     HEADLESS_STOP_COUNTER=N   stop the CPU after N instructions, print
 *                               N_INSTRUCTIONS=... PC=0x... on stderr, exit
 *     HEADLESS_COUNT=1          count decoded instruction kinds and print
 *                               INST_COUNT <name> <n> lines on shutdown
 *     HEADLESS_COVERAGE_OUT=F   write an instruction coverage report (JSON
 *                               for *.json, otherwise Markdown)
 *     HEADLESS_PC_TRACE=LO:HI   log PC/registers for a hex PC range (debug)
 *     ARMJS_JS_DIR=DIR          load js/*.js from DIR instead of ./js; asset
 *                               paths (image/initrd/dtb/wasm) still use ROOT
 *
 * Quit: Ctrl-] (everything else, including Ctrl-C, is forwarded to the guest).
 * When the guest powers off or panics (e.g. `exit` kills PID 1), the harness
 * detaches automatically, like a container exiting.
 */

'use strict';

const fs = require('fs');
const path = require('path');
const vm = require('vm');

const ROOT = path.resolve(__dirname, '..');
const ALT_JS_DIR = process.env.ARMJS_JS_DIR
    ? path.resolve(process.env.ARMJS_JS_DIR)
    : null;

// --- args -----------------------------------------------------------------
function arg(name, def) {
    const i = process.argv.indexOf('--' + name);
    return i >= 0 ? process.argv[i + 1] : def;
}

function flag(name) {
    return process.argv.indexOf('--' + name) >= 0;
}

const imageUrl = arg('image', 'Image-3.10.29');
const initrdUrl = arg('initrd', 'initramfs.cpio.lzo');
const dtbUrl = arg('dtb', 'vexpress-armjs.dtb');
const maxSeconds = Number(process.env.HEADLESS_MAX_SECONDS || 0);
const p9Dir = arg('9p', process.env.HEADLESS_9P || null);
const stopCounter = Number(
    arg('stop-counter', process.env.HEADLESS_STOP_COUNTER || 0));
const countInstructions = flag('count') ||
    process.env.HEADLESS_COUNT === '1' || process.env.HEADLESS_COUNT === 'true';
const coverageOut = arg('coverage-out', process.env.HEADLESS_COVERAGE_OUT || null);
const metricsEnabled = stopCounter > 0 || countInstructions;

// --- browser shims --------------------------------------------------------
globalThis.window = {};
globalThis.localStorage = {};

// No browser FileSystem API in Node. vexpress.js only constructs the object;
// it is never used on the boot path (no save/restore, no virtio-9p).
globalThis.HTML5FileSystem = function () { this.enabled = false; this.fs = null; };

// jQuery: only $.get is used by the core (System.load_binary).
function jq() {
    // No-op chainable stand-in for the DOM helpers. The emulator only
    // touches $() in optional debug paths we never enable.
    const chain = { val() { return chain; }, attr() { return chain; },
                    removeAttr() { return chain; }, html() { return chain; },
                    click() { return chain; }, change() { return chain; } };
    return chain;
}
jq.get = function (url, _data, cb) {
    // jQuery "binary" dataType == latin1 string; charCodeAt() then yields bytes.
    const data = fs.readFileSync(path.resolve(ROOT, url)).toString('latin1');
    if (cb) cb(data, 'success', null);
};
globalThis.$ = jq;

// --- load the emulator core, in arm-js.html order ------------------------
const core = [
    'js/symbols.js',
    'js/display.js',
    'js/logger.js',
    'js/tracer.js',
    'js/utils.js',
    'js/bitops.js',
    'js/number64.js',
    'js/JSONlocalStorage.js',
    'js/option.js',
    'js/parameter.js',
    // js/filesystem.js deliberately omitted: browser FileSystem API, unused here.
    'js/armv7-mmu.js',
    'js/armv7-cp15.js',
    'js/armv7-cpu.js',
    'js/9p.js',
    'js/virtio.js',
    'js/vexpress.js',
];
for (const f of core) {
    // Default: exactly ROOT/<f> (js/...). With ARMJS_JS_DIR, the same
    // basename is loaded from the alternate directory; ROOT still supplies
    // the image/initrd/dtb/wasm assets.
    const file = ALT_JS_DIR ? path.join(ALT_JS_DIR, path.basename(f))
        : path.join(ROOT, f);
    vm.runInThisContext(fs.readFileSync(file, 'utf8'), { filename: f });
}

// --- wire it up -----------------------------------------------------------
globalThis.bitops = new BitOps();
globalThis.options = new Options();

if (stopCounter > 0) {
    options.enable_stopper = true;
    options.stop_counter = stopCounter;
}
if (countInstructions)
    options.enable_instruction_counting = true;

// Host diagnostics ("display" in the browser) are opt-in so stdout stays a
// clean serial console. Set HEADLESS_DEBUG=1 to see them on stderr.
const verbose = !!process.env.HEADLESS_DEBUG;
globalThis.display = {
    log(s) { if (verbose) process.stderr.write(String(s) + '\n'); },
    wipe() {},
};
globalThis.logger = new Logger(display, options);
globalThis.tracer = new Tracer(display, options);
globalThis.btracer = new BranchTracer(display, options);

const configs = { memory_size: 20 * 1024 * 1024 };
const params = {
    Image_url: imageUrl,
    cmdline: 'rw root=/dev/ram0 console=ttyAMA0 earlyprintk',
    initrd_url: initrdUrl,
    dtb_url: dtbUrl,
};

const system = new VersatileExpress(configs, options);

// --- metrics / coverage ----------------------------------------------------
// Deterministic instrumentation. HEADLESS_STOP_COUNTER stops the CPU at an
// instruction boundary; HEADLESS_COUNT records decoded instruction kinds.
let metricsEmitted = false;
let sawRunning = false;

function instructionCounts() {
    const counts = {};
    const raw = system.inst_counter || {};
    for (const name of Object.keys(raw)) {
        if (raw[name])
            counts[name] = raw[name];
    }
    return counts;
}

function writeCoverageReport(n, pc, counts) {
    if (!coverageOut)
        return;
    const names = Object.keys(counts).sort();
    const total = names.reduce((acc, k) => acc + counts[k], 0);
    let body;
    if (/\.json$/i.test(coverageOut)) {
        body = JSON.stringify({
            n_instructions: n,
            pc: '0x' + pc.toString(16).padStart(8, '0'),
            stop_counter: stopCounter || null,
            total_counted: total,
            instruction_counts: counts,
        }, null, 2) + '\n';
    } else {
        const rows = names.map(
            (k) => `| ${k} | ${counts[k]} |`);
        body = '# arm-js instruction coverage\n\n' +
            `- n_instructions: ${n}\n` +
            `- pc: 0x${pc.toString(16).padStart(8, '0')}\n` +
            `- stop_counter: ${stopCounter || 'none'}\n` +
            `- total_counted: ${total}\n` +
            `- distinct_instructions: ${names.length}\n\n` +
            '| instruction | count |\n|---|---:|\n' +
            rows.join('\n') + '\n';
    }
    try {
        fs.writeFileSync(coverageOut, body);
        process.stderr.write(`[headless] coverage written to ${coverageOut}\n`);
    } catch (e) {
        process.stderr.write(`[headless] coverage write failed: ${e}\n`);
    }
}

function emitMetrics() {
    if (!metricsEnabled || metricsEmitted)
        return;
    metricsEmitted = true;
    const n = system.n_instructions;
    const pc = system.cpu ? (system.cpu.regs[15] >>> 0) : 0;
    process.stderr.write(
        `N_INSTRUCTIONS=${n} PC=0x${pc.toString(16).padStart(8, '0')}\n`);
    if (!countInstructions)
        return;
    const counts = instructionCounts();
    for (const name of Object.keys(counts).sort())
        process.stderr.write(`INST_COUNT ${name} ${counts[name]}\n`);
    writeCoverageReport(n, pc, counts);
}

system.set_state_changed_cb((s) => {
    process.stderr.write(`[state] booted=${s.is_booted} running=${s.is_running}\n`);
    if (s.is_running)
        sawRunning = true;
    // With a stop counter the CPU parks at the requested boundary; emit the
    // trace once and detach so callers get a deterministic, bounded run.
    if (stopCounter > 0 && sawRunning && !s.is_running) {
        emitMetrics();
        shutdown(0);
    }
});

if (p9Dir) {
    const wasmPath = path.join(
        ROOT,
        'rust/arm9p-wasm/target/wasm32-unknown-unknown/release/arm9p_wasm.wasm');
    if (!fs.existsSync(wasmPath)) {
        process.stderr.write(`[headless] arm9p wasm not built: ${wasmPath}\n`);
        process.stderr.write(
            '[headless] build: cargo build --manifest-path rust/arm9p-wasm/Cargo.toml ' +
            '--release --target wasm32-unknown-unknown\n');
        process.exit(1);
    }
    const { loadRust9p, Rust9p } = require('./rust9p');
    const share = path.resolve(ROOT, p9Dir);
    const api = loadRust9p(wasmPath, share);
    system.enable_virtio_9p();
    system.virtio_9p.net9p = new Rust9p(api);
    process.stderr.write(`[headless] 9p share ${share} -> tag armjs (arm9p/wasm)\n`);
}

if (process.env.HEADLESS_PROBE) {
    setInterval(() => {
        const c = system.cpu;
        process.stderr.write(
            `[probe] run=${system.is_running} halted=${c.is_halted} ` +
            `pc=0x${(c.regs[15] >>> 0).toString(16)} ` +
            `n=${system.n_instructions} tick=${system.tick} ` +
            `irq=${system.gic.is_pending()}\n`);
    }, 5000).unref();
}

// --- lifecycle ------------------------------------------------------------
// The guest is a Linux kernel whose PID 1 is a shell. `exit` does not power
// off: it panics ("Attempted to kill init") and then spins forever. Since
// there is no halt signal to poll, watch the serial output for the kernel's
// own shutdown markers and detach. This mirrors "container exited".
const AUTOEXIT = !process.env.HEADLESS_NO_AUTOEXIT;
const SHUTDOWN_RE = /(Kernel panic|Attempted to kill init|reboot: Power down|Power down|System halted|Restarting system)/;

let quitting = false;
let tail = '';
let detachTimer = null;

function restoreTty() {
    try { if (process.stdin.isTTY) process.stdin.setRawMode(false); } catch (_) {}
}

function shutdown(code) {
    if (quitting) return;
    quitting = true;
    if (detachTimer) clearTimeout(detachTimer);
    emitMetrics();
    restoreTty();
    process.stderr.write('\n[headless] detached\n');
    process.exit(code === undefined ? 0 : code);
}

// Restore the terminal no matter how we leave (including crashes).
process.on('exit', restoreTty);

// The only real host binding: UART0 TX -> stdout, with shutdown detection.
system.uart0.write_to_terminal = (ch) => {
    process.stdout.write(ch);
    if (!AUTOEXIT || quitting) return;
    tail = (tail + ch).slice(-512);
    if (ch === '\n' && SHUTDOWN_RE.test(tail) && !detachTimer) {
        process.stderr.write('[headless] guest terminated; detaching in 2s (Ctrl-] now to detach immediately)\n');
        detachTimer = setTimeout(() => shutdown(0), 2000);
    }
};

// --- stdin -> UART0 RX ----------------------------------------------------
if (process.stdin.isTTY) process.stdin.setRawMode(true);
process.stdin.resume();
process.stdin.on('data', (buf) => {
    for (const b of buf) {
        if (b === 0x1d) { shutdown(0); return; } // Ctrl-]
        system.uart0.input_char(b);
    }
});
process.on('SIGINT', () => shutdown(0));
process.on('SIGTERM', () => shutdown(0));
process.on('SIGHUP', () => shutdown(0));
process.on('uncaughtException', (e) => {
    restoreTty();
    process.stderr.write(`\n[headless] fatal: ${e && e.stack ? e.stack : e}\n`);
    process.exit(1);
});

if (maxSeconds > 0) {
    setTimeout(() => {
        const ok = system.is_booted && system.is_running;
        process.stderr.write(`[headless] max-seconds reached (booted=${ok})\n`);
        shutdown(ok ? 0 : 1);
    }, maxSeconds * 1000);
}

process.stderr.write(`[headless] booting ${imageUrl} + ${initrdUrl} (Ctrl-] to detach)\n`);
system.boot(params);
