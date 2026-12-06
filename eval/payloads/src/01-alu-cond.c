/* 01: integer ALU, signed/unsigned condition codes, conditional selects.
 * Exercises adds/adc, cmp, conditional mov/and/orr, and ternaries that GCC
 * lowers to b<cond>/mov<cond>. Exit code 21. */
#include "payload.h"

static volatile u32 a = 0x80000000u;
static volatile u32 b = 0x00000001u;
static volatile s32 si = -123456;
static volatile s32 sj = 654321;
static volatile s32 sz = 0;

int payload_main(void) {
    u32 flags = 0;
    u32 sum, diff, sub, max, min, absneg, cond;
    u64 wide;

    if (si < sj)  flags |= 1u;   /* signed lt */
    if (si > sj)  flags |= 2u;   /* signed gt */
    if (si == sj) flags |= 4u;   /* eq */
    if (si <= 0)  flags |= 8u;   /* signed le */
    if ((u32)si > (u32)sj) flags |= 16u;  /* unsigned gt (both operands differ) */
    if (a > b)    flags |= 32u;  /* unsigned hi */
    if (sz == 0)  flags |= 64u;
    if ((si ^ sj) < 0) flags |= 128u;  /* mixed sign via N flag */

    sum = a + b;          /* wraps to 0x80000001 */
    diff = b - a;
    sub = a - b;
    max = (si > sj) ? (u32)si : (u32)sj;
    min = (si < sj) ? (u32)si : (u32)sj;
    absneg = (u32)(0u - (u32)si);        /* two's complement negate */
    cond = (si < 0) ? (sj > 0 ? 0xaa00u : 0xbb00u)
                    : (sj > 0 ? 0xcc00u : 0xdd00u);
    wide = (u64)a + (u64)b;              /* adds + adc */

    p_hex("flags", flags);
    p_hex("sum", sum);
    p_hex("diff", diff);
    p_hex("sub", sub);
    p_hex("max", max);
    p_hex("min", min);
    p_hex("absneg", absneg);
    p_hex("cond", cond);
    p_hex("wide_hi", (u32)(wide >> 32));
    p_hex("wide_lo", (u32)wide);
    return 21;
}
