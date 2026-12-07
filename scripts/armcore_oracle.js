#!/usr/bin/env node
/*
 * JS-oracle driver for the arm-core differential harness.
 *
 * Loads the unmodified arm-js CPU/MMU/CP15 scripts the same way
 * misc/headless.js does, but instead of booting Linux it executes one
 * micro-program and prints the same JSON trace shape as `arm-cli`.
 *
 * The CPU is the oracle; this harness only supplies:
 *   - the browser shims headless.js already needs,
 *   - a flat fake memory controller (no vexpress devices),
 *   - a single-instruction driver that mirrors System.loop's fetch/decode/
 *     condition/execute/PC-commit sequence.
 *
 * Usage:
 *     node scripts/armcore_oracle.js program.json
 *     node scripts/armcore_oracle.js < program.json
 *
 * It does not modify js/.  Input fields match rust/arm-cli/src/main.rs.
 */

'use strict';

const fs = require('fs');
const path = require('path');
const vm = require('vm');

const ROOT = path.resolve(__dirname, '..');

// --- browser shims ---------------------------------------------------------
globalThis.window = {};
globalThis.localStorage = {};
globalThis.HTML5FileSystem = function () {
    this.enabled = false;
    this.fs = null;
};

// --- load the CPU core, in arm-js.html order -------------------------------
const core = [
    'js/symbols.js',
    'js/logger.js',
    'js/tracer.js',
    'js/utils.js',
    'js/bitops.js',
    'js/number64.js',
    'js/option.js',
    'js/parameter.js',
    'js/armv7-mmu.js',
    'js/armv7-cp15.js',
    'js/armv7-cpu.js',
];
for (const file of core) {
    vm.runInThisContext(fs.readFileSync(path.join(ROOT, file), 'utf8'),
                        { filename: file });
}

globalThis.bitops = new BitOps();
globalThis.display = { log() {}, wipe() {} };
globalThis.logger = { log() {} };
globalThis.tracer = { log() {} };

// ---------------------------------------------------------------------------
// Fake flat memory controller
// ---------------------------------------------------------------------------

function FakeMem() {
    this.bytes = new Map();
    this.writes = new Map();
    this.record = false;
}

FakeMem.prototype._get = function (addr) {
    return this.bytes.get(addr >>> 0) || 0;
};

FakeMem.prototype._set = function (addr, value) {
    addr >>>= 0;
    value &= 0xff;
    this.bytes.set(addr, value);
    if (this.record)
        this.writes.set(addr, value);
};

FakeMem.prototype.loadWord = function (addr, word) {
    addr >>>= 0;
    word >>>= 0;
    for (let i = 0; i < 4; i++)
        this._set(addr + i, (word >>> (8 * i)) & 0xff);
};

FakeMem.prototype.ld_byte = function (addr) {
    return this._get(addr);
};

FakeMem.prototype.st_byte = function (addr, value) {
    this._set(addr, value);
};

FakeMem.prototype.ld_word = function (addr) {
    addr >>>= 0;
    let value = 0;
    for (let i = 0; i < 4; i++)
        value |= this._get(addr + i) << (8 * i);
    return value >>> 0;
};

FakeMem.prototype.ld_word_fast = FakeMem.prototype.ld_word;
FakeMem.prototype.ld_halfword = function (addr) {
    return this._get(addr) | (this._get((addr >>> 0) + 1) << 8);
};
FakeMem.prototype.ld_halfword_fast = FakeMem.prototype.ld_halfword;
FakeMem.prototype.st_word = function (addr, word) {
    addr >>>= 0;
    word >>>= 0;
    for (let i = 0; i < 4; i++)
        this._set(addr + i, (word >>> (8 * i)) & 0xff);
};
FakeMem.prototype.st_word_unaligned = FakeMem.prototype.st_word;
FakeMem.prototype.st_halfword = function (addr, value) {
    this._set(addr, value & 0xff);
    this._set((addr >>> 0) + 1, (value >>> 8) & 0xff);
};

// ---------------------------------------------------------------------------
// Program / trace helpers
// ---------------------------------------------------------------------------

function parseU32(value) {
    if (typeof value === 'number' && Number.isFinite(value))
        return value >>> 0;
    if (typeof value === 'string') {
        const text = value.trim();
        if (/^0x/i.test(text))
            return parseInt(text.slice(2), 16) >>> 0;
        return parseInt(text, 10) >>> 0;
    }
    return 0;
}

// `words` are documented as hex, so a bare string (no 0x) is base 16.
function parseWord(value) {
    if (typeof value === 'number' && Number.isFinite(value))
        return value >>> 0;
    if (typeof value === 'string') {
        const text = value.trim();
        if (/^0x/i.test(text))
            return parseInt(text.slice(2), 16) >>> 0;
        return parseInt(text, 16) >>> 0;
    }
    return 0;
}

