#!/usr/bin/env node
/*
 * Fast smoke test for the arm9p wasm bridge + Node HostFs.
 *
 *   node misc/rust9p-selftest.js
 *
 * It speaks raw 9P2000.u to the wasm engine over a temporary directory:
 * version, attach, walk, open, read, stat, create, write, remove, flush.
 * No emulator boot required.
 */

'use strict';

const fs = require('fs');
const os = require('os');
const path = require('path');

const { loadRust9p } = require('./rust9p');

const ROOT = path.resolve(__dirname, '..');
const WASM = path.join(
    ROOT,
    'rust/arm9p-wasm/target/wasm32-unknown-unknown/release/arm9p_wasm.wasm');

const TVERSION = 100, TATTACH = 104, TFLUSH = 108, TWALK = 110, TOPEN = 112,
    TCREATE = 114, TREAD = 116, TWRITE = 118, TCLUNK = 120, TREMOVE = 122,
    TSTAT = 124;

function u16(n) { const b = Buffer.alloc(2); b.writeUInt16LE(n); return b; }
function u32(n) { const b = Buffer.alloc(4); b.writeUInt32LE(n >>> 0); return b; }
function u64(n) { const b = Buffer.alloc(8); b.writeBigUInt64LE(BigInt(n)); return b; }
function s(str) { const b = Buffer.from(str); return Buffer.concat([u16(b.length), b]); }

function frame(id, tag, body) {
    const b = Buffer.alloc(7 + body.length);
    b.writeUInt32LE(7 + body.length, 0);
    b[4] = id;
    b.writeUInt16LE(tag, 5);
    body.copy(b, 7);
    return b;
}

function parse(reply) {
    return {
        id: reply[4],
        tag: reply.readUInt16LE(5),
        body: reply.subarray(7),
    };
}

function check(cond, msg) {
    if (!cond) throw new Error(`FAIL: ${msg}`);
    console.log(`ok  ${msg}`);
}

function main() {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'arm9p-'));
    fs.writeFileSync(path.join(dir, 'hello.txt'), 'hello world');
    fs.mkdirSync(path.join(dir, 'sub'));

    if (!fs.existsSync(WASM)) {
        throw new Error(`missing wasm: ${WASM}\nbuild with: cargo build --manifest-path rust/arm9p-wasm/Cargo.toml --release --target wasm32-unknown-unknown`);
    }

    const api = loadRust9p(WASM, dir);

    // Tversion
    let r = parse(api.handle(frame(TVERSION, 0xffff, Buffer.concat([u32(65536), s('9P2000.u')]))));
    check(r.id === 101, 'Rversion id');
    check(r.body.readUInt32LE(0) === 65536, 'msize echoed/clamped');

    // Tattach fid 1
    r = parse(api.handle(frame(TATTACH, 1, Buffer.concat([
        u32(1), u32(0xffffffff), s('nobody'), s(''), u32(0xffffffff),
    ]))));
    check(r.id === 105, 'Rattach id');
    check((r.body[0] & 0x80) !== 0, 'attach root is a directory');

    // Twalk fid 1 -> 2 ["hello.txt"]
    r = parse(api.handle(frame(TWALK, 2, Buffer.concat([u32(1), u32(2), u16(1), s('hello.txt')]))));
    check(r.id === 111 && r.body.readUInt16LE(0) === 1, 'Rwalk hello.txt');

    // Topen + Tread
    r = parse(api.handle(frame(TOPEN, 3, Buffer.concat([u32(2), Buffer.from([0])]))));
    check(r.id === 113, 'Ropen file');
    r = parse(api.handle(frame(TREAD, 4, Buffer.concat([u32(2), u64(0), u32(5)]))));
    const n = r.body.readUInt32LE(0);
    check(r.id === 117 && n === 5 && r.body.subarray(4, 9).toString() === 'hello', 'Rread "hello"');

    // Tstat
    r = parse(api.handle(frame(TSTAT, 5, u32(2))));
    check(r.id === 125, 'Rstat');

    // Tcreate a new file under root (fid 1)
    r = parse(api.handle(frame(TCREATE, 6, Buffer.concat([
        u32(1), s('from-test.txt'), u32(0o644), Buffer.from([0]), s(''),
    ]))));
    check(r.id === 115, 'Rcreate file');

    // Twrite to the newly created fid 1
    r = parse(api.handle(frame(TWRITE, 7, Buffer.concat([
        u32(1), u64(0), u32(5), Buffer.from('abcde'),
    ]))));
    check(r.id === 119 && r.body.readUInt32LE(0) === 5, 'Rwrite 5 bytes');

    // Tclunk fid 1, then walk to it from a fresh attach
    api.handle(frame(TCLUNK, 8, u32(1)));
    api.handle(frame(TATTACH, 9, Buffer.concat([
        u32(9), u32(0xffffffff), s('nobody'), s(''), u32(0xffffffff),
    ])));
    r = parse(api.handle(frame(TWALK, 10, Buffer.concat([u32(9), u32(10), u16(1), s('from-test.txt')]))));
    check(r.id === 111 && r.body.readUInt16LE(0) === 1, 'created file is visible in share');
    check(fs.readFileSync(path.join(dir, 'from-test.txt')).toString() === 'abcde', 'host file has guest bytes');

    // Tremove
    r = parse(api.handle(frame(TREMOVE, 11, u32(10))));
    check(r.id === 123, 'Rremove');
    check(!fs.existsSync(path.join(dir, 'from-test.txt')), 'host file removed by guest');

    // Tflush echoes old tag
    r = parse(api.handle(frame(TFLUSH, 12, u16(0x4321))));
    check(r.id === 109 && r.tag === 0x4321, 'Rflush old tag');

    fs.rmSync(dir, { recursive: true, force: true });
    console.log('\narm9p wasm bridge: all checks passed');
}

try {
    main();
} catch (e) {
    console.error(e && e.stack ? e.stack : e);
    process.exit(1);
}
