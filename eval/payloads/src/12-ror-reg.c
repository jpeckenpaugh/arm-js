/* 12: register-shifted ROR semantics.
 *
 * In register-shifted-register data-processing instructions (e.g.
 * "ror Rd, Rm, Rs") the shift type field value 3 means ROR, not RRX. RRX is
 * immediate-only. A common emulator bug is to route type 3 to RRX, which
 * rotates by one through carry instead of by Rs[7:0].
 *
 * Exit code 32. */
#include "payload.h"

static u32 ror_reg(u32 v, u32 n) {
    u32 r;
    __asm__ volatile("ror %0, %1, %2" : "=r"(r) : "r"(v), "r"(n));
    return r;
}

/* Also exercise ROR through a data-processing op (AND with shifted operand),
 * not just the MOV alias, to hit the same decode path. */
static u32 and_ror_reg(u32 a, u32 v, u32 n) {
    u32 r;
    __asm__ volatile("and %0, %1, %2, ror %3"
                     : "=r"(r) : "r"(a), "r"(v), "r"(n));
    return r;
}

static volatile u32 v = 0x89abcdefu;
static volatile u32 counts[7] = { 0u, 1u, 5u, 31u, 32u, 33u, 233u };

int payload_main(void) {
    u32 i;
    for (i = 0; i < 7u; i++) {
        p_hex("count", counts[i]);
        p_hex("ror", ror_reg(v, counts[i]));
        p_hex("and", and_ror_reg(0xffffffffu, v, counts[i]));
    }
    return 32;
}
