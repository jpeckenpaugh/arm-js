/*!
 * Javascript ARMv7 Emulator
 *
 * Copyright 2012, Ryota Ozaki
 * Dual licensed under the MIT or GPL Version 2 licenses.
 */

/*
 * Test-only fault injection for the determinism negative control.  When set,
 * now_ns() adds a host-clock-derived term even in deterministic mode, so two
 * instruction-budgeted boots diverge.  Read once at load; default off keeps
 * the guest-visible time path byte-identical to the normal deterministic mode.
 */
var HEADLESS_INJECT_TIME_LEAK = (typeof process !== 'undefined' && process &&
    process.env && process.env.HEADLESS_INJECT_TIME_LEAK === '1');

function Device() {
    this.baseaddr = 0;
    this.read = new Array();
    this.write = new Array();
    this.data = new Object();

    // Peripheral Identification Registers
    this.read[this.baseaddr + 0xfe0] = 0;
    this.read[this.baseaddr + 0xfe4] = 0;
    this.read[this.baseaddr + 0xfe8] = 0;
    this.read[this.baseaddr + 0xfec] = 0;
    this.read[this.baseaddr + 0xff0] = 0;
    this.read[this.baseaddr + 0xff4] = 0;
    this.read[this.baseaddr + 0xff8] = 0;
    this.read[this.baseaddr + 0xffc] = 0;
};

Device.prototype.register_readonly = function(name, initval, cb_r) {
    if (cb_r) {
        this.data[name] = initval;
        this.read[this[name]] = cb_r;
    } else {
        this.read[this[name]] = initval;
    }
};

Device.prototype.register_writeonly = function(name, cb_w) {
    if (cb_w) {
        this.write[this[name]] = cb_w;
    } else {
        var that = this;
        this.write[this[name]] = function(word) {
            that.data[name] = word;
        };
    }
};

Device.prototype.register_writable = function(name, initval, cb_r, cb_w) {
    this.data[name] = initval;
    var that = this;
    if (cb_r) {
        this.read[this[name]] = cb_r;
    } else {
        this.read[this[name]] = function() {
            return that.data[name];
        };
    }
    if (cb_w) {
        this.write[this[name]] = cb_w;
    } else {
        this.write[this[name]] = function(word) {
            that.data[name] = word;
        };
    }
};

Device.prototype.save = function() {
    var params = new Object();
    for (var i in this.data) {
        params[i] = this.data[i];
    }
    return params;
};

Device.prototype.restore = function(params) {
    for (var i in this.data) {
        this.data[i] = params[i];
    }
};

/*
 * System Registers
 */
function SystemRegisters(baseaddr, options) {
    this.baseaddr = baseaddr;

    this.ID          = this.baseaddr + 0x00;
    this.SW          = this.baseaddr + 0x04;
    this.LED         = this.baseaddr + 0x08;
    this.CLOCK_24MHZ = this.baseaddr + 0x5c;
    this.MISC        = this.baseaddr + 0x60;
    this.PROCID0     = this.baseaddr + 0x84;
    this.CFGDATA     = this.baseaddr + 0xa0;
    this.CFGCTRL     = this.baseaddr + 0xa4;
    this.CFGSTAT     = this.baseaddr + 0xa8;

    var that = this;

    var id = 0;
    id = bitops.set_bits(id, 31, 28, 1); // Rev B
    id = bitops.set_bits(id, 27, 16, 0x190); // HBI
    id = bitops.set_bits(id, 15, 12, 0xf); // all builds
    id = bitops.set_bits(id, 11, 8, 0x5); // AXI
    id = bitops.set_bits(id, 7, 0, 0); // FPGA build
    this.register_readonly("ID", id);

    this.register_readonly("SW", 0);
    this.register_readonly("LED", 0);
    this.register_readonly("MISC", 0);

    var procid0 = 0;
    //procid0 = bitops.set_bits(procid0, 31, 24, 0x12); // Cortex-A5
    procid0 = bitops.set_bits(procid0, 31, 24, 0x0c); // CA9x4
    procid0 = bitops.set_bits(procid0, 11, 0, 0x191); // CoreTile Express
    this.register_readonly("PROCID0", procid0);

    // 24 MHz clock: derived from the single emulator time source (now_ns())
    // so it is instruction-driven in HEADLESS_DETERMINISTIC_TIME mode instead
    // of leaking host wall time into the guest's sched_clock.
    this.register_writable("CLOCK_24MHZ", 0, function() {
        var sys = that.system;
        var now = sys ? sys.now_ns() : 0;
        // 24 MHz => 24 cycles per microsecond (1000 ns).
        return Math.floor(now * 24 / 1000) % 0x100000000;
    }, function(word) {
        throw "24MHz clock write";
    });

    this.register_writable("CFGDATA", 0);
    this.register_writable("CFGCTRL", 0, null, function(word) {
        that.data["CFGCTRL"] = bitops.clear_bit(word, 31);  // not busy
        that.data["CFGSTAT"] = 1;  // set complete
    });
    this.register_writable("CFGSTAT", 0);
}

SystemRegisters.prototype = new Device();

SystemRegisters.prototype.dump = function() {
    display.log("CLOCK_24MHz=" + this.data["CLOCK_24MHZ"]);
    display.log("CFGDATA=" + this.data["CFGDATA"].toString(16));
    display.log("CFGCTRL=" + this.data["CFGCTRL"].toString(16));
    display.log("CFGSTAT=" + this.data["CFGSTAT"].toString(16));
};


function UnimplementedDevice(baseaddr) {
    this.baseaddr = baseaddr;
};

UnimplementedDevice.prototype = new Device();


function GenericInterruptController(baseaddr) {
    this.baseaddr = baseaddr;

    this.enabled = false;
    this.pending_interrupts = new Array();
    this.sent_irqs = new Array();

    this.n_supported_irqs = 64;
    // 64 = 32 * (ITLinesNumber + 1)
    this.ITLinesNumber = this.n_supported_irqs / 32 - 1;
    this.n_supported_cpus = 1;
    this.CPUNumber = 0;

    this.DCR  = this.baseaddr + 0x1000;
    this.ICTR = this.baseaddr + 0x1004;
    this.CICR = this.baseaddr + 0x0100;
    this.IPMR = this.baseaddr + 0x0104;
    this.IAR  = this.baseaddr + 0x010c;
    this.EOIR = this.baseaddr + 0x0110;
    this.ICDIPTR = this.baseaddr + 0x0800;
    this.ICFR = this.baseaddr + 0x1c00;
    this.IPTR = this.baseaddr + 0x1800;
    this.IPR  = this.baseaddr + 0x1400;
    this.ICER = this.baseaddr + 0x1180;
    this.ISER = this.baseaddr + 0x1100;

    var that = this;

    /*
     * Distributor registers
     */
    // Distributor Control Register
    this.register_writable("DCR", 0, null, function(word) {
        if (bitops.get_bit(word, 0)) {
            that.enabled = true;
            display.log("GIC: started monitoring interrupts");
        } else {
            that.enabled = false;
            display.log("GIC: stopped monitoring interrupts");
        }
        return that.data["DCR"] = word;
    });

    // Interrupt Controller Type Register
    // [4:0]: ITLinesNumber
    // TODO
    var ictr = 0;
    ictr = bitops.set_bits(ictr, 7, 5, this.CPUNumber);
    ictr = bitops.set_bits(ictr, 4, 0, this.ITLinesNumber);
    this.register_readonly("ICTR", ictr);

    var i;
    // Interrupt Configuration Registers
    for (i=0; i < 2*(this.ITLinesNumber+1); i++) {
        this["ICFR" + i] = this.ICFR + i*4;
        this.register_writable("ICFR" + i, 0);
    }
    // Interrupt Processor Targets Registers
    for (i=0; i < 8*(this.ITLinesNumber+1); i++) {
        this["IPTR" + i] = this.IPTR + i*4;
        this.register_writable("IPTR" + i, 0x01010101);
    }
    // Interrupt Priority Registers
    for (i=0; i < 8*(this.ITLinesNumber+1); i++) {
        this["IPR" + i] = this.IPR + i*4;
        this.register_writable("IPR" + i, 0);
    }
    // Interrupt Clear-Enable Registers
    for (i=0; i < (this.ITLinesNumber+1); i++) {
        this["ICER" + i] = this.ICER + i*4;
        this.register_writable("ICER" + i, 0);
    }
    // Interrupt Set-Enable Registers
    for (i=0; i < (this.ITLinesNumber+1); i++) {
        this["ISER" + i] = this.ISER + i*4;
        this.register_writable("ISER" + i, 0);
    }

    /*
     * CPU interface registers
     */
    // CPU Interface Control Register
    this.register_writable("CICR", 0);

    // Interrupt Priority Mask Register
    this.register_writable("IPMR", 0, function() {
            return that.data["IPMR"];
        },
        function(word) {
            that.data["IPMR"] = word;
        });

    // Interrupt Acknowledge Register
    this.register_readonly("IAR", 0, function() {
        if (that.sent_irqs.length === 0) {
            // There is no pending IRQ
            return 1023;
        }
        var irq = that.sent_irqs[0];
        //display.log("irq=" + irq);
        return irq;
    });

    // End of Interrupt Register
    this.register_writeonly("EOIR", function(word) {
        if (that.sent_irqs.length === 0)
            return;
        var eoi = word & 0x3ff;
        if (that.sent_irqs[0] == eoi)
            that.sent_irqs.shift();
        else
            throw "irq != eoi";
    });

    // Interrupt Configuration Registers
    this.register_writable("ICDIPTR", 0x01010101,
        function() {
            return 0x01010101;
        }, function(word) {
            that.data["ICDIPTR"] = word;
    });
}

