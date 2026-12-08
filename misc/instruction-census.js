#!/usr/bin/env node
/*
 * Instruction census for a full arm-js boot to the guest shell.
 *
 * Boots the same kernel/initrd/dtb as misc/headless.js but instruments the
 * JS decoder to record every decoded instruction name (the string returned
 * by ARMv7_CPU.prototype.decode), the total decoded count, per-PC-range
 * buckets, and every decode/exec outcome that is not a normal instruction
 * (undefined, unknown, not-implemented, SIMD/VFP).  It terminates when the
 * guest prints the shell prompt "~ # ", when it halts/panics, after an
 * instruction budget, or after a wall-clock limit.
 *
 * This is measurement only.  js/*.js is loaded unmodified; all hooks are
 * applied to the live System/CPU objects at runtime.
 *
 * Usage:
 *     node misc/instruction-census.js [--image F] [--initrd F] [--dtb F]
 *         [--out FILE] [--max-insns N] [--max-seconds S] [--quiet]
 *         [--uart] [--9p DIR]
 *
 * Environment (same names also accepted, flags win):
 *     HEADLESS_CENSUS_OUT=FILE        write JSON report
 *     HEADLESS_CENSUS_MAX_INSNS=N     decoded-instruction budget (default 6e8)
 *     HEADLESS_CENSUS_MAX_SECONDS=S   wall-clock budget (default 900)
 *     HEADLESS_MAX_SECONDS=S          alias for the wall-clock budget
 *     HEADLESS_DETERMINISTIC_TIME=1   deterministic guest time (optional)
 *
 * Exit: 0 on shell prompt / clean halt, 2 on instruction or time budget,
 * 3 if the JS emulator halted on an unsupported instruction.
 */

'use strict';

const fs = require('fs');
const path = require('path');
const vm = require('vm');

const ROOT = path.resolve(__dirname, '..');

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
const p9Dir = arg('9p', process.env.HEADLESS_9P || null);
const outPath = arg('out', process.env.HEADLESS_CENSUS_OUT || null);
const quiet = flag('quiet');
const showUart = flag('uart');

const maxInsns = Number(arg('max-insns',
    process.env.HEADLESS_CENSUS_MAX_INSNS || 600000000));
const maxSeconds = Number(arg('max-seconds',
    process.env.HEADLESS_CENSUS_MAX_SECONDS || process.env.HEADLESS_MAX_SECONDS || 900));

// --- browser shims (same as misc/headless.js) -----------------------------
globalThis.window = {};
globalThis.localStorage = {};
globalThis.HTML5FileSystem = function () { this.enabled = false; this.fs = null; };
function jq() {
    const chain = { val() { return chain; }, attr() { return chain; },
                    removeAttr() { return chain; }, html() { return chain; },
                    click() { return chain; }, change() { return chain; } };
    return chain;
}
jq.get = function (url, _data, cb) {
    const data = fs.readFileSync(path.resolve(ROOT, url)).toString('latin1');
    if (cb) cb(data, 'success', null);
};
globalThis.$ = jq;

// --- load the emulator core, in arm-js.html order -------------------------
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
    'js/armv7-mmu.js',
    'js/armv7-cp15.js',
    'js/armv7-cpu.js',
    'js/9p.js',
    'js/virtio.js',
    'js/vexpress.js',
];
for (const f of core)
    vm.runInThisContext(fs.readFileSync(path.join(ROOT, f), 'utf8'), { filename: f });

globalThis.bitops = new BitOps();
globalThis.options = new Options();
options.enable_instruction_counting = true;
// Budget expressed as the core's own deterministic stop counter.  The loop
// parks at the boundary and fires state_changed(), which we treat as budget.
if (maxInsns > 0) {
    options.enable_stopper = true;
    options.stop_counter = maxInsns;
}

