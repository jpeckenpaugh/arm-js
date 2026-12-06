/*
 * Tiny freestanding runtime for the B10 ARM payload corpus.
 *
 * The payloads are built with:
 *   arm-linux-gnueabi-gcc -O2 -static -nostdlib -ffreestanding -fno-builtin
 *                         -fno-unwind-tables -fno-asynchronous-unwind-tables
 *                         ... -lgcc
 *
 * Why no glibc: static glibc startup reads the ARM kuser helper page at
 * 0xffff0fe0, which arm-js currently permission-faults on (see
 * docs/results/2026-12-06-b10-payload-corpus.md). A freestanding binary still
 * exercises the CPU/ISA exactly, drops ~500 KiB of libc noise per payload, and
 * keeps stdout byte-exact. Division still goes through libgcc
 * (__aeabi_uidiv / __aeabi_idivmod / __aeabi_uldivmod), which is the point.
 *
 * The ABI here is Linux ARM EABI: r7 = syscall number, svc #0.
 */
#ifndef ARMJS_PAYLOAD_H
#define ARMJS_PAYLOAD_H

typedef unsigned int u32;
typedef signed int s32;
typedef unsigned short u16;
typedef signed short s16;
typedef unsigned char u8;
typedef signed char s8;
typedef unsigned long long u64;
typedef signed long long s64;

/* ---- raw syscalls ------------------------------------------------------- */

static inline long p_sys3(long n, long a, long b, long c) {
    register long r0 __asm__("r0") = a;
    register long r1 __asm__("r1") = b;
    register long r2 __asm__("r2") = c;
    register long r7 __asm__("r7") = n;
    __asm__ volatile("svc #0" : "+r"(r0) : "r"(r1), "r"(r2), "r"(r7) : "memory");
    return r0;
}

static inline long p_sys1(long n, long a) {
    register long r0 __asm__("r0") = a;
    register long r7 __asm__("r7") = n;
    __asm__ volatile("svc #0" : "+r"(r0) : "r"(r7) : "memory");
    return r0;
}

#define P_SYS_WRITE 4
#define P_SYS_EXIT_GROUP 248

static inline void p_write(const void *buf, u32 n) {
    p_sys3(P_SYS_WRITE, 1, (long)buf, (long)n);
}

static inline u32 p_strlen(const char *s) {
    u32 n = 0;
    while (s[n])
        n++;
    return n;
}

static inline void p_puts(const char *s) {
    p_write(s, p_strlen(s));
}

static inline void p_putu(u32 v) {
    char b[12];
    int i = 0;
    if (!v) {
        p_write("0", 1);
        return;
    }
    while (v) {
        b[i++] = (char)('0' + (v % 10u));
        v /= 10u;
    }
    while (i > 0) {
        i--;
        p_write(&b[i], 1);
    }
}

static inline void p_puthex(u32 v) {
    static const char hx[] = "0123456789abcdef";
    char b[8];
    int i;
    for (i = 7; i >= 0; i--) {
        b[i] = hx[v & 15u];
        v >>= 4;
    }
    p_write(b, 8);
}

/* One label per line: "<label> <hex>\n" */
static inline void p_hex(const char *label, u32 v) {
    p_puts(label);
    p_write(" ", 1);
    p_puthex(v);
    p_puts("\n");
}

/* One label per line: "<label> <decimal>\n" */
static inline void p_dec(const char *label, u32 v) {
    p_puts(label);
    p_write(" ", 1);
    p_putu(v);
    p_puts("\n");
}

static inline __attribute__((noreturn)) void p_exit(int code) {
    p_sys1(P_SYS_EXIT_GROUP, code);
    for (;;) {
    }
}

/* ---- symbols the compiler/libgcc can reference ------------------------- */

/* libgcc's 64-bit divide-by-zero helper (__aeabi_ldiv0) calls raise(). */
__attribute__((used)) int raise(int sig) {
    (void)sig;
    return 0;
}

__attribute__((used)) void *memcpy(void *d, const void *s, u32 n) {
    unsigned char *dd = (unsigned char *)d;
    const unsigned char *ss = (const unsigned char *)s;
    u32 i;
    for (i = 0; i < n; i++)
        dd[i] = ss[i];
    return d;
}

__attribute__((used)) void *memset(void *d, int c, u32 n) {
    unsigned char *dd = (unsigned char *)d;
    u32 i;
    for (i = 0; i < n; i++)
        dd[i] = (unsigned char)c;
    return d;
}

__attribute__((used)) void *memmove(void *d, const void *s, u32 n) {
    unsigned char *dd = (unsigned char *)d;
    const unsigned char *ss = (const unsigned char *)s;
    u32 i;
    if (dd < ss) {
        for (i = 0; i < n; i++)
            dd[i] = ss[i];
    } else {
        for (i = n; i > 0; i--)
            dd[i - 1] = ss[i - 1];
    }
    return d;
}

__attribute__((used)) int memcmp(const void *a, const void *b, u32 n) {
    const unsigned char *x = (const unsigned char *)a;
    const unsigned char *y = (const unsigned char *)b;
    u32 i;
    for (i = 0; i < n; i++)
        if (x[i] != y[i])
            return (int)x[i] - (int)y[i];
    return 0;
}

/* ---- entry point ------------------------------------------------------- */

int payload_main(void);

__attribute__((noreturn)) void _start(void) {
    p_exit(payload_main());
}

#endif /* ARMJS_PAYLOAD_H */