GenericInterruptController.prototype = new Device();

GenericInterruptController.prototype.save = function() {
    params = Device.prototype.save.call(this);
    params.pending_interrupts = this.pending_interrupts;
    params.sent_irqs = this.sent_irqs;
    return params;
};

GenericInterruptController.prototype.restore = function(params) {
    Device.prototype.restore.call(this, params);
    if (bitops.get_bit(this.data["DCR"], 0))
        this.enabled = true;
    else
        this.enabled = false;
    this.pending_interrupts = params.pending_interrupts;
    this.sent_irqs = params.sent_irqs;
};

GenericInterruptController.prototype.is_pending = function() {
    return this.enabled && this.pending_interrupts.length > 0;
};

GenericInterruptController.prototype.send_interrupt = function(irq) {
    if (this.pending_interrupts[this.pending_interrupts.length-1] == irq)
        return;
    this.pending_interrupts.push(irq);
};

GenericInterruptController.prototype.pick_interrupt = function() {
    var irq = this.pending_interrupts.shift();
    if (irq === null)
        throw "irq === null";
    //display.log(irq);
    this.sent_irqs.push(irq);
    return irq;
};

GenericInterruptController.prototype.dump = function() {
    var i;
    var name;
    var val;
    display.log("Enable=" + (this.enabled ? "enabled" : "disabled"));
    display.log("# of IRQs=" + this.n_supported_irqs + "(ITLinesNumber=" + this.ITLinesNumber + ")");
    display.log("# of CPUs=" + this.n_supported_cpus + "(CPUNumber=" + this.CPUNumber + ")");
    display.log("DCR=" + toStringHex32(this.data["DCR"]));
    display.log("ICTR=" + toStringHex32(this.data["ICTR"]));

    var header = "ICFR:\t";
    var msgs = new Array();
    for (i=0; i < 2*(this.ITLinesNumber+1); i++) {
        name = "ICFR" + i;
        val = this.data[name];
        msgs.push(toStringHex32(val));
    }
    display.log(header + msgs.join(" "));

    header = "IPTR:\t";
    msgs = new Array();
    for (i=0; i < 8*(this.ITLinesNumber+1); i++) {
        name = "IPTR" + i;
        val = this.data[name];
        msgs.push(toStringHex32(val));
    }
    display.log(header + msgs.join(" "));

    header = "IPR :\t";
    msgs = new Array();
    for (i=0; i < 8*(this.ITLinesNumber+1); i++) {
        name = "IPR" + i;
        val = this.data[name];
        msgs.push(toStringHex32(val));
    }
    display.log(header + msgs.join(" "));

    header = "ICER:\t";
    msgs = new Array();
    for (i=0; i < (this.ITLinesNumber+1); i++) {
        name = "ICER" + i;
        val = this.data[name];
        msgs.push(toStringHex32(val));
    }
    display.log(header + msgs.join(" "));

    header = "ISER:\t";
    msgs = new Array();
    for (i=0; i < (this.ITLinesNumber+1); i++) {
        name = "ISER" + i;
        val = this.data[name];
        msgs.push(toStringHex32(val));
    }
    display.log(header + msgs.join(" "));

    display.log("CICR=" + toStringHex32(this.data["CICR"]));
    display.log("IPMR=" + toStringHex32(this.data["IPMR"]));
};

/*
 * ARM Dual-Timer Module (SP804)
 */
function DualTimer(baseaddr, irq, gic) {
    this.baseaddr = baseaddr;
    this.irq = irq;
    this.gic = gic;
    // Set by VersatileExpress to the owning System; supplies now_ns().
    this.system = null;

    // Opt-in tracing for KI-1 (headless only). Off by default, zero effect
    // in the browser where `process` is undefined.
    this.timer_debug = !!(typeof process !== 'undefined' && process &&
        process.env && process.env.HEADLESS_TIMER_DEBUG);
    this.timer_debug_reads = {1: 0, 2: 0};

    this.TIMCLK = 1000000;  // 1 MHz clock pulse input
    this.NS_PER_TICK = 1000000000 / this.TIMCLK;  // 1000 ns @ prescale 1:1

    // Free-running counter state, derived from System.now_ns():
    //   start_ns     time at which the counter held start_value
    //   start_value  counter value at start_ns
    //   next_deadline_ns  absolute time of the next interrupt (Infinity none)
    //   timeout      host setTimeout handle (realtime mode only)
    this.tstate = {
        1: {start_ns: 0, start_value: 0, next_deadline_ns: Infinity, timeout: null},
        2: {start_ns: 0, start_value: 0, next_deadline_ns: Infinity, timeout: null},
    };

    this.Load1    = this.baseaddr + 0x00;
    this.Load2    = this.baseaddr + 0x20;
    this.Value1   = this.baseaddr + 0x04;
    this.Value2   = this.baseaddr + 0x24;
    this.Control1 = this.baseaddr + 0x08;
    this.Control2 = this.baseaddr + 0x28;
    this.IntClr1  = this.baseaddr + 0x0c;
    this.IntClr2  = this.baseaddr + 0x2c;

    var that = this;

    // Load Register, TimerXLoad
    this.register_writable("Load1", 0, null, function(word) {
        word = word >>> 0;
        that.data["Load1"] = word;
        // Writing Load reloads the counter immediately.
        var st = that.tstate[1];
        st.start_ns = that._now();
        st.start_value = word;
        that.data["Value1"] = word;
        that.program(1);
        if (that.timer_debug)
            that.trace_log("write Load1=" + toStringHex32(word) +
                " (Value1 set to Load1)");
    });

    this.register_writable("Load2", 0, null, function(word) {
        word = word >>> 0;
        that.data["Load2"] = word;
        var st = that.tstate[2];
        st.start_ns = that._now();
        st.start_value = word;
        that.data["Value2"] = word;
        that.program(2);
        if (that.timer_debug)
            that.trace_log("write Load2=" + toStringHex32(word) +
                " (Value2 set to Load2)");
    });

    // Current Value Register, TimerXValue
    // Read-only
    this.register_writable("Value1", 0xffffffff, null, function(word) {
        // NOP
        // This is a Linux kernel bug??
    });

    this.register_writable("Value2", 0xffffffff, null, function(word) {
        // NOP
        // This is a Linux kernel bug??
    });

    // Trace the counter reads (the clocksource reads these registers).
    // Values are interpolated from now_ns() so they advance continuously
    // between timer ticks rather than in a 10 ms staircase.
    this.read[this.Value1] = function() {
        var v = that.value_of(1);
        that.data["Value1"] = v;
        if (that.timer_debug)
            that.trace_value_read(1, v);
        return v;
    };

    this.read[this.Value2] = function() {
        var v = that.value_of(2);
        that.data["Value2"] = v;
        if (that.timer_debug)
            that.trace_value_read(2, v);
        return v;
    };

    // Control Register, TimerXControl
    this.data["Control1"] = {En:0, Mode:0, IntEnable:1, Pre:0, Size:0, OneShot:0, value:0};
    this.register_writeonly("Control1", this.write_Control1.bind(this));

    this.data["Control2"] = {En:0, Mode:0, IntEnable:1, Pre:0, Size:0, OneShot:0, value:0};
    this.register_writeonly("Control2", this.write_Control2.bind(this));

    // Interrupt Clear Register. TimerXIntClr
    this.register_writeonly("IntClr1", function(word) {
        // TODO
        //display.log("IntClr1: " + word);
    });

    this.register_writeonly("IntClr2", function(word) {
        // TODO
        //display.log("IntClr2: " + word);
    });

    // The 250 ms snapshot is host-timed; in deterministic mode it would make
    // the debug trace nondeterministic even though guest time is not.
    var deterministic = typeof process !== 'undefined' && process &&
        process.env && process.env.HEADLESS_DETERMINISTIC_TIME === '1';
    if (this.timer_debug && !deterministic) {
        this.timer_debug_dump = setInterval(function() {
            that.trace_snapshot();
        }, 250);
        if (this.timer_debug_dump.unref)
            this.timer_debug_dump.unref();
    }
}