function regIndex(key) {
    const digits = /^[rR]/.test(key) ? key.slice(1) : key;
    const index = Number(digits);
    return Number.isInteger(index) && index >= 0 && index < 16 ? index : null;
}

function cpsrFromU32(value) {
    value >>>= 0;
    return {
        n: (value >>> 31) & 1,
        z: (value >>> 30) & 1,
        c: (value >>> 29) & 1,
        v: (value >>> 28) & 1,
        q: 0,
        e: (value >>> 9) & 1,
        a: (value >>> 8) & 1,
        i: (value >>> 7) & 1,
        f: (value >>> 6) & 1,
        t: (value >>> 5) & 1,
        m: value & 0x1f,
    };
}

function cpsrToU32(cpsr) {
    return (((cpsr.n & 1) << 31) | ((cpsr.z & 1) << 30) |
            ((cpsr.c & 1) << 29) | ((cpsr.v & 1) << 28) |
            ((cpsr.i & 1) << 7) | ((cpsr.f & 1) << 6) |
            ((cpsr.t & 1) << 5) | (cpsr.m & 0x1f)) >>> 0;
}

function hex8(value) {
    return (value >>> 0).toString(16).padStart(8, '0');
}

function hex2(value) {
    return (value & 0xff).toString(16).padStart(2, '0');
}

// One instruction, mirroring System.loop's order.  Returns the fetch/decode
// result; throws only for a trap (the corpus contains none).
function stepOnce(cpu) {
    const pc = cpu.regs[15] >>> 0;
    const inst = cpu.fetch_instruction(pc) >>> 0;

    let op = 'nop';
    if (inst !== 0 && inst !== 0xe1a00000) {
        op = cpu.decode(inst, pc);
        if (cpu.cond(inst))
            cpu.exec(op, inst, pc);
    }

    if (cpu.branch_to != null)
        cpu.regs[15] = cpu.branch_to >>> 0;
    else
        cpu.regs[15] = (pc + 4) >>> 0;
    cpu.branch_to = null;

    return { inst, op };
}

function traceProgram(program) {
    const entry = program.entry === undefined ? 0x100 : parseU32(program.entry);
    const mem = new FakeMem();

    const words = Array.isArray(program.words) ? program.words : [];
    for (let i = 0; i < words.length; i++)
        mem.loadWord(entry + i * 4, parseWord(words[i]));

    if (program.mem && typeof program.mem === 'object') {
        for (const key of Object.keys(program.mem))
            mem.loadWord(parseU32(key), parseU32(program.mem[key]));
    }

    const options = {
        enable_logger: false,
        enable_tracer: false,
        update_current_function: false,
    };
    const cpu = new ARMv7_CPU(options, mem);

    const regs = program.regs && typeof program.regs === 'object'
        ? program.regs : {};
    for (const key of Object.keys(regs)) {
        const index = regIndex(key);
        if (index === null)
            throw new Error('bad register name ' + JSON.stringify(key));
        cpu.regs[index] = parseU32(regs[key]);
    }
    if (regs['15'] === undefined && regs['r15'] === undefined)
        cpu.regs[15] = entry;

    cpu.cpsr = cpsrFromU32(program.cpsr === undefined ? 0x13 : parseU32(program.cpsr));
    cpu.branch_to = null;

    const steps = program.steps === undefined ? words.length : parseU32(program.steps);
    mem.record = true;

    const out = [];
    for (let n = 1; n <= steps; n++) {
        let info;
        try {
            info = stepOnce(cpu);
        } catch (e) {
            throw new Error('trap ' + String(e) + ' at step ' + n +
                            ' (pc 0x' + hex8(cpu.regs[15]) + ')');
        }

        const memory = {};
        const keys = Array.from(mem.writes.keys()).sort((a, b) => a - b);
        for (const addr of keys)
            memory[hex8(addr)] = hex2(mem.writes.get(addr));

        out.push({
            step: n,
            inst: hex8(info.inst),
            op: info.op,
            regs: cpu.regs.map((value) => hex8(value)),
            cpsr: hex8(cpsrToU32(cpu.cpsr)),
            pc: hex8(cpu.regs[15]),
            mem: memory,
        });
    }

    return { steps: out };
}

function main() {
    const argPath = process.argv[2];
    const text = argPath && argPath !== '-'
        ? fs.readFileSync(argPath, 'utf8')
        : fs.readFileSync(0, 'utf8');
    const program = JSON.parse(text);
    process.stdout.write(JSON.stringify(traceProgram(program)) + '\n');
}

try {
    main();
} catch (e) {
    process.stderr.write('armcore_oracle: ' + (e && e.stack ? e.stack : e) + '\n');
    process.exit(2);
}
