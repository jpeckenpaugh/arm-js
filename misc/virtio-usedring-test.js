#!/usr/bin/env node
/*
 * Fast unit test for the virtio used-ring writer.
 *
 *   node misc/virtio-usedring-test.js
 *
 * Regression for KI-8: VirtioVring.consume_desc must index the used-ring
 * array modulo QueueNum. Using the raw used index walks past the ring after
 * QueueNum completions and overwrites adjacent guest memory (observed as a
 * corrupted tty_struct after reading a few MiB over 9P).
 */

'use strict';

const fs = require('fs');
const path = require('path');
const vm = require('vm');

const ROOT = path.resolve(__dirname, '..');

// js/virtio.js is an ES5 browser global script. Load it with just the
// globals it references at definition time.
globalThis.display = { log() {} };
vm.runInThisContext(fs.readFileSync(path.join(ROOT, 'js/virtio.js'), 'utf8'),
    { filename: 'js/virtio.js' });

const UNTOUCHED = 0xaa;

function fakeMem(size) {
    const mem = new Uint8Array(size).fill(UNTOUCHED);
    return {
        mem,
        ld_halfword_fast(a) { return mem[a] | (mem[a + 1] << 8); },
        st_halfword_fast(a, v) {
            mem[a] = v & 0xff;
            mem[a + 1] = (v >>> 8) & 0xff;
        },
        st_word_fast(a, v) {
            mem[a] = v & 0xff;
            mem[a + 1] = (v >>> 8) & 0xff;
            mem[a + 2] = (v >>> 16) & 0xff;
            mem[a + 3] = (v >>> 24) & 0xff;
        },
        ld_word_fast(a) {
            return (mem[a] | (mem[a + 1] << 8) | (mem[a + 2] << 16)
                | (mem[a + 3] << 24)) >>> 0;
        },
    };
}

function makeVring(memctlr, num, usedBase) {
    const vring = Object.create(VirtioVring.prototype);
    vring.memctlr = memctlr;
    vring.mmio = { get_queue_num() { return num; } };
    vring.get_used_addr = function () { return usedBase; };
    return vring;
}

function check(cond, msg) {
    if (!cond) throw new Error('FAIL: ' + msg);
    console.log('ok  ' + msg);
}

function main() {
    const NUM = 8;
    const USED = 512;                 // used ring: flags(2) idx(2) ring[8] used_event(2)
    const RING = USED + 4;
    const RING_END = RING + NUM * 8;  // 512 + 4 + 64 = 580
    const memctlr = fakeMem(1024);
    const vring = makeVring(memctlr, NUM, USED);

    // Used-ring header and slot array start zeroed; everything else is a
    // guard byte so an out-of-bounds write is visible.
    for (let a = USED; a < RING_END; a++)
        memctlr.mem[a] = 0;

    // Simulate more completions than ring slots. After the fix each slot is
    // reused; before the fix writes march off the end of the ring array.
    for (let i = 0; i < 20; i++) {
        const len = 11 + i;
        vring.consume_desc(0, len);

        check(memctlr.ld_halfword_fast(USED + 2) === i + 1,
            `used idx is ${i + 1} after completion ${i}`);
        const slot = i % NUM;
        check(memctlr.ld_word_fast(RING + slot * 8) === 0
            && memctlr.ld_word_fast(RING + slot * 8 + 4) === len,
            `completion ${i} lands in ring slot ${slot} (wrapped)`);
    }

    let leaked = -1;
    for (let a = RING_END; a < memctlr.mem.length; a++) {
        if (memctlr.mem[a] !== UNTOUCHED) { leaked = a; break; }
    }
    check(leaked === -1,
        'no writes past the used-ring array (first leak at ' + leaked + ')');

    // The used index is a 16-bit field and must wrap back to zero.
    memctlr.st_halfword_fast(USED + 2, 0xffff);
    vring.consume_desc(0, 7);
    check(memctlr.ld_halfword_fast(USED + 2) === 0,
        'used idx wraps 0xffff -> 0');
    check(memctlr.ld_word_fast(RING + (0xffff % NUM) * 8 + 4) === 7,
        'completion at idx 0xffff uses slot 7');

    console.log('virtio used-ring test passed');
}

main();