DualTimer.prototype = new Device();

DualTimer.prototype.trace_log = function(msg) {
    process.stderr.write("[sp804] " + msg + "\n");
};

DualTimer.prototype.trace_control = function(id, word, ctl) {
    this.trace_log("write Control" + id + "=" + toStringHex32(word) +
        " En=" + ctl.En + " Mode=" + ctl.Mode +
        " OneShot=" + ctl.OneShot + " IntEnable=" + ctl.IntEnable +
        " Pre=" + ctl.Pre + " Size=" + ctl.Size);
};

DualTimer.prototype.trace_value_read = function(id, value) {
    var n = ++this.timer_debug_reads[id];
    if (n <= 50 || (n % 5000) === 0)
        this.trace_log("read Value" + id + " #" + n + "=" + toStringHex32(value));
};

DualTimer.prototype.trace_snapshot = function() {
    this.trace_log("snapshot now_ns=" + Math.round(this._now()) +
        " Value1=" + toStringHex32(this.value_of(1)) +
        " Value2=" + toStringHex32(this.value_of(2)) +
        " Load1=" + toStringHex32(this.data["Load1"]) +
        " Load2=" + toStringHex32(this.data["Load2"]) +
        " Control1=" + toStringHex32(this.data["Control1"].value) +
        " Control2=" + toStringHex32(this.data["Control2"].value) +
        " deadline1_ns=" + this.tstate[1].next_deadline_ns +
        " deadline2_ns=" + this.tstate[2].next_deadline_ns);
};

DualTimer.prototype._now = function() {
    return this.system ? this.system.now_ns() : 0;
};

DualTimer.prototype.prescale = function(ctl) {
    switch (ctl.Pre) {
        case 0: return 1;
        case 1: return 16;
        case 2: return 256;
        default: return 256;
    }
};

// Wrap period in cycles. Periodic mode reloads from Load, so the period is
// Load+1 (Load=0xffffffff is effectively a 32-bit free-runner). Free-running
// mode wraps at the counter width.
DualTimer.prototype.period_cycles = function(id, ctl) {
    if (ctl.Mode) {
        var load = this.data["Load" + id] >>> 0;
        if (ctl.Size)
            return load + 1;  // 0xffffffff -> 4294967296
        return (load & 0xffff) + 1;
    }
    return ctl.Size ? 4294967296 : 65536;
};

// Counter value at `now` (default: now_ns()), interpolated between IRQs.
DualTimer.prototype.value_of = function(id, now) {
    if (now === undefined)
        now = this._now();
    var st = this.tstate[id];
    var ctl = this.data["Control" + id];
    if (!ctl || !ctl.En)
        return st.start_value >>> 0;
    var ns_per_cycle = this.NS_PER_TICK * this.prescale(ctl);
    var elapsed = Math.floor((now - st.start_ns) / ns_per_cycle);
    if (elapsed < 0)
        elapsed = 0;
    var v = st.start_value - elapsed;
    if (ctl.OneShot) {
        if (v < 0)
            v = 0;
        return v >>> 0;
    }
    var period = this.period_cycles(id, ctl);
    v = ((v % period) + period) % period;
    return v >>> 0;
};

// Absolute time of the next interrupt, derived from Load/Control + now.
DualTimer.prototype.deadline_for = function(id, now) {
    var ctl = this.data["Control" + id];
    if (!ctl || !ctl.En || !ctl.IntEnable)
        return Infinity;
    var st = this.tstate[id];
    var ns_per_cycle = this.NS_PER_TICK * this.prescale(ctl);
    var elapsed = Math.floor((now - st.start_ns) / ns_per_cycle);
    if (elapsed < 0)
        elapsed = 0;
    var e;
    if (ctl.OneShot) {
        // Interrupt when the counter reaches zero, once.
        e = st.start_value;
        if (e <= elapsed)
            return now;
    } else {
        var period = this.period_cycles(id, ctl);
        var v = st.start_value % period;
        // Smallest e > elapsed with value (v - e) mod period == 0.
        var k = Math.floor((elapsed - v) / period) + 1;
        e = v + k * period;
        while (e <= elapsed)
            e += period;
        if (e <= 0)
            e = period;
    }
    return st.start_ns + e * ns_per_cycle;
};

// Recompute the deadline and (realtime mode only) arm a host timeout.
DualTimer.prototype.program = function(id) {
    var st = this.tstate[id];
    var now = this._now();
    if (st.timeout) {
        clearTimeout(st.timeout);
        st.timeout = null;
    }
    st.next_deadline_ns = this.deadline_for(id, now);
    if (this.timer_debug && isFinite(st.next_deadline_ns))
        this.trace_log("timer" + id + " deadline +" +
            Math.round(st.next_deadline_ns - now) + "ns");
    var deterministic = this.system && this.system.deterministic_time;
    if (!deterministic && isFinite(st.next_deadline_ns)) {
        var delay = (st.next_deadline_ns - now) / 1e6;
        if (!(delay > 0))
            delay = 0;
        st.timeout = setTimeout(this.timeout_timer.bind(this, id), delay);
    }
};

DualTimer.prototype._write_control = function(id, ctl) {
    var now = this._now();
    var st = this.tstate[id];
    var old = this.data["Control" + id];
    if (old && old.En)
        st.start_value = this.value_of(id, now);
    this.data["Control" + id] = ctl;
    st.start_ns = now;
    if (this.timer_debug)
        this.trace_log("Control" + id + " start Value" + id + "=" +
            toStringHex32(st.start_value));
    this.program(id);
};

DualTimer.prototype._write_Control1 = function(ctl) {
    this._write_control(1, ctl);
};

DualTimer.prototype.write_Control1 = function(word) {
    var ctl = this.parse_control_register(word);
    if (this.timer_debug)
        this.trace_control(1, word, ctl);
    this._write_Control1(ctl);
};

DualTimer.prototype._write_Control2 = function(ctl) {
    this._write_control(2, ctl);
};

DualTimer.prototype.write_Control2 = function(word) {
    var ctl = this.parse_control_register(word);
    if (this.timer_debug)
        this.trace_control(2, word, ctl);
    this._write_Control2(ctl);
};

DualTimer.prototype.restore = function(params) {
    Device.prototype.restore.call(this, params);
    this._write_Control1(this.data["Control1"]);
    this._write_Control2(this.data["Control2"]);
};

DualTimer.prototype.next_deadline_ns = function() {
    return Math.min(this.tstate[1].next_deadline_ns,
        this.tstate[2].next_deadline_ns);
};

// Deterministic mode: called at every instruction boundary by System.loop.
DualTimer.prototype.poll = function(now) {
    for (var k in this.tstate) {
        var id = k | 0;
        if (now >= this.tstate[id].next_deadline_ns)
            this.fire(id);
    }
};

DualTimer.prototype.fire = function(id) {
    var ctl = this.data["Control" + id];
    if (this.timer_debug)
        this.trace_log("timeout timer" + id +
            " Value1=" + toStringHex32(this.value_of(1)) +
            " Value2=" + toStringHex32(this.value_of(2)) +
            " Load1=" + toStringHex32(this.data["Load1"]) +
            " Load2=" + toStringHex32(this.data["Load2"]));
    var st = this.tstate[id];
    // Avoid re-firing in the same poll before program() recomputes.
    st.next_deadline_ns = Infinity;
    if (ctl.IntEnable)
        this.gic.send_interrupt(this.irq);
    if (!ctl.OneShot && ctl.En) {
        this.program(id);
    } else if (this.timer_debug) {
        this.trace_log("timer" + id + " one-shot/disabled; no reschedule");
    }
};

// Realtime-mode host callback. Re-check the deadline: the host timer may fire
// slightly early; in that case re-arm for the remainder.
DualTimer.prototype.timeout_timer = function(id) {
    var st = this.tstate[id];
    st.timeout = null;
    var now = this._now();
    if (now < st.next_deadline_ns) {
        this.program(id);
        return;
    }
    this.fire(id);
};

// Backwards-compatible names (older code/tests may call these directly).
DualTimer.prototype.timeout_timer1 = function() {
    this.timeout_timer(1);
};

DualTimer.prototype.timeout_timer2 = function() {
    this.timeout_timer(2);
};

