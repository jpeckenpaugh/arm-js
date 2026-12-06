/*
 * UMPIRE RPS-0 interactive menu client for the arm-js Linux guest.
 *
 * Freestanding ARM (EABI): no libc, raw `svc #0`, static buffers. The rules
 * and state live in `umpire-core` (via the umpire-guest staticlib); this file
 * is only a terminal menu:
 *
 *   n            new game (seed 42)
 *   n <seed>     new game with a decimal seed
 *   r / p / s    rock / paper / scissors
 *   x            reset
 *   q            quit
 *
 * Input is line-oriented (press Enter), which works on the guest's canonical
 * serial console. Output is intentionally terse.
 *
 * Build with misc/build-umpire-guest.sh (produces /v9fs/umpire-play).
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
extern u32 umpire_phase(void);       /* 0 idle, 1 playing, 2 over */
extern u32 umpire_round(void);
extern u32 umpire_rounds(void);
extern u32 umpire_wins(void);
extern u32 umpire_losses(void);
extern u32 umpire_draws(void);
extern u64 umpire_hash(void);
extern u32 umpire_last_player(void); /* 0 R, 1 P, 2 S, 255 none */
extern u32 umpire_last_ai(void);
extern u32 umpire_last_outcome(void); /* 0 win, 1 loss, 2 draw, 255 none */
extern u32 umpire_last_reject(void);  /* 0 none, 1 invalid, 2 out-of-turn,
                                         3 match-over, 4 bad-rounds, 5 no-match */
extern u32 umpire_last_round(void);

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

/* ---- output helpers ----------------------------------------------------- */

static void write_all(int fd, const unsigned char *buf, ulong n) {
    ulong off = 0;
    while (off < n) {
        long r = sys3(SYS_WRITE, fd, (long)(buf + off), (long)(n - off));
        if (r <= 0)
            return;
        off += (ulong)r;
    }
}

static void put_str(const char *s) {
    ulong n = 0;
    while (s[n])
        n++;
    write_all(1, (const unsigned char *)s, n);
}

static void put_char(char c) {
    write_all(1, (const unsigned char *)&c, 1);
}

static void put_dec(u32 v) {
    char b[12];
    int i = 0;
    if (v == 0) {
        put_char('0');
        return;
    }
    while (v) {
        b[i++] = (char)('0' + (v % 10u));
        v /= 10u;
    }
    while (i > 0)
        put_char(b[--i]);
}

static void put_dec64(u64 v) {
    char b[24];
    int i = 0;
    if (v == 0) {
        put_char('0');
        return;
    }
    while (v) {
        b[i++] = (char)('0' + (u32)(v % 10u));
        v /= 10u;
    }
    while (i > 0)
        put_char(b[--i]);
}

static void put_hex64(u64 v) {
    static const char hx[] = "0123456789abcdef";
    char b[16];
    int i;
    for (i = 15; i >= 0; i--) {
        b[i] = hx[(u32)(v & 15u)];
        v >>= 4;
    }
    write_all(1, (const unsigned char *)b, 16);
}

/* ---- menu rendering ----------------------------------------------------- */

static void put_move(u32 code) {
    put_char(code == 0 ? 'R' : code == 1 ? 'P' : code == 2 ? 'S' : '?');
}

static void put_outcome(u32 code) {
    put_str(code == 0 ? "WIN" : code == 1 ? "LOSS" : "DRAW");
}

static void put_score(void) {
    put_dec(umpire_wins());
    put_char('-');
    put_dec(umpire_losses());
    put_char('-');
    put_dec(umpire_draws());
}

static void prompt(void) {
    put_str("> ");
}

static void menu(void) {
    if (umpire_phase() == 1)
        put_str("r rock  p paper  s scissors  x reset  q quit\n");
    else
        put_str("n new  q quit\n");
    prompt();
}

static void show_final(void) {
    put_str("FINAL score ");
    put_score();
    put_str("  hash 0x");
    put_hex64(umpire_hash());
    put_char('\n');
}

/* Print the result of the last applied intent, if it produced a round. */
static void report(void) {
    u32 rej = umpire_last_reject();
    if (rej == 5) {
        put_str("no game -- n new\n");
        return;
    }
    if (rej == 3) {
        put_str("match over -- n new\n");
        return;
    }
    if (rej) {
        put_str("invalid -- r rock  p paper  s scissors\n");
        return;
    }
    if (umpire_last_outcome() == 255)
        return;

    put_char('R');
    put_dec(umpire_last_round());
    put_str(" you ");
    put_move(umpire_last_player());
    put_str(" ai ");
    put_move(umpire_last_ai());
    put_str(" -> ");
    put_outcome(umpire_last_outcome());
    put_str("  score ");
    put_score();
    put_char('\n');
    if (umpire_phase() == 2)
        show_final();
}

