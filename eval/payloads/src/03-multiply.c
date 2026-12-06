/* 03: 32x32 -> 32/64 multiplication: MUL, MLA, UMULL, SMULL.
 * Volatile operands stop constant folding so the instructions are real.
 * Exit code 23. */
#include "payload.h"

static volatile u32 ua = 0xdeadbeefu;
static volatile u32 ub = 0x00010003u;
static volatile s32 sa = -123456789;
static volatile s32 sb = 987654321;
static volatile u32 mla_a = 12345u;
static volatile u32 mla_b = 6789u;
static volatile u32 mla_c = 0x11111111u;

int payload_main(void) {
    u32 mlo = ua * ub;                    /* MUL */
    u64 umul = (u64)ua * (u64)ub;         /* UMULL */
    u64 umul2 = (u64)ua * ub;             /* UMULL, zero-extended */
    s64 smul = (s64)sa * (s64)sb;         /* SMULL (signed high) */
    u32 mla = mla_c + mla_a * mla_b;      /* MLA */
    u32 mls = mla_c - mla_a * mla_b;      /* MLS pattern: rsb/mul */
    u64 cross = (u64)ua * (u64)sa;        /* mixed widths, unsigned 64 */
    u32 lo_or = mlo ^ (u32)umul;

    p_hex("mul_lo", mlo);
    p_hex("umull_hi", (u32)(umul >> 32));
    p_hex("umull_lo", (u32)umul);
    p_hex("umull2_hi", (u32)(umul2 >> 32));
    p_hex("umull2_lo", (u32)umul2);
    p_hex("smull_hi", (u32)((u64)smul >> 32));
    p_hex("smull_lo", (u32)(u64)smul);
    p_hex("mla", mla);
    p_hex("mls", mls);
    p_hex("cross_hi", (u32)(cross >> 32));
    p_hex("cross_lo", (u32)cross);
    p_hex("xor", lo_or);
    return 23;
}