globalThis.display = {
    log(s) { if (process.env.HEADLESS_DEBUG) process.stderr.write(String(s) + '\n'); },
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

// --- census state ---------------------------------------------------------
const mnemonicCounts = Object.create(null);   // decode name -> count
const pcCounts = new Map();                   // bucket label -> count
const lowPcCounts = new Map();                // 64 KiB bucket (< 0xc0000000)
let pcMin = 0xffffffff;
let pcMax = 0;
const deviations = Object.create(null);       // outcome -> count
const deviationSamples = [];                  // {kind, pc, inst, detail}
let decodedTotal = 0;

const BUCKETS = [
    [0x00000000, 0x00008000, '0x00000000-0x00007fff boot/vectors'],
    [0x00008000, 0x00100000, '0x00008000-0x000fffff kernel-image+low-user'],
    [0x00100000, 0x00800000, '0x00100000-0x007fffff low-ram'],
    [0x00800000, 0x01000000, '0x00800000-0x00ffffff initrd'],
    [0x01000000, 0x40000000, '0x01000000-0x3fffffff user/low'],
    [0x40000000, 0xbf000000, '0x40000000-0xbeffffff user/high'],
    [0xbf000000, 0xc0000000, '0xbf000000-0xbfffffff module/veneer'],
    [0xc0000000, 0xffffffff, '0xc0000000+ kernel-virtual'],
];

function pcBucket(pc) {
    for (const [lo, hi, label] of BUCKETS)
        if (pc >= lo && pc < hi) return label;
    return 'other';
}

function noteDeviation(kind, pc, inst, detail) {
    deviations[kind] = (deviations[kind] || 0) + 1;
    if (deviationSamples.length < 64) {
        deviationSamples.push({
            kind,
            pc: '0x' + (pc >>> 0).toString(16).padStart(8, '0'),
            inst: '0x' + (inst >>> 0).toString(16).padStart(8, '0'),
            detail: detail || null,
        });
    }
}

function recordName(name, pc) {
    const key = (name === undefined || name === null || name === '')
        ? '(undefined)' : String(name);
    mnemonicCounts[key] = (mnemonicCounts[key] || 0) + 1;
    const b = pcBucket(pc);
    pcCounts.set(b, (pcCounts.get(b) || 0) + 1);
    if (pc < pcMin) pcMin = pc;
    if (pc > pcMax) pcMax = pc;
    if (pc < 0xc0000000) {
        const lo = (pc & 0xffff0000) >>> 0;
        lowPcCounts.set(lo, (lowPcCounts.get(lo) || 0) + 1);
    }
    decodedTotal += 1;
}

// Hook the core's per-instruction counter: it is called with the decode name
// before exec, and cpu.regs[15] is still the address of this instruction.
const origCountInst = system.count_inst.bind(system);
system.count_inst = function (name) {
    origCountInst(name);
    recordName(name, system.cpu.regs[15] >>> 0);
    // A stop requested from a UART write (shell prompt) is honoured at the
    // very next decoded-instruction boundary.  Throwing "STOP" here is the
    // same signal the core's own stopper uses; the loop parks and fires
    // state_changed(), which writes the report.
    if (stopRequested)
        throw "STOP";
};

// is_valid() short-circuits zero and MOV r0,r0 before decode.  The Rust core
// executes both as Op::Nop, so account for them explicitly.
const origIsValid = system.cpu.is_valid.bind(system.cpu);
system.cpu.is_valid = function (inst) {
    const ok = origIsValid(inst);
    if (!ok) {
        const pc = this.regs[15] >>> 0;
        recordName(inst === 0 ? 'implicit_nop_zero' : 'implicit_nop_mov_r0_r0', pc);
    }
    return ok;
};

// Undefined-instruction delivery (decode threw "UND", UDF, or CDP): the loop
// takes the guest's UND vector and keeps running.  Count it, don't stop.
const origUndef = system.cpu.undefined_instruction.bind(system.cpu);
system.cpu.undefined_instruction = function () {
    const pc = this.regs[15] >>> 0;
    let inst = 0;
    try { inst = this.fetch_instruction(pc); } catch (e) {}
    noteDeviation('UND (guest UND vector)', pc, inst, null);
    return origUndef();
};

// abort_* throw, which stops the emulator.  Record the class and PC before
// letting the original throw so the report names the exact gap.
for (const meth of ['abort_unknown_inst', 'abort_simdvfp_inst', 'abort_not_impl',
                    'abort_undefined_instruction', 'abort_unpredictable',
                    'abort_unpredictable_instruction', 'abort_decode_error']) {
    const orig = system.cpu[meth].bind(system.cpu);
    system.cpu[meth] = function () {
        const args = Array.prototype.slice.call(arguments);
        const pc = this.regs[15] >>> 0;
        // (inst, addr) for most; (name, inst, addr) for abort_not_impl.
        let inst = 0;
        let detail = null;
        if (meth === 'abort_not_impl') { detail = args[0]; inst = args[1]; }
        else if (meth === 'abort_undefined_instruction') { detail = args[0]; inst = args[1]; }
        else if (meth === 'abort_unpredictable' || meth === 'abort_unpredictable_instruction') {
            detail = args[0]; inst = args[1];
        } else { inst = args[0]; }
        noteDeviation(meth, pc, inst, detail);
        unsupportedHalt = true;
        return orig.apply(system.cpu, args);
    };
}

// --- lifecycle ------------------------------------------------------------
const PROMPT_RE = /~ # $/;
const SHUTDOWN_RE = /(Kernel panic|Attempted to kill init|reboot: Power down|Power down|System halted|Restarting system)/;

let quitting = false;
let sawRunning = false;
let sawPrompt = false;
let stopRequested = false;
let haltReason = 'unknown';
let tail = '';
let promptTimer = null;
let wallTimer = null;
let unsupportedHalt = false;

function restoreTty() {
    try { if (process.stdin.isTTY) process.stdin.setRawMode(false); } catch (_) {}
}

function summaryText() {
    const names = Object.keys(mnemonicCounts).sort(
        (a, b) => mnemonicCounts[b] - mnemonicCounts[a] || (a < b ? -1 : 1));
    const lines = [];
    lines.push(`TOTAL_DECODED=${decodedTotal}`);
    lines.push(`DISTINCT_MNEMONICS=${names.length}`);
    lines.push(`N_INSTRUCTIONS=${system.n_instructions}`);
    for (const [label] of BUCKETS.map((b) => [b[2]]))
        lines.push(`PC_BUCKET ${label} ${pcCounts.get(label) || 0}`);
    for (const k of Object.keys(deviations).sort())
        lines.push(`DEVIATION ${k} ${deviations[k]}`);
    for (const name of names)
        lines.push(`INST_COUNT ${name} ${mnemonicCounts[name]}`);
    return lines.join('\n') + '\n';
}

function writeReport() {
    const names = Object.keys(mnemonicCounts).sort(
        (a, b) => mnemonicCounts[b] - mnemonicCounts[a] || (a < b ? -1 : 1));
    if (outPath) {
        const report = {
            generated_by: 'misc/instruction-census.js',
            image: imageUrl,
            initrd: initrdUrl,
            dtb: dtbUrl,
            halt_reason: haltReason,
            n_instructions: system.n_instructions,
            total_decoded: decodedTotal,
            distinct_mnemonics: names.length,
            max_insns_budget: maxInsns > 0 ? maxInsns : null,
            pc_min: '0x' + pcMin.toString(16).padStart(8, '0'),
            pc_max: '0x' + pcMax.toString(16).padStart(8, '0'),
            pc_buckets: Object.fromEntries(pcCounts),
            low_pc_hist_64k: Object.fromEntries(
                [...lowPcCounts.entries()].sort((a, b) => a[0] - b[0]).map(
                    ([lo, n]) => ['0x' + lo.toString(16).padStart(8, '0'), n])),
            deviations,
            deviation_samples: deviationSamples,
            mnemonics: Object.fromEntries(names.map((n) => [n, mnemonicCounts[n]])),
            top100: names.slice(0, 100).map((n) => ({ name: n, count: mnemonicCounts[n] })),
        };
        try {
            fs.writeFileSync(outPath, JSON.stringify(report, null, 2) + '\n');
            process.stderr.write(`[census] report written to ${outPath}\n`);
        } catch (e) {
            process.stderr.write(`[census] report write failed: ${e}\n`);
        }
    }
    const text = summaryText();
    process.stderr.write(text);
}

function exitCode() {
    if (haltReason === 'unsupported')
        return 3;
    if (haltReason === 'budget' || haltReason === 'timeout')
        return 2;
    return 0;
}

function shutdown(code) {
    if (quitting) return;
    quitting = true;
    if (promptTimer) clearTimeout(promptTimer);
    if (wallTimer) clearTimeout(wallTimer);
    writeReport();
    restoreTty();
    process.stderr.write(`\n[census] halt: ${haltReason}\n[census] detached\n`);
    process.exit(code === undefined ? exitCode() : code);
}

process.on('exit', restoreTty);

system.set_state_changed_cb((s) => {
    if (s.is_running) { sawRunning = true; return; }
    if (!sawRunning) return;
    // CPU parked: prompt-triggered stop, stop counter, or an abort/exception.
    if (haltReason === 'unknown') {
        if (maxInsns > 0 && system.n_instructions >= maxInsns)
            haltReason = 'budget';
        else
            haltReason = unsupportedHalt ? 'unsupported' : 'halted';
    }
    shutdown();
});

// UART0 -> stdout (optional) and prompt detection.
system.uart0.write_to_terminal = (ch) => {
    if (showUart && !quiet) process.stdout.write(ch);
    if (quitting) return;
    tail = (tail + ch).slice(-512);
    if (!sawPrompt && PROMPT_RE.test(tail)) {
        sawPrompt = true;
        haltReason = 'shell-prompt';
        // Stop at the next decoded instruction; the fallback timer only
        // covers a guest that somehow stops decoding after the prompt.
        stopRequested = true;
        promptTimer = setTimeout(() => shutdown(), 2000);
        return;
    }
    if (ch === '\n' && SHUTDOWN_RE.test(tail) && !promptTimer) {
        haltReason = 'guest-terminated';
        promptTimer = setTimeout(() => shutdown(), 500);
    }
};

// stdin -> UART0 RX (so Ctrl-] detaches, and the run can be scripted).
if (process.stdin.isTTY) process.stdin.setRawMode(true);
process.stdin.resume();
process.stdin.on('data', (buf) => {
    for (const b of buf) {
        if (b === 0x1d) { haltReason = 'detached'; shutdown(0); return; }
        system.uart0.input_char(b);
    }
});
process.on('SIGINT', () => { haltReason = 'detached'; shutdown(0); });
process.on('SIGTERM', () => { haltReason = 'detached'; shutdown(0); });
process.on('SIGHUP', () => { haltReason = 'detached'; shutdown(0); });
process.on('uncaughtException', (e) => {
    restoreTty();
    process.stderr.write(`\n[census] fatal: ${e && e.stack ? e.stack : e}\n`);
    writeReport();
    process.exit(3);
});

if (maxSeconds > 0) {
    wallTimer = setTimeout(() => {
        if (haltReason === 'unknown') haltReason = 'timeout';
        shutdown();
    }, maxSeconds * 1000);
}

if (p9Dir) {
    const wasmPath = path.join(
        ROOT, 'rust/arm9p-wasm/target/wasm32-unknown-unknown/release/arm9p_wasm.wasm');
    if (!fs.existsSync(wasmPath)) {
        process.stderr.write(`[census] arm9p wasm not built: ${wasmPath}\n`);
        process.exit(1);
    }
    const { loadRust9p, Rust9p } = require('./rust9p');
    system.enable_virtio_9p();
    system.virtio_9p.net9p = new Rust9p(loadRust9p(wasmPath, path.resolve(ROOT, p9Dir)));
}

process.stderr.write(
    `[census] booting ${imageUrl} + ${initrdUrl}; budget=${maxInsns || 'none'} insns, ` +
    `${maxSeconds || 'none'}s\n`);
system.boot(params);