DualTimer.prototype.parse_control_register = function(value) {
    var ctl = {En:0, Mode:0, IntEnable:0, Pre:0, Size:0, OneShot:0, value:0};
    ctl.En = bitops.get_bit(value, 7);
    ctl.Mode = bitops.get_bit(value, 6);
    ctl.IntEnable = bitops.get_bit(value, 5);
    ctl.Pre = bitops.get_bits(value, 3, 2);
    ctl.Size = bitops.get_bit(value, 1);
    ctl.OneShot = bitops.get_bit(value, 0);
    ctl.value = value;
    return ctl;
};

DualTimer.prototype.dump_timer = function(id) {
    var ctl = this.data["Control" + id];
    var header = "" + id + ": ";
    var msgs = new Array();
    msgs.push("value=" + toStringHex32(this.value_of(id)));
    msgs.push("load=" + toStringHex32(this.data["Load" + id]));
    msgs.push("En=" + (ctl.En ? "enabled" : "disabled"));
    msgs.push("Mode=" + (ctl.Mode ? "periodic" : "free-running"));
    msgs.push("IntEnable=" + (ctl.IntEnable ? "enabled" : "disabled"));
    switch (ctl.Pre) {
        case 0:
            // 0 stages of prescale, clock is divided by 1
            msgs.push("Pre=0:1");
            break;
        case 1:
            // 4 stages of prescale, clock is divided by 16
            msgs.push("Pre=4:16");
            break;
        case 2:
            // 8 stages of prescale, clock is divided by 256
            msgs.push("Pre=8:256");
            break;
        case 3:
        default:
            throw "Pre" + ctl.Pre;
            break;
    }
    msgs.push("Size=" + (ctl.Size ? "32bit" : "16bit"));
    msgs.push("OneShot=" + (ctl.OneShot ? "oneshot" : "wrapping"));
    display.log(header + msgs.join(', '));
};

DualTimer.prototype.dump = function() {
    this.dump_timer(1);
    this.dump_timer(2);
};

/*
 * PrimeXsys System Controller (SP810)
 */
function SystemController(baseaddr) {
    this.baseaddr = baseaddr;

    this.CTRL0 = this.baseaddr + 0x0000;
    this.CTRL1 = this.baseaddr + 0xa000;

    var ctrl0 = 0;
    ctrl0 = bitops.set_bit(ctrl0, 15, 1);
    ctrl0 = bitops.set_bit(ctrl0, 17, 1);
    ctrl0 = bitops.set_bit(ctrl0, 19, 1);
    ctrl0 = bitops.set_bit(ctrl0, 21, 1);
    this.register_readonly("CTRL0", ctrl0);

    this.register_readonly("CTRL1", 0);
}

SystemController.prototype = new Device();

/*
 * I/O
 */
function SystemIO(options) {
    this.read = new Array();
    this.write = new Array();
    this.name = new Array();
}

SystemIO.prototype.register_io = function(name, target) {
    var addr;
    for (addr in target.read) {
        this.read[addr] = target.read[addr];
        this.name[addr] = name;
    }
    for (addr in target.write) {
        this.write[addr] = target.write[addr];
        this.name[addr] = name;
    }
};

SystemIO.prototype.ld_byte = function(addr) {
    if (this.read[addr] === undefined)
        throw "Unknown IO read from: " + addr.toString(16);
    else if (typeof(this.read[addr]) == "function")
        return this.read[addr]();
    else
        return this.read[addr];
};

SystemIO.prototype.st_byte = function(addr, onebyte) {
    if (this.write[addr] === undefined)
        throw "Unknown IO write(" + onebyte.toString(16) + ") to: " + addr.toString(16);
    return this.write[addr](onebyte);
};

SystemIO.prototype.ld_halfword = function(addr) {
    if (this.read[addr] === undefined)
        throw "Unknown IO read from: " + addr.toString(16);
    else if (typeof(this.read[addr]) == "function")
        return this.read[addr]();
    else
        return this.read[addr];
};

SystemIO.prototype.st_halfword = function(addr, halfword) {
    if (this.write[addr] === undefined)
        throw "Unknown IO write(" + halfword.toString(16) + ") to: " + addr.toString(16);
    return this.write[addr](halfword);
};

SystemIO.prototype.ld_word = function(addr) {
    if (this.read[addr] === undefined)
        throw "Unknown IO read from: " + addr.toString(16);
    else if (typeof(this.read[addr]) == "function")
        return this.read[addr]();
    else
        return this.read[addr];
};

SystemIO.prototype.st_word = function(addr, word) {
    if (this.write[addr] === undefined)
        throw "Unknown IO write(" + word.toString(16) + ") to: " + addr.toString(16);
    return this.write[addr](word);
};

SystemIO.prototype.dump = function() {
    // FIXME
    //display.log("24MHz clock=" + this.sysregs.data["CLOCK_24MHZ"].clock.toString());
    var addr;
    display.log("Read:");
    for (addr in this.read) {
        display.log(toStringHex32(parseInt(addr, 10)) + ": " + this.name[addr]);
    }
    display.log("Write:");
    for (addr in this.write)
        display.log(toStringHex32(parseInt(addr, 10)) + ": " + this.name[addr]);
};

/*
 * UART
 */
function UART(id, baseaddr, irq, gic) {
    this.baseaddr = baseaddr;
    this.irq = irq;
    this.gic = gic;

    this.id = id;
    this.name = "UART" + id;
    this.write_to_terminal = null;

    this.DR    = this.baseaddr + 0x00;
    this.FR    = this.baseaddr + 0x18;
    this.IBRD  = this.baseaddr + 0x24;
    this.FBRD  = this.baseaddr + 0x28;
    this.LCR_H = this.baseaddr + 0x2c;
    this.CR    = this.baseaddr + 0x30;
    this.IFLS  = this.baseaddr + 0x34;
    this.IMSC  = this.baseaddr + 0x38;
    this.MIS   = this.baseaddr + 0x40;
    this.ICR   = this.baseaddr + 0x44;

    this.read[this.baseaddr + 0xfe0] = 0x11;
    this.read[this.baseaddr + 0xfe4] = 0x10;
    this.read[this.baseaddr + 0xfe8] = 0x34; // r1p5
    this.read[this.baseaddr + 0xfec] = 0x00;
    this.read[this.baseaddr + 0xff0] = 0x0d;
    this.read[this.baseaddr + 0xff4] = 0xf0;
    this.read[this.baseaddr + 0xff8] = 0x05;
    this.read[this.baseaddr + 0xffc] = 0xb1;

    // To CPU
    this.rx_fifo = new Array();
    // From CPU
    this.tx_fifo = new Array();

    this.enabled = false;
    this.fifo_length = 16;
    this.rx_fifo_level = this.fifo_length / 8;
    this.tx_fifo_level = this.fifo_length / 8;
    this.tx_int_enabled = false;
    this.rx_int_enabled = false;
    this.tx_enabled = false;
    this.rx_enabled = false;
    this.fifo_enabled = false;

    var that = this;

    this.register_writable("DR", 0, function() {
        //logger.log(that.name + ": read DR");
        if (that.rx_fifo.length > 0)
            return that.rx_fifo.shift();
        else
            return 0;
    }, function(onebyte) {
        if (!(onebyte >=0 && onebyte <= 127))
            throw "Invalid char: " + onebyte;
        if (onebyte >=0 && onebyte < 32 && onebyte != 8 && onebyte != 10 && onebyte != 13)
            display.log("Warning: not char: " + onebyte);
        var str = String.fromCharCode(onebyte);
        //display.log(str);
        that.output_char(str);
    });

    this.register_readonly("FR", 0, function() {
        var ret = 0;
        if (that.tx_fifo.length === 0)
            ret += (1 << 7);
        if (that.rx_fifo.length >= that.fifo_length)
            ret += (1 << 6);
        if (that.rx_fifo.length === 0)
            ret += (1 << 4);
        //logger.log("UART: read FR: " + ret.toString(16));
        return ret;
    });

    this.register_writable("CR", 0x300, function() {
        //logger.log(that.name + ": read CR");
        return that.data["CR"];
    }, function(halfword) {
        //logger.log(that.name + ": write CR: " + halfword.toString(16));
        var old = (that.data["CR"] & 1) ? true : false;
        that.enabled = (halfword & 1) ? true : false;
        that.data["CR"] = halfword;
        if (!old && that.enabled) {
            //logger.log(that.name + ": enabled");
            that.enable();
        }
        //display.log("RX" + bitops.get_bit(halfword, 9));
        //display.log("TX" + bitops.get_bit(halfword, 8));
        if (halfword & 0x200)
            that.rx_enabled = true;
        else
            that.rx_enabled = false;
        if (halfword & 0x100)
            that.tx_enabled = true;
        else
            that.tx_enabled = false;
    });

    this.register_writable("IBRD", 0);  // TODO
    this.register_writable("FBRD", 0);  // TODO

    this.register_writable("LCR_H", 0, null, function(onebyte) {
        //logger.log(that.name + ": write LCR_H: " + onebyte.toString(16));
        that.update_fifo_onoff(onebyte);
        that.data["LCR_H"] = onebyte;
    });

    this.register_writable("IFLS", 0, null, function(halfword) {
        //logger.log(that.name + ": write IFLS: " + halfword.toString(16));
        that.update_fifo_level(halfword);
        that.data["IFLS"] = halfword;
    });

    this.register_writable("IMSC", 0, null, function(halfword) {
        //logger.log(that.name + ": write IMSC: " + halfword.toString(16));
        that.tx_int_enabled = (halfword & 0x20) ? true : false;
        that.rx_int_enabled = (halfword & 0x10) ? true : false;
        if (that.tx_int_enabled && that.tx_fifo.length === 0)
            that.gic.send_interrupt(that.irq);
        that.data["IMSC"] = halfword;
    });

    this.register_readonly("MIS", 0, function() {
        var ret = 0;
        if (!that.tx_fifo.length)
            ret += (1 << 5);
        if (that.rx_fifo.length)
            ret += (1 << 4);
        //logger.log(that.name + ": read MIS: " + ret);
        return ret;
    });

    this.register_writeonly("ICR", function(halfword) {
        //logger.log(that.name + ": write ICR: " + halfword.toString(16));
        that.data["ICR"] = halfword;
    });
}

