/* 09: loops and struct handling.
 * Insertion sort over a struct array plus a static linked list; exercises
 * nested loops, ldr/str with structure offsets, and branch-heavy code.
 * Exit code 29. */
#include "payload.h"

struct Item {
    u32 key;
    u16 weight;
    u8 tag;
};

static struct Item items[10] = {
    { 91u, 3u, 'a' }, { 12u, 9u, 'b' }, { 47u, 1u, 'c' },
    {  5u, 7u, 'd' }, { 68u, 2u, 'e' }, { 23u, 5u, 'f' },
    { 77u, 4u, 'g' }, { 34u, 8u, 'h' }, { 58u, 6u, 'i' },
    { 16u, 0u, 'j' },
};

struct Node {
    u32 value;
    const struct Node *next;
};

static const struct Node n5 = { 5u, 0 };
static const struct Node n4 = { 11u, &n5 };
static const struct Node n3 = { 17u, &n4 };
static const struct Node n2 = { 23u, &n3 };
static const struct Node n1 = { 29u, &n2 };

int payload_main(void) {
    u32 i, j, sum = 0, wsum = 0, nested = 0;
    const struct Node *p;

    for (i = 1; i < 10u; i++) {
        struct Item key = items[i];
        j = i;
        while (j > 0u && items[j - 1u].key > key.key) {
            items[j] = items[j - 1u];
            j--;
        }
        items[j] = key;
    }

    for (i = 0; i < 10u; i++) {
        sum = sum * 3u + items[i].key;
        wsum += (u32)items[i].weight * (i + 1u);
    }

    for (p = &n1; p; p = p->next)
        nested += p->value;

    for (i = 0; i < 6u; i++) {
        for (j = 0; j < i; j++)
            nested += (i ^ j) + 1u;
    }

    p_hex("sorted0", items[0].key);
    p_hex("sorted1", items[1].key);
    p_hex("sorted9", items[9].key);
    p_hex("sum", sum);
    p_hex("wsum", wsum);
    p_hex("nested", nested);
    p_hex("tag7", (u32)items[7].tag);
    return 29;
}
