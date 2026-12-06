/*
 * UMPIRE RPS-0 guest client for the arm-js Linux guest.
 *
 * Freestanding ARM (EABI) binary: no libc, raw `svc #0` syscalls, static
 * buffers. The authority and canonical event rendering live in
 * `umpire-core` via the `umpire-guest` staticlib; this file is only the
 * terminal adapter (read stdin, split JSONL intents, write events).
 *
 * Build with misc/build-umpire-guest.sh.
 *
 * Usage in the guest:
 *   /v9fs/umpire-guest < /v9fs/basic.jsonl
 * or interactively type one JSON intent per line:
 *   {"intent":"new_match","seed":42,"rounds":5}
 *   {"intent":"play_move","move":"R"}
 */

typedef unsigned int u32;
typedef unsigned long ulong;      /* 32-bit on ARM EABI */
typedef unsigned long long u64;

#define SYS_READ 3
#define SYS_WRITE 4
#define SYS_EXIT_GROUP 248

static inline long sys3(long n, long a, long b, long c) {
    register long r0 __asm__("r0") = a;
    register long r1 __asm__("r1") = b;
    register long r2 __asm__("r2") = c;
    register long r7 __asm__("r7") = n;
    __asm__ volatile("svc #0"
                     : "+r"(r0)
                     : "r"(r1), "r"(r2), "r"(r7)
                     : "memory");
    return r0;
}

static inline long sys1(long n, long a) {
    register long r0 __asm__("r0") = a;
    register long r7 __asm__("r7") = n;
    __asm__ volatile("svc #0" : "+r"(r0) : "r"(r7) : "memory");
    return r0;
}

/* ---- authority adapter (Rust staticlib) --------------------------------- */

extern ulong umpire_apply(const unsigned char *line, ulong len);
extern const unsigned char *umpire_out_ptr(void);
extern u32 umpire_diag_hi(u32 round);
extern u32 umpire_diag_lo(u32 round);
extern u32 umpire_diag_move(u32 round);

/* ---- freestanding runtime bits the Rust/libgcc objects may reference ---- */

__attribute__((used)) void *memcpy(void *dst, const void *src, ulong n) {
    unsigned char *d = (unsigned char *)dst;
    const unsigned char *s = (const unsigned char *)src;
    ulong i;
    for (i = 0; i < n; i++)
        d[i] = s[i];
    return dst;
}

__attribute__((used)) void *memset(void *dst, int c, ulong n) {
    unsigned char *d = (unsigned char *)dst;
    ulong i;
    for (i = 0; i < n; i++)
        d[i] = (unsigned char)c;
    return dst;
}

__attribute__((used)) int memcmp(const void *a, const void *b, ulong n) {
    const unsigned char *x = (const unsigned char *)a;
    const unsigned char *y = (const unsigned char *)b;
    ulong i;
    for (i = 0; i < n; i++)
        if (x[i] != y[i])
            return (int)x[i] - (int)y[i];
    return 0;
}

__attribute__((used)) int bcmp(const void *a, const void *b, ulong n) {
    return memcmp(a, b, n);
}

__attribute__((used)) void *memmove(void *dst, const void *src, ulong n) {
    unsigned char *d = (unsigned char *)dst;
    const unsigned char *s = (const unsigned char *)src;
    ulong i;
    if (d < s) {
        for (i = 0; i < n; i++)
            d[i] = s[i];
    } else {
        for (i = n; i > 0; i--)
            d[i - 1] = s[i - 1];
    }
    return dst;
}

/* libgcc's divide-by-zero helper calls raise(). */
__attribute__((used)) int raise(int sig) {
    (void)sig;
    return 0;
}

/* Unwind-table anchors referenced by the Rust staticlib when built without
 * libstd/unwind. Panics abort (the Rust panic handler loops), so these are
 * never actually invoked; they only satisfy the ARM exidx relocations. */
__attribute__((used)) int __aeabi_unwind_cpp_pr0(void) { return 0; }
__attribute__((used)) int __aeabi_unwind_cpp_pr1(void) { return 0; }
__attribute__((used)) int __aeabi_unwind_cpp_pr2(void) { return 0; }
__attribute__((used)) void rust_eh_personality(void) {}

/* ---- terminal adapter --------------------------------------------------- */

#define LINE_CAP 1024

static void write_all(int fd, const unsigned char *buf, ulong n) {
    ulong off = 0;
    while (off < n) {
        long r = sys3(SYS_WRITE, fd, (long)(buf + off), (long)(n - off));
        if (r <= 0)
            return;
        off += (ulong)r;
    }
}

static void put_char(char c) {
    write_all(1, (const unsigned char *)&c, 1);
}

static void put_str(const char *s) {
    ulong n = 0;
    while (s[n])
        n++;
    write_all(1, (const unsigned char *)s, n);
}

static void put_hex32(u32 v) {
    static const char hx[] = "0123456789abcdef";
    char b[8];
    int i;
    for (i = 7; i >= 0; i--) {
        b[i] = hx[v & 15u];
        v >>= 4;
    }
    write_all(1, (const unsigned char *)b, 8);
}

static void diag(void) {
    u32 r;
    for (r = 1; r <= 5; r++) {
        put_str("D");
        put_char((char)('0' + r));
        put_char(' ');
        put_hex32(umpire_diag_hi(r));
        put_char(' ');
        put_hex32(umpire_diag_lo(r));
        put_char(' ');
        put_char((char)('0' + umpire_diag_move(r)));
        put_char('\n');
    }
}

static void process_line(const unsigned char *line, ulong len) {
    ulong out_len;
    /* Strip a trailing CR from CRLF input. */
    if (len > 0 && line[len - 1] == '\r')
        len--;
    if (len == 0)
        return;
    if (len == 4 && line[0] == 'd' && line[1] == 'i'
            && line[2] == 'a' && line[3] == 'g') {
        diag();
        return;
    }
    out_len = umpire_apply(line, len);
    if (out_len > 0)
        write_all(1, umpire_out_ptr(), out_len);
}

__attribute__((noreturn)) void _start(void) {
    static unsigned char line[LINE_CAP];
    ulong used = 0;

    for (;;) {
        unsigned char chunk[256];
        long n = sys3(SYS_READ, 0, (long)chunk, (long)sizeof(chunk));
        long i;
        if (n <= 0)
            break;
        for (i = 0; i < n; i++) {
            unsigned char c = chunk[i];
            if (c == '\n' || c == '\r') {
                process_line(line, used);
                used = 0;
            } else if (used < LINE_CAP) {
                line[used++] = c;
            }
        }
    }
    if (used > 0)
        process_line(line, used);

    sys1(SYS_EXIT_GROUP, 0);
    for (;;) {
    }
}