UART.prototype = new Device();

UART.prototype.enable = function() {
    if (this.write_to_terminal) {
        while (this.tx_fifo.length > 0)
            this.write_to_terminal(this.tx_fifo.shift());
    }
    // TODO
};

UART.prototype.output_char = function(str) {
    this.tx_fifo.push(str);
    //if (!this.enabled)
    //    return;
    if (this.write_to_terminal) {
        while (this.tx_fifo.length > 0)
            this.write_to_terminal(this.tx_fifo.shift());
    }
    //if (this.tx_int_enabled)
    //    if (!this.fifo_enabled || this.tx_fifo.length > this.tx_fifo_level)
};

UART.prototype.input_char = function(str) {
    this.rx_fifo.push(str);
    //if (!this.enabled)
    //    return;
    if (this.rx_int_enabled) {
        if (!this.fifo_enabled || this.rx_fifo.length > this.rx_fifo_level) {
            this.gic.send_interrupt(this.irq);
        } else {
            var that = this;
            setTimeout(function () {
                    if (that.rx_fifo.length > 0)
                        that.gic.send_interrupt(that.irq);
                }, 10);
        }
    }
};

UART.prototype.update_fifo_onoff = function(halfword) {
    this.fifo_enabled = (bitops.get_bit(halfword, 4) ? true : false);
};

UART.prototype.update_fifo_level = function(halfword) {
    switch (bitops.get_bits(halfword, 5, 3)) {
        case 0:
            this.rx_fifo_level = this.fifo_length / 8;
            break;
        case 1:
            this.rx_fifo_level = this.fifo_length / 4;
            break;
        case 2:
            this.rx_fifo_level = this.fifo_length / 2;
            break;
        case 3:
            this.rx_fifo_level = this.fifo_length * 3 / 4;
            break;
        case 4:
            this.rx_fifo_level = this.fifo_length * 7 / 8;
            break;
        default:
            throw "UART: unknown RX FIFO level: " + halfword;
            break;
    }
    switch (bitops.get_bits(halfword, 2, 0)) {
        case 0:
            this.tx_fifo_level = this.fifo_length / 8;
            break;
        case 1:
            this.tx_fifo_level = this.fifo_length / 4;
            break;
        case 2:
            this.tx_fifo_level = this.fifo_length / 2;
            break;
        case 3:
            this.tx_fifo_level = this.fifo_length * 3 / 4;
            break;
        case 4:
            this.tx_fifo_level = this.fifo_length * 7 / 8;
            break;
        default:
            throw "UART: unknown TX FIFO level: " + halfword;
            break;
    }
};

UART.prototype.save = function() {
    return Device.prototype.save.call(this);
    // FIXME
    //params.tx_fifo = this.tx_fifo;
    //params.rx_fifo = this.rx_fifo;
};

UART.prototype.restore = function(params) {
    Device.prototype.restore.call(this, params);
    this.update_fifo_onoff(this.data["LCR_H"]);
    this.enabled = (bitops.get_bit(this.data["CR"], 0) ? true : false);
    this.update_fifo_level(this.data["IFLS"]);
    this.tx_int_enabled = (bitops.get_bit(this.data["IMSC"], 5) ? true : false);
    this.rx_int_enabled = (bitops.get_bit(this.data["IMSC"], 4) ? true : false);
};

UART.prototype.dump = function() {
    display.log("Enabled=" + (this.enabled ? "yes" : "no"));
    display.log("FIFO=" + (this.fifo_enabled ? "enabled" : "disabled") + ", RX INT=" + (this.rx_int_enabled ? "enabled" : "disabled") + ", TX INT=" + (this.tx_int_enabled ? "enabled" : "disabled"));
    display.log("FIFO length=" + this.fifo_length);
    display.log("RX FIFO: " + this.rx_fifo.length);
    display.log("TX FIFO: " + this.tx_fifo.length);
    display.log("RX FIFO level=" + this.rx_fifo_level);
    display.log("TX FIFO level=" + this.tx_fifo_level);
};

/*
 * Physical Memory
 */
function Memory(size) {
    this.size = size;

    this.mem = null;
    this.mem_byte = null;
    this.mem_halfword = null;
    this.mem_word = null;
}

Memory.prototype.init = function(buffer) {
    if (buffer)
        this.mem = buffer;
    else
        this.mem = new ArrayBuffer(this.size);
    this.mem_byte = new Uint8Array(this.mem, 0, this.size);
    this.mem_halfword = new Uint16Array(this.mem, 0, this.size / 2);
    this.mem_word = new Uint32Array(this.mem, 0, this.size / 4);
};

/*
 * Memory Controller
 * Physical Memory Operations
 * I/O Operations
 */
function MemoryController(options, memory, io) {
    this.options = options;
    this.memory = memory;
    this.io = io;

    this.enable_unhandled_io_access_check = false;  // set true for debugging
}

MemoryController.prototype.ld_byte = function(addr) {
    if (this.io.read[addr] !== undefined)
        return this.io.ld_byte(addr);

    if (this.enable_unhandled_io_access_check)
        assert(addr < this.memory.size, "ld_byte: addr < this.memory.size: " + toStringHex32(addr));

    return this.memory.mem_byte[addr];
};

MemoryController.prototype.ld_byte_fast = function(addr) {
    return this.memory.mem_byte[addr];
};

MemoryController.prototype.st_byte = function(addr, onebyte) {
    //assert(onebyte >= 0, "onebyte >= 0");
    if (this.io.write[addr] !== undefined) {
        this.io.st_byte(addr, onebyte);
        return;
    }

    if (this.enable_unhandled_io_access_check)
        assert(addr < this.memory.size, "st_byte: addr < this.memory.size: " + toStringHex32(addr));

    this.memory.mem_byte[addr] = onebyte;
};

MemoryController.prototype.st_byte_fast = function(addr, onebyte) {
    this.memory.mem_byte[addr] = onebyte;
};

MemoryController.prototype.ld_halfword = function(addr) {
    if (this.io.read[addr] !== undefined)
        return this.io.ld_halfword(addr);

    if (this.enable_unhandled_io_access_check)
        assert(addr < this.memory.size, "ld_halfword: addr < this.memory.size: " + toStringHex32(addr));

    if (addr & 1)
        throw "ld_halfword: alignment error!";
    return this.memory.mem_halfword[addr >> 1];
};

MemoryController.prototype.ld_halfword_fast = function(addr) {
    return this.memory.mem_halfword[addr >> 1];
};

MemoryController.prototype.st_halfword = function(addr, halfword) {
    //assert(halfword >= 0, "halfword >= 0");
    if (this.io.write[addr] !== undefined) {
        this.io.st_halfword(addr, halfword);
        return;
    }

    if (this.enable_unhandled_io_access_check)
        assert(addr < this.memory.size, "st_halfword: addr < this.memory.size" + toStringHex32(addr));

    if (addr & 1)
        throw "st_halfword: alignment error!";
    this.memory.mem_halfword[addr >> 1] = halfword;
};

MemoryController.prototype.st_halfword_fast = function(addr, halfword) {
    this.memory.mem_halfword[addr >> 1] = halfword;
};

