/* 02: shifts and rotates, 32-bit and 64-bit, logical and arithmetic.
 * Exercises lsl/lsr/asr with register and immediate counts, orr-based
 * rotates, and libgcc 64-bit shift helpers on the armv5 baseline.
 * Exit code 22. */
#include "payload.h"

static volatile u32 x = 0xdeadbeefu;
static volatile u32 n5 = 5u;
static volatile u32 n27 = 27u;
static volatile s32 sx = -2000000000;
static volatile u64 w = 0x0123456789abcdefull;
static volatile u32 wn = 9u;

int payload_main(void) {
    u32 shl = x << n5;
    u32 shr = x >> n27;
    u32 sar = (u32)(sx >> n5);
    u32 rotl = (x << n5) | (x >> (32u - n5));
    u32 rotr = (x >> n5) | (x << (32u - n5));
    u64 wl = w << wn;
    u64 wlr = w >> wn;
    u64 war = (u64)((s64)w >> wn);
    u32 bswap = ((x & 0x000000ffu) << 24) | ((x & 0x0000ff00u) << 8) |
                ((x & 0x00ff0000u) >> 8) | ((x & 0xff000000u) >> 24);

    p_hex("shl", shl);
    p_hex("shr", shr);
    p_hex("sar", sar);
    p_hex("rotl", rotl);
    p_hex("rotr", rotr);
    p_hex("w_lsl_hi", (u32)(wl >> 32));
    p_hex("w_lsl_lo", (u32)wl);
    p_hex("w_llsr_hi", (u32)(wlr >> 32));
    p_hex("w_llsr_lo", (u32)wlr);
    p_hex("w_asr_hi", (u32)(war >> 32));
    p_hex("w_asr_lo", (u32)war);
    p_hex("bswap", bswap);
    return 22;
}
