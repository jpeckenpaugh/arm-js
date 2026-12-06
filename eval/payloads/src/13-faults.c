/* 13: a faulting user process must not stop the emulator.
 *
 * Each child performs a genuine guest memory/instruction fault and dies from
 * the resulting signal (SIGSEGV / SIGILL).  The parent reaps it with waitpid,
 * prints the raw wait status and signal number, then keeps running and exits
 * with its own status.  A host that treats a guest fault as fatal fails the
 * whole payload (no output, emulator running=false).
 *
 * Exit code 33. */
#include "payload.h"

#define P_SYS_FORK 2
#define P_SYS_WAIT4 114

static inline long p_sys4(long n, long a, long b, long c, long d) {
    register long r0 __asm__("r0") = a;
    register long r1 __asm__("r1") = b;
    register long r2 __asm__("r2") = c;
    register long r3 __asm__("r3") = d;
    register long r7 __asm__("r7") = n;
    __asm__ volatile("svc #0" : "+r"(r0)
                     : "r"(r1), "r"(r2), "r"(r3), "r"(r7) : "memory");
    return r0;
}

static void child_segv(void) {
    volatile u32 *p = (volatile u32 *)0;
    *p = 0xdeadbeefu;
}

static void child_ill(void) {
    __asm__ volatile("udf #0");
}

static int run_child(void (*fn)(void)) {
    long pid;
    int status = 0;
    long r;

    pid = p_sys1(P_SYS_FORK, 0);
    if (pid == 0) {
        fn();
        p_exit(0); /* not reached if the fault was delivered */
    }
    if (pid < 0)
        return -1;
    r = p_sys4(P_SYS_WAIT4, pid, (long)&status, 0, 0);
    if (r != pid)
        return -2;
    return status;
}

int payload_main(void) {
    int st;

    st = run_child(child_segv);
    p_hex("segv_status", (u32)st);
    p_hex("segv_signo", (u32)(st & 0x7f));

    st = run_child(child_ill);
    p_hex("ill_status", (u32)st);
    p_hex("ill_signo", (u32)(st & 0x7f));

    p_puts("survived\n");
    return 33;
}
