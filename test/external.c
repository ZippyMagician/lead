// gcc -c -fpic test/external.c -Iffi -o test/external.o
// gcc -shared -o test/libexternal.so external.o

#include "liblead.h"
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>

#define max(a,b) \
    ({ __typeof__ (a) _a = (a); \
           __typeof__ (b) _b = (b); \
         _a > _b ? _a : _b; })

long maximum(long a, long b) {
    return max(a, b);
}

void print_string(char* s) {
    printf("%s\n", s);
}

Lead_List test_list(Lead_List* a, Lead_List* b) {
    printf("%lf, %lf", a, b);
    if (a->t != INTEGER || b->t != INTEGER) {
        printf("Not integers.\n");
        printf("Got: %d & %d\n", a->t, b->t);
        return EMPTY_LIST;
    }

    Lead_List r = {0};
    size_t maximum = max(a->c, b->c);

    printf("begin");
    r.t = INTEGER;
    printf("0");
    r.i = calloc(maximum, sizeof(int64_t));
    printf("1");
    r.c = maximum;
    printf("2\n");

    const int64_t* as = (int64_t*)a->i;
    const int64_t* bs = (int64_t*)b->i;
    int64_t* out = (int64_t*)r.i;
    for (uint64_t i = 0; i < maximum; i++) {
        printf("Iter\n");
        if (i < a->c) out[i] += as[i];
        if (i < b->c) out[i] += bs[i];
    }

    r.d = 1;
    r.r = malloc(sizeof(size_t) * 1);
    *r.r = r.c;
    return r;
}

