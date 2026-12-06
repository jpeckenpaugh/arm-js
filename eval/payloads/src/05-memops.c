/* 05: aligned word/byte/halfword loads and stores.
 * Exercises ldr/str, ldrb/strb, ldrh/strh, addressing modes, and
 * writeback-style array walks at -O2. Exit code 25. */
#include "payload.h"

static volatile u32 words[8];
static volatile u8 bytes[16];
static volatile u16 halfs[8];

int payload_main(void) {
    u32 wsum = 0, bsum = 0, hsum = 0;
    u32 i;

    for (i = 0; i < 8; i++)
        words[i] = 0x11111111u * (i + 1u);
    for (i = 0; i < 16; i++)
        bytes[i] = (u8)(i * 7u + 3u);
    for (i = 0; i < 8; i++)
        halfs[i] = (u16)(0x1000u + i * 0x111u);

    for (i = 0; i < 8; i++)
        wsum = (wsum << 1) ^ words[i];
    for (i = 0; i < 16; i++)
        bsum += (u32)bytes[i];
    for (i = 0; i < 8; i++)
        hsum ^= (u32)halfs[i] + i;

    words[3] = 0xdeadbeefu;
    bytes[5] = 0xa5u;
    halfs[6] = 0xcafeu;

    p_hex("w0", words[0]);
    p_hex("w3", words[3]);
    p_hex("wsum", wsum);
    p_hex("b5", (u32)bytes[5]);
    p_hex("bsum", bsum);
    p_hex("h6", (u32)halfs[6]);
    p_hex("hsum", hsum);
    return 25;
}
