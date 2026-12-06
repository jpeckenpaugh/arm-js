/*!
 * Javascript ARMv7 Emulator
 *
 * Copyright 2012, Ryota Ozaki
 * Dual licensed under the MIT or GPL Version 2 licenses.
 */

function VirtioMMIO(baseaddr, irq, gic) {
    this.baseaddr = baseaddr;
    this.irq = irq;
    this.gic = gic;

    this.read = new Array();
    this.write = new Array();
    this.data = new Array();

    this.MagicValue = this.baseaddr + 0x000;
    this.Version    = this.baseaddr + 0x004;
    this.DeviceID   = this.baseaddr + 0x008;
    this.VendorID   = this.baseaddr + 0x00c;
    this.HostFeatures     = this.baseaddr + 0x010;
    this.HostFeaturesSel  = this.baseaddr + 0x014;
    this.GuestFeatures    = this.baseaddr + 0x020;
    this.GuestFeaturesSel = this.baseaddr + 0x024;
    this.GuestPageSize    = this.baseaddr + 0x028;
    this.QueueSel    = this.baseaddr + 0x030;
    this.QueueNumMax = this.baseaddr + 0x034;
    this.QueueNum    = this.baseaddr + 0x038;
    this.QueueAlign  = this.baseaddr + 0x03c;
    this.QueuePFN    = this.baseaddr + 0x040;
    this.QueueNotify     = this.baseaddr + 0x050;
    this.InterruptStatus = this.baseaddr + 0x060;
    this.InterruptACK    = this.baseaddr + 0x064;
    this.Status = this.baseaddr + 0x070;
    this.ConfigSpace = this.baseaddr + 0x100;
    
    this.read[this.MagicValue] = stringToLong("virt");
    this.read[this.Version] = 1;
    this.read[this.DeviceID] = 0x9;  // 9P
    this.read[this.VendorID] = 0xffffffff;  // ANY

    virtio = this;

    this.data[this.Status] = 0;
    this.read[this.Status] = function() {
        display.log("[r]Status: " + virtio.data[virtio.Status].toString(2));
        return virtio.data[virtio.Status];
    };
    this.write[this.Status] = function(status) {
        //throw "Status";
        display.log("[w]Status: " + status.toString(2));
        virtio.data[virtio.Status] = status;
    };

    this.data[this.HostFeatures] = 1;  // == 9P_MOUNT_TAG (See include/linux/virtio_9p.h)
    this.read[this.HostFeatures] = function() {
        display.log("[r]HostFeatures: " + virtio.data[virtio.HostFeatures].toString(2));
        return virtio.data[virtio.HostFeatures];
    };
    this.write[this.HostFeaturesSel] = function(features) {
        display.log("[w]HostFeaturesSel: " + features.toString(2));
        // Do nothing
    };

    this.data[this.GuestFeatures] = 0;
    this.write[this.GuestFeatures] = function(features) {
        display.log("[w]GuestFeatures: " + features.toString(2));
        virtio.data[virtio.GuestFeatures] = features;
    };
    this.write[this.GuestFeaturesSel] = function(features) {
        display.log("[w]GuestFeaturesSel: " + features.toString(2));
        virtio.data[virtio.GuestFeaturesSel] = features;
    };

    this.data[this.GuestPageSize] = 0;
    this.write[this.GuestPageSize] = function(size) {
        display.log("[w]GuestPageSize: " + size);
        virtio.data[virtio.GuestPageSize] = size;
    };

    this.data[this.QueueSel] = 0;
    this.write[this.QueueSel] = function(sel) {
        display.log("[w]QueueSel: " + sel.toString(16));
        virtio.data[virtio.QueueSel] = sel;
    };

    //this.data[this.QueueNumMax] = 1024;  // Same as qemu
    this.data[this.QueueNumMax] = 256;  // Minimum
    this.data[this.QueueNum] = 0;
    this.read[this.QueueNumMax] = function() {
        display.log("[r]QueueNumMax: " + virtio.data[virtio.QueueNumMax]);
        return virtio.data[virtio.QueueNumMax];
    };
    this.write[this.QueueNum] = function(num) {
        display.log("[w]QueueNum: " + num);
        virtio.data[virtio.QueueNum] = num;
    };
    this.data[this.QueueAlign] = 0;
    this.write[this.QueueAlign] = function(align) {
        display.log("[w]QueueAlign: " + align.toString(16));
        virtio.data[virtio.QueueAlign] = align;
    };

    this.data[this.QueuePFN] = 0;
    this.write[this.QueuePFN] = function(pfn) {
        display.log("[w]QueuePFN: " + pfn.toString(16));
        virtio.data[virtio.QueuePFN] = pfn;
    };
    this.read[this.QueuePFN] = function() {
        display.log("[r]QueuePFN: " + virtio.data[virtio.QueuePFN].toString(16));
        return virtio.data[virtio.QueuePFN];
    };

    this.data[this.QueueNotify] = 0;
    this.write[this.QueueNotify] = function(index) {
        display.log("[w]QueueNotify: " + index);
        virtio.data[virtio.QueueNotify] = index;
        var ready = virtio._notify_callback(index);
        if (ready) {
            virtio.data[virtio.InterruptStatus] = 1 << 0;
            gic.send_interrupt(virtio.irq);
        }
    };
    this.data[this.InterruptStatus] = 1 << 0;  // VRING
    this.read[this.InterruptStatus] = function() {
        display.log("[r]InterruptStatus: " + virtio.data[virtio.InterruptStatus].toString(2));
        return virtio.data[virtio.InterruptStatus];
    };
    this.write[this.InterruptACK] = function(ack) {
        display.log("[w]InterruptACK: " + ack.toString(2));
        if (ack != virtio.data[virtio.InterruptStatus])
            throw "InterruptACK";
    };
}

