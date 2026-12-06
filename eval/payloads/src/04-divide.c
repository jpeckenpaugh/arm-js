/* 04: division and remainder, 32-bit and 64-bit, signed and unsigned.
 * All divisions are through libgcc (__aeabi_uidiv/__aeabi_idivmod/
 * __aeabi_uldivmod) because the armv5 baseline has no sdiv/udiv.
 * Exit code 24. */
#include "payload.h"

static volatile u32 ua = 1000000007u;
static volatile u32 ub = 12345u;
static volatile s32 sa = -123456789;
static volatile s32 sb = 9876;
static volatile u64 wa = 0xfffffffffffffff0ull;
static volatile u64 wb = 7ull;
static volatile s64 swa = -1000000000000ll;
static volatile s64 swb = 99991ll;

int payload_main(void) {
    u32 q = ua / ub;
    u32 r = ua % ub;
    s32 sq = sa / sb;
    s32 sr = sa % sb;
    u64 wq = wa / wb;
    u64 wr = wa % wb;
    s64 swq = swa / swb;
    s64 swr = swa % swb;
    u32 div3 = ua / 3u;
    u32 mod10 = ua % 10u;

    p_dec("udiv_q", q);
    p_dec("udiv_r", r);
    p_hex("sdiv_q", (u32)sq);
    p_hex("sdiv_r", (u32)sr);
    p_hex("u64_div_hi", (u32)(wq >> 32));
    p_hex("u64_div_lo", (u32)wq);
    p_hex("u64_rem_hi", (u32)(wr >> 32));
    p_hex("u64_rem_lo", (u32)wr);
    p_hex("s64_div_hi", (u32)((u64)swq >> 32));
    p_hex("s64_div_lo", (u32)(u64)swq);
    p_hex("s64_rem_hi", (u32)((u64)swr >> 32));
    p_hex("s64_rem_lo", (u32)(u64)swr);
    p_dec("div3", div3);
    p_dec("mod10", mod10);
    return 24;
}