MemoryController.prototype.ld_word = function(addr) {
    if (this.io.read[addr] !== undefined)
        return this.io.ld_word(addr);

    if (this.enable_unhandled_io_access_check)
        assert(addr < this.memory.size, "ld_word: addr < this.memory.size: " + toStringHex32(addr));

    if (addr & 3)
        throw "Unaligned ld_word: " + toStringHex32(addr);
    return this.memory.mem_word[addr >>> 2];
};

MemoryController.prototype.ld_word_fast = function(addr) {
    return this.memory.mem_word[addr >>> 2];
};

MemoryController.prototype.st_word = function(addr, word) {
    //assert(word >= 0, "word >= 0");
    if (this.io.write[addr] !== undefined) {
        this.io.st_word(addr, word);
        return;
    }

    if (this.enable_unhandled_io_access_check)
        assert(addr < this.memory.size, "st_word: addr < this.memory.size: " + toStringHex32(addr));

    this.memory.mem_word[addr >>> 2] = word;
};

MemoryController.prototype.st_word_fast = function(addr, word) {
    this.memory.mem_word[addr >>> 2] = word;
};

MemoryController.prototype.st_word_unaligned = function(addr, word) {
    //assert(word >= 0, "word >= 0");
    if (this.io.write[addr] !== undefined) {
        this.io.st_word(addr, word);
        return;
    }

    if (this.enable_unhandled_io_access_check)
        assert(addr < this.memory.size, "st_word: addr < this.memory.size: " + toStringHex32(addr));

    var align = addr & 3;
    if (align === 0) {
        this.memory.mem_word[addr >>> 2] = word;
    } else if (align == 2) {
        this.st_halfword(addr, word & 0xffff);
        this.st_halfword(addr+2, word >>> 16);
    } else {
        this.st_byte(addr, word & 0xff);
        this.st_byte(addr+1, (word >>> 8) & 0xff);
        this.st_byte(addr+2, (word >>> 16) & 0xff);
        this.st_byte(addr+3, word >>> 24);
    }
};

function System(configs, options) {
    this.configs = configs;
    this.options = options;

    this.is_booted = false;
    this.is_running = false;
    this.tick = 0;
    this.n_instructions = 0;
    this.n_interrupts = 0;
    this.stop_after = 0;
    this.function_stack = new Array();
    this.state_changed_cb = null;
    this.inst_counter = new Array(); 

    // Inherited object has to set own values
    this.irq_base = 0;
    this.taglist_start_addr = 0x0;
    this.io = null;
    this.sysregs = null;
    this.memory = null;
    this.memctlr = null;
    this.cpu = null;
    this.gic = null;
    this.uart0 = null;

    this.N_CONTIGUOUS_EXECUTION = 100000;
    // Chrome supports setTimeout with 1ms
    this.PAUSE_PERIOD = 1;  // in ms
    this.HALT_PERIOD = 10;  // in ms

    this.init_time_model();
}

/*
 * Emulator time model (B05).
 *
 * There is exactly one guest-visible time source: now_ns(). Devices (the
 * SP804 dual timer) derive their counters and interrupt deadlines from it;
 * nothing else may read the host clock on a guest-visible path.
 *
 *   realtime (default)  monotonic host clock. Guest time tracks wall time.
 *   deterministic       HEADLESS_DETERMINISTIC_TIME=1 in Node. Time is
 *                       n_instructions * NS_PER_INSTRUCTION plus any explicit
 *                       idle fast-forward offset. No host clock reads, so two
 *                       runs with the same instruction stream observe the same
 *                       timer/uptime values.
 *
 * NS_PER_INSTRUCTION is deliberately ~1 us: the SP804 runs at 1 MHz, so one
 * emulated instruction advances the counter by one tick. That keeps the
 * clocksource smooth in deterministic mode (no 10 ms quantization).
 */
System.prototype.init_time_model = function() {
    this.deterministic_time = !!(typeof process !== 'undefined' && process &&
        process.env && process.env.HEADLESS_DETERMINISTIC_TIME === '1');
    this.pc_trace = null;
    if (typeof process !== 'undefined' && process.env &&
        process.env.HEADLESS_PC_TRACE) {
        var p = process.env.HEADLESS_PC_TRACE.split(':');
        this.pc_trace = [parseInt(p[0], 16), parseInt(p[1], 16)];
    }
    this.NS_PER_INSTRUCTION = 1000;
    this.time_ns_offset = 0;
    this.timers = [];

    // Cache the host epoch so now_ns() stays monotonic and cheap.
    this._host_time_base_ns = null;
    if (!this.deterministic_time) {
        if (typeof process !== 'undefined' && process &&
            process.hrtime && process.hrtime.bigint) {
            this._host_clock = 'hrtime';
            this._host_time_base_ns = process.hrtime.bigint();
        } else if (typeof performance !== 'undefined' && performance &&
                   performance.now) {
            this._host_clock = 'performance';
            this._host_time_base_ns = performance.now() * 1e6;
        } else {
            this._host_clock = 'date';
            this._host_time_base_ns = Date.now() * 1e6;
        }
    }
};

System.prototype.now_ns = function() {
    if (this.deterministic_time) {
        var virtual_ns = this.n_instructions * this.NS_PER_INSTRUCTION +
            this.time_ns_offset;
        // Negative-control switch: a real host-clock term on a guest-visible
        // path.  Must stay off for normal runs.
        if (HEADLESS_INJECT_TIME_LEAK) {
            if (typeof process !== 'undefined' && process &&
                process.hrtime && process.hrtime.bigint)
                virtual_ns += Number(process.hrtime.bigint() % 1000000000n);
            else if (typeof performance !== 'undefined' && performance &&
                     performance.now)
                virtual_ns += (performance.now() * 1e6) % 1000000000;
            else
                virtual_ns += (Date.now() * 1000) % 1000000000;
        }
        return virtual_ns;
    }
    if (this._host_clock === 'hrtime')
        return Number(process.hrtime.bigint() - this._host_time_base_ns);
    if (this._host_clock === 'performance')
        return performance.now() * 1e6 - this._host_time_base_ns;
    return Date.now() * 1e6 - this._host_time_base_ns;
};

/*
 * Deterministic mode: deliver due timer interrupts at the current instruction
 * boundary. Called from the top of System.loop before the GIC check so a
 * deadline that just passed is serviced in the same iteration.
 */
System.prototype.timer_poll = function() {
    if (!this.timers || this.timers.length === 0)
        return;
    var now = this.now_ns();
    for (var i = 0; i < this.timers.length; i++) {
        var t = this.timers[i];
        if (t && t.poll)
            t.poll(now);
    }
};

System.prototype.next_timer_deadline_ns = function() {
    var next = Infinity;
    if (this.timers) {
        for (var i = 0; i < this.timers.length; i++) {
            var t = this.timers[i];
            if (t && t.next_deadline_ns) {
                var d = t.next_deadline_ns();
                if (d < next)
                    next = d;
            }
        }
    }
    return next;
};

/*
 * WFI/idle in deterministic mode: advance virtual time to the next timer
 * deadline instead of spinning. Bounded to MAX_IDLE_JUMP_NS so we never skip
 * far past host-side events (UART input, stop counters).
 */
System.prototype.MAX_IDLE_JUMP_NS = 1000000000;  // 1 virtual second
System.prototype.fast_forward_idle = function() {
    var now = this.now_ns();
    var next = this.next_timer_deadline_ns();
    if (!isFinite(next) || next <= now)
        return false;
    var target = next;
    var cap = now + this.MAX_IDLE_JUMP_NS;
    if (target > cap)
        target = cap;
    this.time_ns_offset += target - now;
    return true;
};

System.prototype.load_binary = function(url, phyaddr, cb) {
    var that = this;
    $.get(url, null, function(data, textStatus, XMLHttpRequest) {
            var length = data.length;
            for (var i = 0; i < length; i++) {
                that.memctlr.st_byte(phyaddr + i, data.charCodeAt(i));
            }
            if (cb)
                cb(that);
        }, "binary");
};

System.prototype.run = function(system) {
    if (this.options.enable_logger) {
        system.cpu.log_regs(null);
        system.cpu.print_pc(system.cpu.regs[15], null);
    }
    setTimeout(system.loop.bind(system), system.PAUSE_PERIOD);
};

System.prototype.update_current_function_display = function() {
    var cpu = this.cpu;
    if (this.cpu.cpsr.m != 0x13)
        return;
    if (Symbols[cpu.branch_to]) {
        if (this.options.update_current_function)
            $('#function').val(Symbols[cpu.branch_to]);
        this.function_stack.push([cpu.branch_to, cpu.regs[15]]);
    } else if (this.function_stack.length) {
        var called_addr = this.function_stack[this.function_stack.length-1][1];
        if (cpu.branch_to == (called_addr + 4)) {
            this.function_stack.pop();
            if (this.options.update_current_function) {
                if (this.function_stack.length)
                    $('#function').val(Symbols[this.function_stack[this.function_stack.length-1][0]]);
                else
                    $('#function').val('');
            }
        }
    }
};

