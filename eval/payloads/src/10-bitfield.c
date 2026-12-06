/* 10: bitfields, bit tests, popcount, count-leading-zeros, sign extension.
 * Exercises and/orr/eor/bic, lsl/lsr, clz (ARMv5+), and bitfield insert/
 * extract sequences. Exit code 30. */
#include "payload.h"

struct Flags {
    u32 a : 3;
    u32 b : 5;
    u32 c : 7;
    u32 d : 17;
};

static volatile u32 v = 0xf0f0a55au;
static volatile u32 seed = 0x12345678u;

static u32 popcount(u32 x) {
    u32 n = 0;
    while (x) {
        x &= x - 1u;
        n++;
    }
    return n;
}

static u32 clz32(u32 x) {
    if (x == 0u)
        return 32u;
    return (u32)__builtin_clz(x);
}

static u32 sign_extend12(u32 x) {
    return (u32)((s32)(x << 20) >> 20);
}

int payload_main(void) {
    struct Flags f;
    u32 bits, nib, ext, mix;

    f.a = 5u;
    f.b = 17u;
    f.c = 99u;
    f.d = 0x1abcd;
    bits = (f.a << 0) | (f.b << 3) | (f.c << 8) | (f.d << 15);

    nib = (v >> 8) & 0xfu;
    ext = sign_extend12(seed & 0xfffu);
    mix = (v & ~seed) | (seed & 0x00ff00ffu);
    mix ^= (v << 7) | (v >> 25);

    p_hex("bits", bits);
    p_hex("field_a", f.a);
    p_hex("field_b", f.b);
    p_hex("field_c", f.c);
    p_hex("field_d", f.d);
    p_dec("popcount", popcount(seed));
    p_dec("clz", clz32(seed));
    p_dec("clz0", clz32(0u));
    p_hex("nib", nib);
    p_hex("ext", ext);
    p_hex("mix", mix);
    return 30;
}
