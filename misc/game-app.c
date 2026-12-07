/*
 * Freestanding ARM entry point for the arm-rs game appliance.
 *
 * The menu and both games are Rust (`rust/game-guest`, `game-core`,
 * `umpire-core`). This file only supplies raw Linux syscalls and the tiny
 * libc/runtime surface a `-nostdlib` staticlib may reference:
 *
 *   guest_read  -> read(0, buf, len)
 *   guest_write -> write(1, buf, len)
 *   guest_exit  -> exit_group(status)
 *
 * Build with misc/build-game-app.sh.
 */

typedef unsigned int u32;
typedef unsigned long ulong; /* 32-bit on ARM EABI */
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

/* ---- syscall ABI consumed by rust/game-guest ---------------------------- */

long guest_read(int fd, unsigned char *buf, ulong len) {
    return sys3(SYS_READ, fd, (long)buf, (long)len);
}

long guest_write(int fd, const unsigned char *buf, ulong len) {
    return sys3(SYS_WRITE, fd, (long)buf, (long)len);
}

__attribute__((noreturn)) void guest_exit(int code) {
    sys1(SYS_EXIT_GROUP, code);
    for (;;) {
    }
}

/* ---- Rust staticlib entry ----------------------------------------------- */

extern int game_app_main(void);

__attribute__((noreturn)) void _start(void) {
    int code = game_app_main();
    guest_exit(code);
}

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

__attribute__((used)) int raise(int sig) {
    (void)sig;
    return 0;
}

__attribute__((used)) int __aeabi_unwind_cpp_pr0(void) { return 0; }
__attribute__((used)) int __aeabi_unwind_cpp_pr1(void) { return 0; }
__attribute__((used)) int __aeabi_unwind_cpp_pr2(void) { return 0; }
__attribute__((used)) void rust_eh_personality(void) {}