VirtioMMIO.prototype.register_tagname = function(name) {
    this.read[this.ConfigSpace + 0] = name.length & 0xff;
    this.read[this.ConfigSpace + 1] = name.length >> 8;

    for (var i=0; i < name.length; i++)
        this.read[this.ConfigSpace + 2 + i] = name.charCodeAt(i);
};

VirtioMMIO.prototype.set_notify_callback = function(cb) {
    this._notify_callback = cb;
};

VirtioMMIO.prototype.get_queue_addr = function() {
    return this.data[this.QueuePFN] * this.data[this.GuestPageSize];
};

VirtioMMIO.prototype.get_queue_num = function() {
    return this.data[this.QueueNum];
};

VirtioMMIO.prototype.get_queue_align = function() {
    return this.data[this.QueueAlign];
};

VirtioMMIO.prototype.send_interrupt = function() {
    this.data[this.InterruptStatus] = 1 << 0;
    this.gic.send_interrupt(this.irq);
};

VirtioMMIO.prototype.save = function() {
    var params = new Object();
    for (var i in this.data) {
        params[i] = this.data[i];
    }
    return params;
};

VirtioMMIO.prototype.restore = function(params) {
    for (var i in this.data) {
        this.data[i] = params[i];
    }
};

/*
 * Virtio Vring
 */
function VirtioVring(memctlr, mmio) {
    this.memctlr = memctlr;
    this.mmio = mmio;

    this.mmio.set_notify_callback(this.notify_callback.bind(this));
}

VirtioVring.prototype.get_desc = function(index) {
    var addr = this.get_desc_addr() + index * 16;
    var memctlr = this.memctlr;
    // virtio spec: addr[8], len[4], flags[2], next[2]
    return {
        addr: memctlr.ld_word_fast(addr),
        len: memctlr.ld_word_fast(addr + 8),
        flags: memctlr.ld_halfword_fast(addr + 12),
        next: memctlr.ld_halfword_fast(addr + 14),
    };
};

VirtioVring.prototype.fill_desc = function(index, descaddr, len, next, flags) {
    var addr = this.get_desc_addr() + index * 16;
    var memctlr = this.memctlr;
    memctlr.st_word_fast(addr, descaddr);
    memctlr.st_word_fast(addr + 8, len);
    memctlr.st_halfword_fast(addr + 12, flags);
    memctlr.st_halfword_fast(addr + 14, next);
};

VirtioVring.prototype.consume_desc = function(desc_idx, desc_len) {
    var idx_addr = this.get_used_addr() + 2;
    var idx = this.memctlr.ld_halfword_fast(idx_addr);
    // The used ring holds only QueueNum entries: index it modulo the queue
    // size. Using the raw (unbounded) used index walks past the ring array
    // and overwrites adjacent guest memory after QueueNum completions.
    var num = this.mmio.get_queue_num() || 1;
    var used_addr = idx_addr + 2 + (idx % num) * 8;
    this.memctlr.st_word_fast(used_addr, desc_idx);
    this.memctlr.st_word_fast(used_addr + 4, desc_len);
    this.memctlr.st_halfword_fast(idx_addr, (idx + 1) & 0xffff);
    //this.dump_ring();
};

