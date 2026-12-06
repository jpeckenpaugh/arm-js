#!/usr/bin/env node
/*
 * Node <-> arm9p/wasm bridge.
 *
 * Loads the arm9p wasm module and implements the `env.host_*` imports over a
 * real directory. `Rust9p` exposes the small `Net9p` surface that the existing
 * `Virtio9P.receive_request` expects, so it can be dropped in without touching
 * js/virtio.js.
 */

'use strict';

const fs = require('fs');
const nodePath = require('path');

const ERRNO = {
    EPERM: 1,
    ENOENT: 2,
    EIO: 5,
    EACCES: 13,
    EBUSY: 16,
    EEXIST: 17,
    ENOTDIR: 20,
    EISDIR: 21,
    EINVAL: 22,
    ENOSPC: 28,
    ENOTEMPTY: 39,
    ENAMETOOLONG: 36,
    ELOOP: 40,
    EOPNOTSUPP: 95,
    ENOTSUP: 95,
};

function errnoOf(e) {
    if (!e) return ERRNO.EIO;
    if (e.code && ERRNO[e.code]) return ERRNO[e.code];
    if (typeof e.errno === 'number' && e.errno > 0) return e.errno;
    return ERRNO.EIO;
}

function fail(code) {
    const e = new Error(code);
    e.code = code;
    return e;
}

class ShareFs {
    constructor(root) {
        this.root = nodePath.resolve(root);
        fs.mkdirSync(this.root, { recursive: true });
        if (!fs.statSync(this.root).isDirectory()) {
            throw new Error(`9p share is not a directory: ${this.root}`);
        }
        this.byPath = new Map();
        this.byId = new Map();
        this.next = 1;
    }

    idOf(p) {
        let id = this.byPath.get(p);
        if (id === undefined) {
            id = this.next++;
            this.byPath.set(p, id);
            this.byId.set(id, p);
        }
        return id;
    }

    pathOf(id) {
        const p = this.byId.get(id);
        if (p === undefined) throw fail('ENOENT');
        return p;
    }

    resolve(dirId, nameBuf) {
        const name = Buffer.isBuffer(nameBuf)
            ? nameBuf.toString('utf8')
            : String(nameBuf);
        if (name.length === 0 || name.includes('/') || name.includes('\0')) {
            throw fail('EINVAL');
        }
        const base = this.pathOf(dirId);
        const p = nodePath.resolve(base, name);
        if (p !== this.root && !p.startsWith(this.root + nodePath.sep)) {
            throw fail('EACCES');
        }
        return p;
    }

    rootId() {
        return this.idOf(this.root);
    }

    stat(entry) {
        return fs.statSync(this.pathOf(entry));
    }

    lookup(dir, name) {
        const p = this.resolve(dir, name);
        fs.statSync(p); // must exist
        return this.idOf(p);
    }

    read(entry, offset, count) {
        const p = this.pathOf(entry);
        const st = fs.statSync(p);
        if (st.isDirectory()) throw fail('EISDIR');
        const data = fs.readFileSync(p);
        const off = Number(offset);
        if (off >= data.length) return Buffer.alloc(0);
        return data.subarray(off, Math.min(off + count, data.length));
    }

    write(entry, offset, data) {
        const p = this.pathOf(entry);
        if (process.env.HEADLESS_9P_TRACE) {
            process.stderr.write(`[9p-trace] host_write entry=${entry} off=${offset} len=${data.length} path=${p}\n`);
        }
        const st = fs.statSync(p);
        if (st.isDirectory()) throw fail('EISDIR');
        let cur = st.size > 0 ? fs.readFileSync(p) : Buffer.alloc(0);
        const off = Number(offset);
        const need = off + data.length;
        if (cur.length < need) {
            const next = Buffer.alloc(need);
            cur.copy(next, 0);
            cur = next;
        }
        data.copy(cur, off);
        fs.writeFileSync(p, cur);
    }

    readdir(entry) {
        const p = this.pathOf(entry);
        const names = fs.readdirSync(p);
        const parts = [];
        for (const name of names) {
            const id = this.idOf(nodePath.join(p, name));
            const nb = Buffer.from(name, 'utf8');
            const head = Buffer.alloc(6);
            head.writeUInt32LE(id, 0);
            head.writeUInt16LE(nb.length, 4);
            parts.push(head, nb);
        }
        const count = Buffer.alloc(4);
        count.writeUInt32LE(names.length, 0);
        return Buffer.concat([count, ...parts]);
    }

    create(dir, name, isDir) {
        const p = this.resolve(dir, name);
        if (fs.existsSync(p)) throw fail('EEXIST');
        if (isDir) fs.mkdirSync(p);
        else fs.writeFileSync(p, Buffer.alloc(0), { flag: 'wx' });
        return this.idOf(p);
    }

    remove(entry) {
        const p = this.pathOf(entry);
        const st = fs.lstatSync(p);
        if (st.isDirectory()) fs.rmdirSync(p);
        else fs.unlinkSync(p);
        this.byPath.delete(p);
        this.byId.delete(entry);
    }

    rename(dir, oldName, newName) {
        const oldp = this.resolve(dir, oldName);
        const newp = this.resolve(dir, newName);
        const id = this.idOf(oldp);
        fs.renameSync(oldp, newp);
        this.byPath.delete(oldp);
        this.byPath.set(newp, id);
        this.byId.set(id, newp);
        return id;
    }

    truncate(entry) {
        const p = this.pathOf(entry);
        fs.truncateSync(p, 0);
        return entry;
    }
}

