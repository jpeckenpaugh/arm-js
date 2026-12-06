/* 08: recursion, mutual recursion, and branching.
 * Exercises stack frames (push/pop, lr), bl/bx, and deep branch chains.
 * Exit code 28. */
#include "payload.h"

static u32 fib(u32 n) {
    if (n < 2u)
        return n;
    return fib(n - 1u) + fib(n - 2u);
}

static u32 gcd(u32 a, u32 b) {
    if (b == 0u)
        return a;
    return gcd(b, a % b);
}

static u32 ackermann(u32 m, u32 n) {
    if (m == 0u)
        return n + 1u;
    if (n == 0u)
        return ackermann(m - 1u, 1u);
    return ackermann(m - 1u, ackermann(m, n - 1u));
}

static u32 is_even(u32 n);
static u32 is_odd(u32 n);

static u32 is_odd(u32 n) {
    if (n == 0u)
        return 0u;
    return is_even(n - 1u);
}

static u32 is_even(u32 n) {
    if (n == 0u)
        return 1u;
    return is_odd(n - 1u);
}

static u32 digit_sum(u32 n) {
    if (n < 10u)
        return n;
    return (n % 10u) + digit_sum(n / 10u);
}

int payload_main(void) {
    p_dec("fib18", fib(18u));
    p_dec("gcd", gcd(1071u, 462u));
    p_dec("ack", ackermann(2u, 3u));
    p_dec("even20", is_even(20u));
    p_dec("odd21", is_odd(21u));
    p_dec("digitsum", digit_sum(123456789u));
    return 28;
}
