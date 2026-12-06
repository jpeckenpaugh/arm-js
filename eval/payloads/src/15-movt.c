/* 15: MOVW/MOVT constant loading.
 *
 * Regression for a long-standing bug: `movt` called
 * bitops.set_bits(reg, 16, 31, imm16) instead of (31, 16), so every MOVT
 * placed the immediate's low bit at bit 31 (e.g. 0x4149 became 0x8000).
 * Compilers that load 32-bit constants with movw/movt (Rust, modern GCC)
 * were therefore corrupt. The exit code (35) and all printed constants are
 * the oracle.
 */
#include "payload.h"

static u32 movw_movt(u32 lo16, u32 hi16) {
    u32 v;
    __asm__ volatile("movw %0, %1\n\tmovt %0, %2"
                     : "=r"(v) : "i"(lo16), "i"(hi16));
    return v;
}

#define MW(lo, hi) movw_movt((lo), (hi))

int payload_main(void) {
    p_hex("a", MW(0x5f1b, 0x4149));
    p_hex("b", MW(0x79b9, 0x9e37));
    p_hex("c", MW(0x476d, 0xbf58));
    p_hex("d", MW(0x0001, 0x0000));
    p_hex("e", MW(0xffff, 0xffff));
    p_hex("f", MW(0x0000, 0x8000));
    p_hex("g", MW(0x8000, 0x0000));
    return 35;
}