VirtioVring.prototype.notify_callback = function(index) {
    //this.dump_ring();
    return this._notify_callback(this.get_desc(index), index);
};

VirtioVring.prototype.set_notify_callback = function(cb) {
    this._notify_callback = cb;
};

VirtioVring.prototype.get_desc_addr = function() {
    return this.mmio.get_queue_addr();
};

VirtioVring.prototype.get_avail_addr = function() {
    return this.mmio.get_queue_addr() + this.mmio.get_queue_num() * 16;
};

VirtioVring.prototype.get_used_addr = function() {
    var num = this.mmio.get_queue_num();
    var addr = this.get_avail_addr() + 2 + 2 + 2 * num + 2;
    var align = this.mmio.get_queue_align();

    //display.log(addr.toString(16));
    // Skip padding
    if (addr & (align - 1)) {
        var mask = ~(align - 1);
        if (mask < 0)
            mask += 0x100000000;
        addr = (addr & mask) + align;
    }
    //display.log(addr.toString(16));
    return addr;
};

VirtioVring.prototype.kick = function() {
    this.mmio.send_interrupt();
};

VirtioVring.prototype.dump_ring = function() {
    var addr = this.mmio.get_queue_addr();
    var num = this.mmio.get_queue_num();
    var align = this.mmio.get_queue_align();
    var memctlr = this.memctlr;
    var i;
    var cur;
    var idx;

    cur = this.get_avail_addr();
    display.log("avail_flags: " + memctlr.ld_halfword_fast(cur).toString(2));
    cur += 2;
    var idx = memctlr.ld_halfword_fast(cur);
    display.log("avail_idx: " + idx);
    cur += 2;
    var items = [];
    for (i=0; i < idx; i++)
        items.push(memctlr.ld_halfword_fast(cur + (i * 2)).toString());
    display.log("available: " + items.join(" "));
    //display.log("available: " + memctlr.ld_halfword_fast(cur + idx * 2));
    cur += 2 * num;
    display.log("used_event_idx: " + memctlr.ld_halfword_fast(cur));

    cur = this.get_used_addr();
    display.log("used_flags: " + memctlr.ld_halfword_fast(cur).toString(2));
    cur += 2;
    idx = memctlr.ld_halfword_fast(cur);
    display.log("used_idx: " + idx);
    cur += 2;
    var items = [];
    for (i=0; i < idx; i++) {
        var id = memctlr.ld_word_fast(cur + (i * 8));
        var len = memctlr.ld_word_fast(cur + (i * 8 + 4));
        items.push("(" + id + "," + len + ")");
    }
    display.log("used_elem: " + items.join(" "));
    /*
    var id = memctlr.ld_word_fast(cur + (idx * 8));
    var len = memctlr.ld_word_fast(cur + (idx * 8 + 4));
    display.log("used: (" + id + "," + len + ")");
    */
    cur += 2 * num;
    display.log("avail_event_idx: " + memctlr.ld_halfword_fast(cur));
};


/*
 * Virtio 9P
 */
function Virtio9P(memctlr, vring) {
    this.memctlr = memctlr;
    this.vring = vring;
    this.net9p = new Net9p(this);

    this.vring.set_notify_callback(this.receive_request.bind(this));
}

Virtio9P.prototype._desc_chain = function(head_index, head_desc) {
    var chain = [];
    var idx = head_index;
    var d = head_desc;
    for (var n = 0; n < 256; n++) {
        chain.push({ index: idx, desc: d });
        if (!(d.flags & 1))  // VIRTQ_DESC_F_NEXT
            break;
        idx = d.next;
        d = this.vring.get_desc(idx);
    }
    return chain;
};