System.prototype.count_inst = function(inst_name) {
    if (!this.inst_counter[inst_name])
        this.inst_counter[inst_name] = 0;
    this.inst_counter[inst_name] += 1;
};

System.prototype.loop = function() {
    var cpu = this.cpu;
    var options = this.options;
    var gic = this.gic;
    var timeout = this.PAUSE_PERIOD;
    try {
        if (!this.is_running)
            return;
        var timeslice = this.N_CONTIGUOUS_EXECUTION;
        var remained = timeslice;
        if (options.enable_stopper && this.stop_after)
            remained = this.stop_after;
        var n_executed = 0;

        var suppress_interrupts = options.suppress_interrupts;
        var stop_address = options.enable_stopper ? options.stop_address : null;
        var stop_instruction = options.enable_stopper ? options.stop_instruction : null;
        var enable_logger = options.enable_logger;
        var update_current_function = options.update_current_function;
        var enable_branch_tracer = options.enable_branch_tracer;
        var stop_at_every_branch = options.enable_stopper && options.stop_at_every_branch;
        var stop_at_every_funccall = options.enable_stopper && options.stop_at_every_funccall;
        var stop_counter = options.enable_stopper ? options.stop_counter : null;
        var stop_after = options.enable_stopper && this.stop_after;
        var enable_instruction_counting = options.enable_instruction_counting;

        do {
            // Deterministic time: deliver due timer interrupts at this
            // instruction boundary, then let the GIC check below service it.
            if (this.deterministic_time && this.timers.length)
                this.timer_poll();

            if (!suppress_interrupts &&
                !cpu.cpsr.i && gic.is_pending()) {
                var irq = gic.pick_interrupt();
                if (irq != null) {
                    this.n_interrupts += 1;
                    cpu.is_halted = false;
                    cpu.interrupt(irq);
                } else {
                    throw "irq == null";
                }
            }
            // See WFI instruction
            if (cpu.is_halted) {
                // Deterministic mode: jump virtual time to the next timer
                // deadline instead of polling on the host clock.
                if (this.deterministic_time && this.fast_forward_idle())
                    continue;
                timeout = this.HALT_PERIOD;
                break;
            }

            var will_stop = false;
            cpu.branch_to = null;
            var pc = cpu.regs[15];
            //assert(pc >= 0 && pc < 0x100000000, pc);
            if (pc == stop_address)
                throw "STOP";

            /*
             * Fetch an instruction
             */
            var inst = null;
            try {
                inst = cpu.fetch_instruction(pc);
            } catch (e) {
                if (e.toString() == "PF") {
                    cpu.prefetch_abort();
                    continue;
                } else {
                    throw e;
                }
            }
            if (cpu.debug_cpu)
                cpu.trace_push(pc, inst);
            if (this.pc_trace && pc >= this.pc_trace[0] && pc <= this.pc_trace[1]) {
                var prs = [];
                for (var pri = 0; pri < 16; pri++)
                    prs.push((cpu.regs[pri] >>> 0).toString(16));
                process.stderr.write("[pct] " + pc.toString(16) + " " +
                    inst.toString(16) + " " + prs.join(" ") +
                    " c=" + cpu.cpsr.c + "\n");
            }
            //assert(inst != undefined, "inst != undefined");

            if (inst == stop_instruction)
                throw "STOP";

            var oldregs;
            if (enable_logger) {
                oldregs = new Array();
                cpu.store_regs(oldregs);
            }
            if (cpu.is_valid(inst)) { // NOP or NULL?
                /*
                 * Decode an instruction
                 */
                var inst_name = null;
                try {
                    inst_name = cpu.decode(inst, pc);
                } catch (e) {
                    if (e.toString() == "UND") {
                        cpu.undefined_instruction();
                        continue;
                    } else {
                        throw e;
                    }
                }

                if (enable_instruction_counting)
                    this.count_inst(inst_name);

                /*
                 * Execute an instruction
                 */
                if (cpu.cond(inst)) {
                    try {
                        cpu.exec(inst_name, inst, pc);
                    } catch (e) {
                        if (e.toString() == "UND") {
                            cpu.undefined_instruction();
                            continue;
                        } else if (e.toString() == "PF") {
                            cpu.data_abort();
                            continue;
                        } else if (e.toString() == "SUPERVISOR") {
                            cpu.supervisor();
                            continue;
                        } else {
                            throw e;
                        }
                    }
                }
            }

            if (cpu.branch_to) {
                //assert(cpu.branch_to <= 0xffffffff && cpu.branch_to > 0, cpu.branch_to);
                // FIXME: the stack of functions is not correct when interrupts happen
                if (update_current_function)
                    this.update_current_function_display();
                if (enable_branch_tracer)
                    btracer.log(cpu.branch_to, cpu.regs[15], this.function_stack.length);

                cpu.regs[15] = cpu.branch_to;
                cpu.print_pc(cpu.regs[15], pc);
                if (stop_at_every_branch)
                    will_stop = true;
                if (stop_at_every_funccall) {
                    if (Symbols[cpu.branch_to])
                        will_stop = true;
                }
            } else {
                cpu.regs[15] = pc + 4;
            }
            if (enable_logger)
                cpu.log_regs(oldregs);

            this.n_instructions += 1;

            if (this.n_instructions == stop_counter)
                will_stop = true;
            if (stop_after && --remained <= 0)
                will_stop = true;

            n_executed += 1;
            if (will_stop)
                throw "STOP";
        } while (--timeslice > 0);

        this.tick += n_executed;
        setTimeout(this.loop.bind(this), timeout);
    } catch (e) {
        this.tick += n_executed;
        if (e.toString() == "STOP") {
            this.stop_after = 0;
            var msg = "stopped at PC=" + cpu.regs[15].toString(16);
            if (Symbols[cpu.regs[15]])
                msg += " " + Symbols[cpu.regs[15]];
            display.log(msg);
        } else {
            display.log("Catch an exception(" + toStringHex32(cpu.regs[15]) + "): " + e);
            if (e.stack)
                display.log(e.stack);
        }
        this.is_running = false;
        this.state_changed();
    }
};

System.prototype.setup_tagged_list = function(params) {
    var start_addr = this.taglist_start_addr;
    var off = 0;
    // ATAG header = size(u32) + type(u32)
    // ATAG_CORE header
    this.memctlr.st_word_unaligned(start_addr + off, 2); // no data
    off += 4;
    this.memctlr.st_word_unaligned(start_addr + off, 0x54410001);
    off += 4;
    // ATAG_MEM header
    this.memctlr.st_word_unaligned(start_addr + off, 4);
    off += 4;
    this.memctlr.st_word_unaligned(start_addr + off, 0x54410002);
    off += 4;
    // ATAG_MEM
    this.memctlr.st_word_unaligned(start_addr + off, this.memory.size); // size
    off += 4;
    this.memctlr.st_word_unaligned(start_addr + off, 0); // start address
    off += 4;
    // ATAG_RAMDISK header
    this.memctlr.st_word_unaligned(start_addr + off, 5);
    off += 4;
    this.memctlr.st_word_unaligned(start_addr + off, 0x54410004);
    off += 4;
    // ATAG_RAMDISK
    this.memctlr.st_word_unaligned(start_addr + off, 0); // load
    off += 4;
    this.memctlr.st_word_unaligned(start_addr + off, params.initrd_decomp_size/1024); // decompressed size in _kilo_ bytes
    off += 4;
    this.memctlr.st_word_unaligned(start_addr + off, 0); // unused
    off += 4;
    // ATAG_INITRD2 header
    this.memctlr.st_word_unaligned(start_addr + off, 4);
    off += 4;
    this.memctlr.st_word_unaligned(start_addr + off, 0x54420005);
    off += 4;
    // ATAG_INITRD2
    this.memctlr.st_word_unaligned(start_addr + off, 0x00800000); // start address
    off += 4;
    this.memctlr.st_word_unaligned(start_addr + off, params.initrd_size); // size in bytes
    off += 4;
    // ATAG_CMDLINE header
    var size = params.cmdline.length;
    // FIXME
    this.memctlr.st_word_unaligned(start_addr + off, 2 + Math.ceil((size + 3)/4) + 1);
    off += 4;
    this.memctlr.st_word_unaligned(start_addr + off, 0x54410009);
    off += 4;
    // ATAG_CMDLINE
    for (var i in params.cmdline) {
        this.memctlr.st_byte(start_addr + off, params.cmdline.charCodeAt(i));
        off += 1;
    }
    // ATAG_NONE header
    this.memctlr.st_word_unaligned(start_addr + off, 0); // not 2
    off += 4;
    this.memctlr.st_word_unaligned(start_addr + off, 0x00000000);
    off += 4;
};

