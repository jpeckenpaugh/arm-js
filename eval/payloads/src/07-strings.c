/* 07: hand-written string/memory loops (no libc calls).
 * Exercises byte loads/stores, compares, conditional branches, and
 * memmove's direction split. Exit code 27. */
#include "payload.h"

static const char s1[] = "arm-js payload corpus";
static char buf[64];

static u32 str_len(const char *s) {
    const char *p = s;
    while (*p)
        p++;
    return (u32)(p - s);
}

static s32 str_cmp(const char *a, const char *b) {
    while (*a && *a == *b) {
        a++;
        b++;
    }
    return (s32)(u8)*a - (s32)(u8)*b;
}

static void str_copy(char *d, const char *s) {
    while ((*d++ = *s++) != '\0')
        ;
}

static void str_reverse(char *s) {
    u32 n = str_len(s);
    u32 i;
    for (i = 0; i < n / 2u; i++) {
        char t = s[i];
        s[i] = s[n - 1u - i];
        s[n - 1u - i] = t;
    }
}

static u32 checksum(const char *s, u32 n) {
    u32 h = 2166136261u;
    u32 i;
    for (i = 0; i < n; i++) {
        h ^= (u32)(u8)s[i];
        h *= 16777619u;
    }
    return h;
}

int payload_main(void) {
    u32 len = str_len(s1);
    s32 eq = str_cmp(s1, s1);
    s32 lt = str_cmp("abc", "abd");
    s32 gt = str_cmp("b", "a");
    u32 csum, moved;

    str_copy(buf, s1);
    str_reverse(buf);
    csum = checksum(s1, len);

    /* memmove with overlap in both directions */
    memmove(buf + 2, buf, 8u);
    memmove(buf, buf + 4, 8u);
    moved = checksum(buf, 12u);

    p_dec("len", len);
    p_dec("eq", (u32)eq);
    p_dec("lt_neg", (u32)lt);
    p_dec("gt_pos", (u32)gt);
    p_hex("checksum", csum);
    p_hex("moved", moved);
    p_hex("tail", (u32)(u8)buf[11]);
    return 27;
}