Virtio9P.prototype.receive_request = function(desc, head_index) {
    var memctlr = this.memctlr;
    if (head_index === undefined)
        head_index = 0;

    var chain = this._desc_chain(head_index, desc);
    var readable = [];
    var writable = [];
    var first_write = null;
    var total_readable = 0;
    for (var c = 0; c < chain.length; c++) {
        var item = chain[c];
        if (item.desc.flags & 2) { // VIRTQ_DESC_F_WRITE
            if (first_write === null)
                first_write = item.index;
            writable.push(item);
        } else if (first_write === null) {
            readable.push(item);
            total_readable += item.desc.len;
        }
    }

    var read_readable = function(off, n) {
        var out = [];
        var skip = off;
        for (var r = 0; r < readable.length && out.length < n; r++) {
            var d = readable[r].desc;
            if (skip >= d.len) {
                skip -= d.len;
                continue;
            }
            var take = Math.min(n - out.length, d.len - skip);
            for (var j = 0; j < take; j++)
                out.push(memctlr.ld_byte_fast(d.addr + skip + j));
            skip = 0;
        }
        return out;
    };

    var trace = (typeof process !== 'undefined' && process.env && process.env.HEADLESS_9P_TRACE);
    var hdr = read_readable(0, 7);
    if (hdr.length < 7)
        abort("9p: short request header");
    var size = (hdr[0] | (hdr[1] << 8) | (hdr[2] << 16) | (hdr[3] << 24)) >>> 0;
    var id = hdr[4];
    var tag = hdr[5] | (hdr[6] << 8);
    var header = { size: size, id: id, tag: tag };

    // TWRITE is special: the header is 23 bytes and the payload is carried
    // separately (zero-copy readable descriptors). The 9P `size` field may
    // cover only the header, so use the count field at offset 19.
    var needed = size;
    var count = 0;
    if (id === 118) {
        var cb = read_readable(19, 4);
        if (cb.length === 4) {
            count = (cb[0] | (cb[1] << 8) | (cb[2] << 16) | (cb[3] << 24)) >>> 0;
            needed = 23 + count;
        }
    }
    if (needed < 7)
        needed = 7;
    if (needed > total_readable) {
        if (trace)
            process.stderr.write("[9p-trace] truncation: needed=" + needed
                + " readable=" + total_readable + "\n");
        needed = total_readable;
    }

    var frame = new Array(needed);
    var pos = 0;
    for (var r = 0; r < readable.length && pos < needed; r++) {
        var d = readable[r].desc;
        for (var j = 0; j < d.len && pos < needed; j++)
            frame[pos++] = memctlr.ld_byte_fast(d.addr + j);
    }
    while (pos < needed)
        frame[pos++] = 0;

    // Patch the 9P size field so the engine sees a complete message.
    frame[0] = needed & 0xff;
    frame[1] = (needed >>> 8) & 0xff;
    frame[2] = (needed >>> 16) & 0xff;
    frame[3] = (needed >>> 24) & 0xff;

    // Keep the Rust9p adapter's view of the frame in sync with the
    // reconstructed zero-copy request.
    this.net9p.last = { size: needed, id: id, tag: tag };

    if (trace) {
        var chain_str = "";
        for (var t = 0; t < chain.length; t++)
            chain_str += chain[t].index + "{len=" + chain[t].desc.len
                + ",fl=" + chain[t].desc.flags + ",nx=" + chain[t].desc.next + "} ";
        process.stderr.write("[9p-trace] req id=" + id + " tag=" + tag.toString(16)
            + " size=" + size + " needed=" + needed + " count=" + count
            + " head=" + head_index + " first_write=" + first_write
            + " chain=[" + chain_str + "]\n");
    }

    // Remember the reply destination for the legacy async Net9p path.
    this._reply_start = first_write;
    this._head_index = head_index;

    var off = 7;
    var next_data = function() {
        return off < needed ? frame[off++] : null;
    };

    var reply = this.net9p.proto[id](id, tag, next_data);
    if (reply) {
        this._write_reply(reply, first_write, head_index);
        return true;
    }
    return false;
};

/*
 * Write a reply across the device-writable descriptor chain starting at
 * start_index. Linux uses scatter/gather: the first writable descriptor is
 * the 9P reply header, followed by payload descriptors.
 */
Virtio9P.prototype._write_reply = function(reply, start_index, head_index) {
    var memctlr = this.memctlr;
    if (start_index === undefined || start_index === null)
        start_index = 1;
    if (head_index === undefined)
        head_index = 0;

    var chain = this._desc_chain(start_index, this.vring.get_desc(start_index));
    var capacity = 0;
    var i;
    for (i = 0; i < chain.length; i++) {
        if (!(chain[i].desc.flags & 2))
            abort("9p: non-writable reply descriptor");
        capacity += chain[i].desc.len;
    }
    if (reply.length > capacity)
        abort("9p reply too long: " + reply.length + " > " + capacity);

    var pos = 0;
    for (i = 0; i < chain.length && pos < reply.length; i++) {
        var d = chain[i].desc;
        for (var j = 0; j < d.len && pos < reply.length; j++)
            memctlr.st_byte_fast(d.addr + j, reply[pos++]);
    }
    this.vring.consume_desc(head_index, reply.length);
};

Virtio9P.prototype.send_reply = function(reply) {
    this._write_reply(reply, this._reply_start, this._head_index);
    this.vring.kick();
};