System.prototype.boot = function(params) {
    this.memory.init();
    this.setup_tagged_list(params);

    // Write platform specific procedure here

    this.is_booted = true;
    this.is_running = true;
    this.state_changed();
    display.log("booting up");
};

System.prototype.stop = function() {
    this.is_running = false;
    this.state_changed();
    display.log("stopped");
};

System.prototype.restart = function() {
    display.log("restarting");
    this.is_running = true;
    this.state_changed();
    this.run(this);
};

System.prototype.save_memory = function() {
    display.log("saving whole memory to a file");
    // Have to pass ArrayBufferView, not ArrayBuffer (deprecated)
    this.fs.fileWrite("mem.dat", this.memory.mem_byte, {text: false});
};

System.prototype.restore_memory = function(handler) {
    var that = this;
    var _handler = function(data) {
        that.memory = new Memory(data.byteLength);
        that.memory.init(data);
        that.memctlr.memory = that.memory;
        display.log("memory restored");
        handler();
    };
    display.log("restoring memory from a file");
    this.fs.fileRead("mem.dat", {text: false}, _handler);
};

System.prototype.save = function() {
    return;
};

System.prototype.restore = function() {
    return;
};

System.prototype.dump = function() {
    return;
};

System.prototype.dump_stack = function() {
    display.wipe();
    this.cpu.dump_stack();
};

System.prototype.dump_page_tables = function() {
    display.wipe();
    this.cpu.mmu.show_current_tables();
};

System.prototype.dump_phymem = function(addr) {
    display.wipe();
    this.cpu.mmu.dump_phymem(addr);
};

System.prototype.dump_virmem = function(addr) {
    display.wipe();
    this.cpu.mmu.dump_virmem(addr);
};

System.prototype.dump_io = function() {
    display.wipe();
    this.io.dump();
};

System.prototype.test_terminal = function() {
    for (var i=0; i < 128; i++) {
        var str = String.fromCharCode(i);
        display.log(str);
        this.uart0.write_to_terminal(str);
    }
};

System.prototype.state_changed = function() {
    if (this.state_changed_cb)
        this.state_changed_cb(this);
};

System.prototype.set_state_changed_cb = function(cb) {
    this.state_changed_cb = cb;
};

/*
 * Versatile Express Core Tile Cortex A9x4
 */
function VersatileExpress(configs, options) {
    this.configs = configs;
    this.options = options;

    this.init_time_model();

    this.irq_base = 32;
    this.taglist_start_addr = 0x100;

    this.io = new SystemIO(options);
    this.sysregs = new SystemRegisters(0x10000000, options);
    this.sysregs.system = this;
    this.io.register_io("sysregs", this.sysregs);
    this.memory = new Memory(this.configs.memory_size);
    this.memctlr = new MemoryController(options, this.memory, this.io);
    this.cpu = new ARMv7_CPU(options, this.memctlr);
    this.gic = new GenericInterruptController(0x1e000000);
    this.io.register_io("GIC", this.gic);
    this.uart0 = new UART(0, 0x10009000, this.irq_base + 5, this.gic);
    this.io.register_io("UART0", this.uart0);
    this.timer0 = new DualTimer(0x10011000, this.irq_base + 2, this.gic);
    this.timer0.system = this;
    this.timers = [this.timer0];
    this.io.register_io("DualTimer#0", this.timer0);
    this.sysctrl = new SystemController(0x10001000);
    this.io.register_io("SystemController", this.sysctrl);

    // Dummy for Virtio 9P. It will be override if HTML5 FileSystem is available.
    this.virtio_mmio = new UnimplementedDevice(0x10015000);
    this.io.register_io("VirtioMMIO (disabled)", this.virtio_mmio);

    this.fs = new HTML5FileSystem('/emulator', 50 * 1024 * 1024);
}

VersatileExpress.prototype = new System();

VersatileExpress.prototype.enable_virtio_9p = function() {
    this.virtio_mmio = new VirtioMMIO(0x10015000, this.irq_base + 15, this.gic);
    this.virtio_mmio.register_tagname("armjs");
    this.io.register_io("VirtioMMIO", this.virtio_mmio);
    this.virtio_vring = new VirtioVring(this.memctlr, this.virtio_mmio);
    this.virtio_9p = new Virtio9P(this.memctlr, this.virtio_vring);
};

VersatileExpress.prototype.boot = function(params) {
    this.memory.init();

    //this.setup_tagged_list(params);
    /*
     * from http://lxr.linux.no/linux/Documentation/arm/Booting
     * CPU register settings
     * r0 = 0,
     * r1 = machine type number discovered in (3) above.
     * r2 = physical address of tagged list in system RAM, or
     * physical address of device tree block (dtb) in system RAM
     */
    /*
    this.cpu.regs[0] = 0;
    this.cpu.regs[1] = 2272; // vexpress in arch/arm/tools/mach-types
    this.cpu.regs[2] = this.taglist_start_addr; // Typical place
    this.cpu.regs[13] = 0x00100000; // SP
    this.cpu.regs[15] = 0x00100000; // PC
    this.cpu.cpsr.m = 0x13; // 10011 Supervisor mode
    this.cpu.log_cpsr();
    this.load_binary(params.initrd_url, 0x00800000);
    this.load_binary(params.zImage_url, 0x00100000, this.run);
    */
    /*
     * from linux/arch/arm/kernel/head.S
     *
     * This is normally called from the decompressor code.  The requirements
     * are: MMU = off, D-cache = off, I-cache = dont care, r0 = 0,
     * r1 = machine nr, r2 = atags or dtb pointer.
     */
    this.cpu.regs[0] = 0;
    this.cpu.regs[1] = 2272; // vexpress in arch/arm/tools/mach-types
    this.cpu.regs[2] = this.taglist_start_addr; // Typical place
    this.cpu.regs[15] = 0x00008000; // PC
    this.cpu.cpsr.m = 0x13; // 10011 Supervisor mode
    this.cpu.log_cpsr();
    this.load_binary(params.initrd_url, 0x00800000);
    this.load_binary(params.dtb_url, this.taglist_start_addr);
    this.load_binary(params.Image_url, 0x00008000, this.run);

    this.is_booted = true;
    this.is_running = true;
    this.state_changed();
    display.log("booting up");
};

VersatileExpress.prototype.save = function() {
    var params = Object();
    // Marshal
    params.cpu = this.cpu.save();
    params.cp15 = this.cpu.coprocs[15].save();
    params.mmu = this.cpu.mmu.save();
    params.tick = this.tick;
    params.n_instructions = this.n_instructions;
    params.gic = this.gic.save();
    params.timer0 = this.timer0.save();
    params.timer1 = this.timer1.save();
    params.uart0 = this.uart0.save();
    params.sysctrl = this.sysctrl.save();
    params.virtio_mmio = this.virtio_mmio.save();

    var params_str = JSON.stringify(params);
    this.fs.fileWrite("system.json", params_str, {text: true});
    this.save_memory();
};

VersatileExpress.prototype.restore = function() {
    var that = this;
    var handler = function(data) {
        var params = JSON.parse(data);
        // Unmarshal
        that.cpu.restore(params.cpu);
        var cp15 = that.cpu.coprocs[15];
        cp15.restore(params.cp15);
        that.cpu.mmu.restore(params.mmu);
        that.tick = params.tick;
        that.n_instructions = params.n_instructions;
        that.gic.restore(params.gic);
        that.timer0.restore(params.timer0);
        that.timer1.restore(params.timer1);
        that.uart0.restore(params.uart0);
        that.sysctrl.restore(params.sysctrl);
        that.virtio_mmio.restore(params.virtio_mmio);

        that.restore_memory(function() {
            display.log("system restored");
            that.is_booted = true;
            that.is_running = false;
            that.state_changed();
        });
    };
    this.fs.fileRead("system.json", {text: true}, handler);
};

VersatileExpress.prototype.dump = function() {
    display.wipe();
    display.log("CPU:");
    this.cpu.dump();
    display.log("\nMMU:");
    this.cpu.mmu.dump();
    display.log("\nCP15:");
    this.cpu.coprocs[15].dump();
    display.log("\nGIC:");
    this.gic.dump();
    display.log("\nSysRegs:");
    this.sysregs.dump();
    display.log("\nTimer0:");
    this.timer0.dump();
    display.log("\nUART0:");
    this.uart0.dump();
    display.log("\n");
    display.log("tick=" + this.tick);
    display.log("insts=" + this.n_instructions);
    display.log("interrupts=" + this.n_interrupts);
    display.log("pending interrupts=" + this.gic.pending_interrupts);
};

