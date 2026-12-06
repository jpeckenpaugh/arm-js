/* 11: register shift-count boundary semantics (ARM ARM: Rs[7:0]).
 *
 * For a register-specified shift:
 *   LSL/LSR by >= 32  -> 0
 *   ASR by >= 32      -> all sign bits (0xffffffff for negative, 0 otherwise)
 *   shift amount is Rs[7:0] (not Rs[4:0])
 *
 * arm-js currently masks the count to 5 bits, so this payload is a precise
 * differential probe for that decode/execute path. Exit code 31. */
#include "payload.h"

static u32 shl_reg(u32 v, u32 n) {
    u32 r;
    __asm__ volatile("lsl %0, %1, %2" : "=r"(r) : "r"(v), "r"(n));
    return r;
}

static u32 lsr_reg(u32 v, u32 n) {
    u32 r;
    __asm__ volatile("lsr %0, %1, %2" : "=r"(r) : "r"(v), "r"(n));
    return r;
}

static u32 asr_reg(u32 v, u32 n) {
    u32 r;
    __asm__ volatile("asr %0, %1, %2" : "=r"(r) : "r"(v), "r"(n));
    return r;
}

static volatile u32 v = 0x89abcdefu;
static volatile u32 neg = 0x80000001u;
static volatile u32 counts[6] = { 0u, 9u, 31u, 32u, 33u, 233u };

int payload_main(void) {
    u32 i;
    for (i = 0; i < 6u; i++) {
        p_hex("count", counts[i]);
        p_hex("lsl", shl_reg(v, counts[i]));
        p_hex("lsr", lsr_reg(v, counts[i]));
        p_hex("asr_neg", asr_reg(neg, counts[i]));
        p_hex("asr_pos", asr_reg(0x40000000u, counts[i]));
    }
    return 31;
}