class Rust9pApi {
    constructor(wasm) {
        this.wasm = wasm;
        this.outCap = 70000; // > MAX_MSIZE + header
    }

    handle(frame) {
        const w = this.wasm;
        const reqLen = frame.length;
        const reqPtr = w.alloc(reqLen);
        const outPtr = w.alloc(this.outCap);

        new Uint8Array(w.memory.buffer).set(frame, reqPtr);

        const n = w.handle_request(reqPtr, reqLen, outPtr, this.outCap);

        let reply = null;
        if (n >= 0) {
            const mem = new Uint8Array(w.memory.buffer);
            reply = Buffer.from(mem.subarray(outPtr, outPtr + n));
        }

        w.dealloc(reqPtr, reqLen);
        w.dealloc(outPtr, this.outCap);

        if (!reply) throw new Error(`arm9p: reply needs ${-n} bytes`);
        return reply;
    }
}

function loadRust9p(wasmPath, rootDir) {
    const bytes = fs.readFileSync(wasmPath);
    const share = new ShareFs(rootDir);

    let wasm = null;
    const view = () => new Uint8Array(wasm.memory.buffer);
    const readBytes = (ptr, len) => Buffer.from(view().subarray(ptr, ptr + len));

    const wrap = (fn) => (...args) => {
        try {
            return fn(...args);
        } catch (e) {
            return -errnoOf(e);
        }
    };

    const imports = {
        env: {
            host_root: wrap(() => share.rootId()),
            host_lookup: wrap((dir, ptr, len) => share.lookup(dir, readBytes(ptr, len))),
            host_meta: wrap((entry, out) => {
                const st = share.stat(entry);
                const mem = view();
                mem[out] = st.isDirectory() ? 1 : 0;
                const size = Buffer.alloc(8);
                size.writeBigUInt64LE(BigInt(Math.trunc(st.size)));
                mem.set(size, out + 1);
                const mtime = Buffer.alloc(4);
                mtime.writeUInt32LE(st.mtimeMs >>> 0);
                mem.set(mtime, out + 9);
                const mode = Buffer.alloc(4);
                mode.writeUInt32LE((st.mode & 0o7777) >>> 0);
                mem.set(mode, out + 13);
                return 0;
            }),
            host_read: wrap((entry, lo, hi, count, out) => {
                const data = share.read(entry, lo + hi * 0x100000000, count);
                view().set(data, out);
                return data.length;
            }),
            host_write: wrap((entry, lo, hi, ptr, len) => {
                const data = readBytes(ptr, len);
                share.write(entry, lo + hi * 0x100000000, data);
                return len;
            }),
            host_readdir: wrap((entry, out, cap) => {
                const data = share.readdir(entry);
                if (data.length > cap) return -ERRNO.ENOSPC;
                view().set(data, out);
                return data.length;
            }),
            host_create: wrap((dir, ptr, len, isDir) =>
                share.create(dir, readBytes(ptr, len), isDir !== 0)),
            host_remove: wrap((entry) => {
                share.remove(entry);
                return 0;
            }),
            host_rename: wrap((dir, oldPtr, oldLen, newPtr, newLen) =>
                share.rename(dir, readBytes(oldPtr, oldLen), readBytes(newPtr, newLen))),
            host_truncate: wrap((entry) => share.truncate(entry)),
            host_now_ms: () => Date.now() >>> 0,
        },
    };

    const module = new WebAssembly.Module(bytes);
    const instance = new WebAssembly.Instance(module, imports);
    wasm = instance.exports;
    wasm.init();
    return new Rust9pApi(wasm);
}

/*
 * Drop-in for the subset of Net9p used by js/virtio.js::Virtio9P.
 * Because arm9p is synchronous, proto[id] returns the reply bytes directly.
 */
class Rust9p {
    constructor(api) {
        this.api = api;
        this.last = null;
        const self = this;
        this.proto = new Proxy({}, {
            get() {
                return (id, tag, next) => self.onRequest(id, tag, next);
            },
        });
    }

    get_header_size() {
        return 7;
    }

    unmarshal_header(bytes) {
        const b = Buffer.isBuffer(bytes) ? bytes : Buffer.from(bytes);
        if (b.length < 7) throw new Error('9p: short header');
        const header = {
            size: b.readUInt32LE(0),
            id: b[4],
            tag: b.readUInt16LE(5),
        };
        this.last = header;
        return header;
    }

    onRequest(id, tag, next) {
        const size = this.last ? this.last.size : 0;
        const bodyLen = Math.max(0, size - 7);
        const body = Buffer.alloc(bodyLen);
        let nulls = 0;
        for (let i = 0; i < bodyLen; i++) {
            const v = next();
            if (v == null) nulls++;
            body[i] = (v == null ? 0 : v) & 0xff;
        }
        if (process.env.HEADLESS_9P_TRACE) {
            process.stderr.write(`[9p-trace] frame id=${id} tag=${tag} size=${size} body=${bodyLen} nulls=${nulls}\n`);
        }

        const frame = Buffer.alloc(7 + bodyLen);
        frame.writeUInt32LE(7 + bodyLen, 0);
        frame[4] = id;
        frame.writeUInt16LE(tag, 5);
        body.copy(frame, 7);

        return this.api.handle(frame);
    }

    send_reply() {
        throw new Error('arm9p: unexpected asynchronous reply');
    }
}

module.exports = { loadRust9p, Rust9p };
