/* 14: UMPIRE splitmix64 AI derivation.
 *
 * Reproduces `umpire-core`'s coordinate-addressed AI:
 *   mixed = splitmix64(seed ^ round ^ PURPOSE_RPS_AI)
 *   move  = mixed % 3
 * The first two rounds of the guest client matched; later rounds diverged, so
 * this isolates the 64-bit arithmetic (add/xor/shift/multiply/modulo).
 *
 * Exit code 34. */
#include "payload.h"

#define PURPOSE_RPS_AI 0x5250535f41495f31ULL

static u64 splitmix64(u64 x) {
    u64 z;
    x = x + 0x9e3779b97f4a7c15ULL;
    z = x;
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;
    return z ^ (z >> 31);
}

static volatile u64 seed = 42ULL;

int payload_main(void) {
    u32 round;
    for (round = 1; round <= 5; round++) {
        u64 mixed = splitmix64(seed ^ (u64)round ^ PURPOSE_RPS_AI);
        p_dec("round", round);
        p_hex("hi", (u32)(mixed >> 32));
        p_hex("lo", (u32)mixed);
        p_dec("move", (u32)(mixed % 3u));
    }
    return 34;
}
