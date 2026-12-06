/* 06: unaligned loads/stores and packed structures.
 * With the armv5 baseline GCC has no unaligned-access support, so packed
 * fields become ldrb/strb/ldrh/strh sequences; memcpy-based word reads
 * exercise byte assembly. Exit code 26. */
#include "payload.h"

struct __attribute__((packed)) Record {
    u8 tag;
    u32 value;
    u16 half;
    u8 tail;
};

static struct Record rec = { 0x5au, 0x11223344u, 0x7788u, 0x9bu };
static volatile u8 raw[12] = {
    0x11, 0x22, 0x33, 0x44, 0x55, 0x66,
    0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc
};

static u32 load_u32_le(const u8 *p) {
    return (u32)p[0] | ((u32)p[1] << 8) | ((u32)p[2] << 16) | ((u32)p[3] << 24);
}

static void store_u32_le(u8 *p, u32 v) {
    p[0] = (u8)(v & 0xffu);
    p[1] = (u8)((v >> 8) & 0xffu);
    p[2] = (u8)((v >> 16) & 0xffu);
    p[3] = (u8)((v >> 24) & 0xffu);
}

int payload_main(void) {
    u8 scratch[8];
    u32 m0, m3, assembled;

    assembled = load_u32_le((const u8 *)raw + 1);
    memcpy(scratch, (const void *)((const u8 *)raw + 2), 4u);
    m0 = load_u32_le(scratch);
    store_u32_le(scratch + 1, 0xdeadc0deu);
    m3 = load_u32_le(scratch + 1);

    rec.value = rec.value ^ 0x0f0f0f0fu;
    rec.half = (u16)(rec.half + 0x2222u);
    rec.tail++;
    rec.tag = (u8)(rec.tag - 0x10u);

    p_hex("assembled", assembled);
    p_hex("memcpy_off", m0);
    p_hex("stored_off", m3);
    p_hex("rec_value", rec.value);
    p_hex("rec_half", (u32)rec.half);
    p_hex("rec_tail", (u32)rec.tail);
    p_hex("rec_tag", (u32)rec.tag);
    p_hex("rec_size", (u32)sizeof(rec));
    return 26;
}