static void show_start(void) {
    put_str("UMPIRE RPS-0\n");
    menu();
}

static void show_new(u64 seed) {
    put_str("seed ");
    put_dec64(seed);
    put_str("  round 1/");
    put_dec(umpire_rounds());
    put_str("  score ");
    put_score();
    put_char('\n');
    menu();
}

/* ---- intents ------------------------------------------------------------ */

static u32 build_new_match(char *buf, u64 seed) {
    const char *p = "{\"intent\":\"new_match\",\"seed\":";
    const char *q = ",\"rounds\":5}";
    u32 n = 0;
    while (*p)
        buf[n++] = *p++;
    if (seed == 0) {
        buf[n++] = '0';
    } else {
        char d[20];
        int i = 0;
        while (seed) {
            d[i++] = (char)('0' + (u32)(seed % 10u));
            seed /= 10u;
        }
        while (i > 0)
            buf[n++] = d[--i];
    }
    while (*q)
        buf[n++] = *q++;
    return n;
}

static u32 build_move(char *buf, char mv) {
    const char *p = "{\"intent\":\"play_move\",\"move\":\"";
    u32 n = 0;
    while (*p)
        buf[n++] = *p++;
    buf[n++] = mv;
    buf[n++] = '"';
    buf[n++] = '}';
    return n;
}

static u64 seed_from(const char *s, u32 n) {
    u64 v = 0;
    u32 i;
    for (i = 0; i < n; i++) {
        char c = s[i];
        if (c == ' ' || c == '\t')
            continue;
        if (c < '0' || c > '9')
            break;
        v = v * 10u + (u64)(c - '0');
    }
    return v;
}

static int has_digit(const char *s, u32 n) {
    u32 i;
    for (i = 0; i < n; i++)
        if (s[i] >= '0' && s[i] <= '9')
            return 1;
    return 0;
}

/* ---- command loop ------------------------------------------------------- */

#define LINE_CAP 256

static void process_line(const char *line, u32 len) {
    char buf[128];
    u32 n;
    char c;
    u32 i;

    /* Trim leading spaces and trailing CR. */
    i = 0;
    while (i < len && (line[i] == ' ' || line[i] == '\t'))
        i++;
    while (len > i && (line[len - 1] == '\r' || line[len - 1] == ' '))
        len--;
    if (i >= len) {
        menu();
        return;
    }
    c = line[i];

    if (c == 'q' || c == 'Q') {
        sys1(SYS_EXIT_GROUP, 0);
        for (;;) {
        }
    }
    if (c == 'n' || c == 'N') {
        u64 seed = 42;
        if (has_digit(line + i + 1, len - i - 1))
            seed = seed_from(line + i + 1, len - i - 1);
        n = build_new_match(buf, seed);
        umpire_apply((const unsigned char *)buf, n);
        show_new(seed);
        return;
    }
    if (c == 'x' || c == 'X') {
        static const char reset[] = "{\"intent\":\"reset\"}";
        umpire_apply((const unsigned char *)reset, sizeof(reset) - 1);
        put_str("reset\n");
        menu();
        return;
    }
    if (c == 'r' || c == 'R' || c == 'p' || c == 'P'
            || c == 's' || c == 'S') {
        char mv = (char)(c >= 'a' ? c - 'a' + 'A' : c);
        n = build_move(buf, mv);
        umpire_apply((const unsigned char *)buf, n);
        report();
        if (umpire_last_reject() != 0 || umpire_phase() == 2)
            menu();
        else
            prompt();
        return;
    }
    if (c == 'h' || c == 'H' || c == '?') {
        menu();
        return;
    }
    put_str("?\n");
    menu();
}

__attribute__((noreturn)) void _start(void) {
    static char line[LINE_CAP];
    u32 used = 0;

    show_start();
    for (;;) {
        unsigned char chunk[64];
        long r = sys3(SYS_READ, 0, (long)chunk, (long)sizeof(chunk));
        long i;
        if (r <= 0)
            break;
        for (i = 0; i < r; i++) {
            char c = (char)chunk[i];
            if (c == '\n' || c == '\r') {
                process_line(line, used);
                used = 0;
            } else if (used < LINE_CAP - 1) {
                line[used++] = c;
            }
        }
    }
    sys1(SYS_EXIT_GROUP, 0);
    for (;;) {
    }
}
