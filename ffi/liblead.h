#ifndef _H_LIBLEAD_DEF
#define _H_LIBLEAD_DEF

#include <stdint.h>
#include <stdio.h>
#include <stdbool.h>

enum SCALARS {
    INTEGER = 'I',
    FLOAT   = 'F',
    BOOLEAN = 'B',
    CHAR    = 'C',
    BOX     = 'X',
};

typedef struct _Lead_List {
    unsigned char t;   // type
    unsigned char* i;  // data
    size_t c;          // count
    size_t d;          // dims
    size_t* r;         // rank
} Lead_List;

#define EMPTY_LIST (Lead_List) {0}

#endif

