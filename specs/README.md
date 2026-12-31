# lead specs
WIP general documentation + specs for lead and it's differences with `ayr`.

## Table of Contents
* [Array model](#array-model)
* [Basic syntax](#basic-syntax)
* [User functions](#user-functions)
* [Trains](#trains)
* [Symbols](#symbols)
* [Binders](#binders)
* [Library builtins](#library-builtins)
* [FFI](#ffi)
* [Internals](#internals)

## Array Model
`lead` uses the boxed array model, similar to [J](https://jsoftware.com), although there are a few implementation specific differences.

A general **Type** can be either a **Primitive** (i.e. a **List**), a **Map**, or a **Function**. Primitive Lists can contain *i64*, *f64*, *bool*, *u8*, or *Boxes*. Boxes are treated internally
as pointers to a **Type**. A *u8*/byte array is treated as a string.

Similarly, **Maps** contain keys and values, which are Strings and Boxes respectively.

**Lists** can be of multiple dimensions. For instance, a 3-length array, a 2 x 2 matrix, etc.

### Example Code
```
    <2 3 6
[ 2 3 6 ]
    1
1
    1 2 3 ; _4 5 11
 1  2  3
_4  5 11
```

## Basic syntax
General types come in the form of signed numerics and strings, which may or may not be scalar values. A list, similar to **APL**, is denoted with a series of these general values separated by spaces.

Incomplete operations within groups **or** assigned to a variable are called [Trains](#trains). Binders/Operators are left-assosciative, while Symbols/Functions are right-assosciative.

lead also supports block syntax, which can take one or two variables. The right variable is `y`, and the left is `x`. For example:
```
    {{ 3 * y }} 4
12
```
Additionally, blocks can recurse via the variable `v`, which refers to themselves. These can be used in any place any symbol or group could also be used.

Finally, blocks can take operands, using two fully reserved literal names.
```
    atop: {{ xx yy y }}
    = atop - 1 2 3
_1
_2
_3
```
That is, `xx` is the left operand, and `yy` is the right.

A trailing, unmatched `)` can denote a newline, while currently `--` is used to denote comments.

lead supports a feature called **Tags**, which are marked with square brackets surrounding a single token. For instance:
```
    [`B] 1 0 0 0 2 7 0    -- Cast primitive to boolean list
1 0 0 0 1 1 0
    [~] 1 + 10            -- Silent, discards value
    add: [{] x + y        -- Anonymous, one line block
```
As can be seen, some tags are used to denote syntactic meaning, while others are similar to functions, albeit not usable in trains.

Another use case of this is for the definition of maps. For example:
```
    map: [:] { a: 'aardvark'; word: 'stout' }
    map.word
stout
```
A trailing dot token following a literal is marked as an accessor, which allows one to index into maps.
Currently this feature is not variadic. Similarly, some functions will also work on maps, although not all do accept one as an argument.

### Data Types
#### Numbers
`_` represents a negative sign. Literal floats and scientific notation are supported. For example,
```
    e2
100
    _3.76
_3.76
```
Additionally, support exists for arbitrary radices for numeric values. It is ordered `0`..`9`, `a`..`z` (for a total of 35). For example:
```
    16_ff
255
    2_1011
11
```

#### Strings
As stated earlier, strings are simply primitive lists of bytes. `'hello world' + 3` will print a string where each character is offset from 3 by the string `hello world`. 
Character matrices and higher rank data is also supported. To display a string in numeric form, you can use the `+` prefix, which monadically will cast chars to integers.

Additionally, the **`** character can denote word literals, specifically when the next characters are ascii alphabetic only. For instance,
```
    `C
C
    `list`of`words
┌──────┬────┬───────┐
│ list │ of │ words │
└──────┴────┴───────┘
```
Strings also support basic escaped characters, those being `\\n`, `\\t`, `\\'`, `\\0`.

As strings are stored as `u8` bytes, and not `u32` codepoints, the same attention must be paid to non-ascii strings one would in another language with similar data types.

#### General Lists
Each list has a rank, which denotes its shape. For instance, the 3 x 2 primitive list:
```
0 0 0
0 0 0
```
As list gains dimensions, these are represented by a new integer in the rank, representing the size in that dimension. This array has `3` columns and `2` rows<br>
These could also be referred to as **axes**: the first axis is the newest dimension; in this case being the *rows*. A one dimensional array's first axis would be its *columns*.

As in J, the rank grows outwards. The first value will always be the first axis, the second will always be the second, and so on. In pure mathematics, the above list would be considered 2 x 3, for example.

### Symbols and Operators
A symbol refers to a built-in ascii symbol that denotes a monadic/dyadic function. An operator, or binder, refers to a symbol that monadically and/or dyadically takes a function and does something with them. 
For example, take the `+` (add) symbol, `-` (subtract/negate) symbol, `>` (first) symbol, and the `&` (atop) operator:

```
    1 2 + 3
4 5
    > 1 2 3
1
    1 2 3 -&+ 4 5 6
_5 _7 _9
```
Some symbols feature overloads dependent on the types passed. For instance, monadic `+` is both absolute value, and a numeric cast.
`-` monadically is negation, boolean negation, and swaps the case of ascii characters in a byte string.

The same is true for operators, `&` is *bind* when provided an instant as argument (List or Map).

### Control Flow
Basic control flow can be achieved in ayr through the use of `:`. In general,
```
(COND) : IF
ELSE
```
is equivalent to JS'
```
if (COND) { IF }
else { ELSE }
```
Although, there is no method to early return from the statement. There are no ways of creating loops, or any similar control flow in the language, besides the above conditional, `".`, and any extant behavior deliverable from the two.

### Syntactic Ambiguity
As a result of the limited characters available within ASCII, and my own questionable design choices, there's some sketchy ambiguity within
certain statements. Anyways, I'll provide them below. There's probably some weird edge case I've missed somewhere..

Some of these are addressed in other sections
#### `(`
Pretty standard in array languages, this can be instant or denote a train
#### `[`
The true final boss. Below:
- The left identity function
- An internal
```
[]NAME
```
- A tag (`[ <token> ]`)
```
[?]
[~]
```
- Maps (extension of tag). This one completely overrides a few symbols
```
[:] { name: expr ; name2: expr }
```
- Destructuring, must contain at least one `:` and one literal.
```
    x [ [x:] : 1 2 3
1
    rest [ [:rest] : 1 2 3
2 3
    x [ [:x:] : 1 2 3
2
```
#### `:`
In maps, this assigns a value to a key
```
    [:] { key : value ; key2 : value2 }
```
In general, this is assignment
```
    x :  4   -- scoped assignment
    x
    x :: 4   -- global assignment
4
```
Preceeding a train, shifts to partial application
```
    (: - % {) 3
_0.25
```
Following an instant, denotes a conditional (see above)

## User Functions
User functions refer to, as the name implies, functions defined by the user. For instance,
```
    add: +
    4 add 5
9
```
They are defined with the syntax `<name> : <expression>`. These can be constant values, incomplete trains, blocks, etc.
All function definitions are one line by default, so a block is necessary to create larger function bodies.

## Trains
There are two types of trains: partial trains and APL-style trains. First the default, APL-style:<br>
*Key: lowercase letters represent symbols and uppercase represent immediates*

```
(f g) A          -> f g A
A (f g) B        -> A f g B
(A f) B          -> A f B
(f g h) A        -> (f A) g h A
A (f g h) B      -> (A f B) g A h B
(f g h i) A      -> f (g A) h i A
..etc
```
Partial trains are also present in lead, and are usable by prefixing a train with `:`. For example:
```
(: f g h) A      -> f g h A
A (: f g h) B    -> f g A h B
```
Partial trains, of course, support constants within them too.

## Symbols
|  Symbol  |   Monadic  | Rank |    Dyadic    |  Rank | Notes |
|:--------:|:----------:|:----:|:------------:|:-----:|:-----:|
|  ```+``` |Abs / Cast(`I)| 0  |      Add     |  0 0  |       |
| ```+:``` |    Double  |   0  | Wrapping Add / Bool XOR|  0 0  |       |
|  ```-``` |\`B Neg / Swp case| 0  |Sub       |  0 0  |\`N: negate, \`B: boolean not, \`C: swap cases|
| ```-:``` |    Halve   |   0  |   Abs Diff   |  0 0  |       |
|  ```*``` |Sign / Case |   0  | Mul / Bool AND|  0 0 |Cases: (`1 _1 0 = *'Ab '`)|
|  ```%``` | Recip/Mask |   0  |    Div       |  0 0  |\`B: treat as binary mask to bytes|
| ```%:``` |    Sqrt    |   0  |   Nth Root   |  0 0  |(dyad): args swapped|
|   `\|`   | Bool NOT   |   0  | Residue / Bool OR|   |  0 0  |(dyad): args swapped|
|   `\|:`  |   Descend  |   0  |     Axes     | 1 99  |(dyad): reorder axes based on indices|
|   `\|.`  |   Reverse  |  99  |    Rotate    | 0 99  |       |
|  ```!``` |  Factorial |   0  |Binomial / \`X: Map / \`: Find / Join / \`C: Format|0 0|Construct map from key/values, find keys in map, join 2 maps, format string|
|  ```<``` |    Box     |  99  |   Less Than  |  0 0  |       |
| ```<:``` |  Grade Up  |  99  |      LTE     |  0 0  |e.g.: `(-:]+/&~<:~&:floor 0 _1-:&+#)` finds median|
| ```<.``` |    Floor   |   0  |      Min     |  0 0  |See notes of `>.`|
|  ```>``` |   Unbox    |  99  | Greater Than |  0 0  |       |
| ```>:``` |  Grade Down|  99  |      GTE     |  0 0  |`sdown:~&:>:`|
| ```>.``` |    Ceil    |   0  |     Max      |  0 0  |Unlike arithmetic ops, will take different ranks|
|  ```^``` |     Exp    |   0  |    Pow       |  0 0  |(dyad): args swapped|
|  ```$``` |    Shape   |  99  |    Reshape   | 1 99  |       |
|  ```[``` |  Identity  |  99  |     Left     | 99 99 |       |
|  ```]``` |  Identity  |  99  |     Right    | 99 99 |       |
|  ```?``` | Dedup      |  99  |     Group    | 99 1  |Keys on right repr. indices of corresponding buckets. Leading axis|
| ```?:``` |    Shuffle |  99  |    Without   | 99 99 |(monad): requires `rand` feature|
| ```?.``` |   Roll     |   0  |     Deal     |  0 99 |Requires `rand` feature. Roll: 0 -> \`B, 1 -> \`F [0..1), n -> \`I [0..n). Deal: `x ?. y` = `x ?. (~i) - []RANGEI`, `x ?. N` = `x ?. N` |
|  ```=``` | Transpose/Keys|2  |   Equality   |  0 0  |Yields list of keys of map|
|  ```~``` |  One-Range |   0  |     Index    | 99 0  |\`C (monad): alphabet upto arg|
| ```~:``` | Identity Mat|  0  |  Find Index  | 99 0  |       |
|  ```,``` |Ravel/Values|  99  |  Concatenate |  1 1  |Yields values of map|
| ```,:``` |   Squish   |  99  |   Membership | 99 99 |       |
|  ```;``` |    Mold    |   1  |     Table    | 99 99 |Uses scalar fill char|
|  ```#``` |   Tally    |  99  |    Replicate | 99 1  |Also tallies maps|
| ```#:``` | Encode 2   |   0  |    Encode    |  1 0  |Monad yields boolean mask|
| ```#.``` | Decode 2   |   1  |    Decode    |  1 1  |scalar radix fills|
|  ```{``` |    Inc     |   0  |      Take    |  1 99 |Uses scalar fill char for out of bounds|
|  ```}``` |    Dec     |   0  |      Drop    |  1 99 |Drops from leading axis descending, negative starts from back|

#### `!`
Binomial is only really useful for integers and floats, so there are quite a few overloads here
- Map (`X`)
```
    map: `a`b ! `aardvark`binary
    map.a
aardvark
    map.b
binary
```
- Format (`C` / \[`C` *or* `X`])
```
    '%--%' ! `hello`world
hello--world
    '%\%' ! 1 2 3
1 2 3%
```
- Binomial (`I` / `F` / `B`) 
> Note: will probably overload `B` at some point
```
    4 ! 10
240
```
- Find (`:`)
```
    [:]{a:1 2 3;b:4} ! `a
1 2 3
```
- Join (`:`)
```
    map: [:]{a:1} ! [:]{b:2}
    ;, map
ab
```

## Binders
|  Binder |   Usage   | Monadic | Rank | Dyadic | Rank |        Notes       |
|:-------:|:---------:|:-------:|:----:|:------:|:----:|:------------------:|
| ```&``` | ```u&v```/```n&v```/```u&n``` | Compose |  N/A |  Atop  |  N/A | Binds if imm.      |
| ```&:```| ```u&:v```/```n&:v```/```u&:n```|   Hook  |  N/A |  Hook  |  N/A | Binds as default if imm. |
| ```/``` |  ```u/``` |   Fold  |   1  | N-wise Reduce | 0 99 |              |
| ```\``` |  ```u\``` |   Scan  |  99  |  Table |99 99 | TODO: Move monad `/` to leading axis?|
| ```@``` | ```u@v```/```u@n``` | Compose |  N/A |  Over  |  N/A | Rank if right arg is immediate |
| ```@:```| ```u@:v```/```u@:n```| Otherwise | N/A | Otherwise | N/A | Runs right if left fails |
| ``` ` ```| ```u` ```|   Tie   |  N/A | Commute|  N/A | Flips operands if attached to dyadic operator|
| ```"``` |  ```u"``` |   Each  |  99  |  Each  |99 99 | Each of leading axis |
| ```":```|  ```u":```|  Atoms  |   0  |  Atoms | 0 0  | Applies through boxed atoms |
| ```".```|```u".v```/```u".n```| Repeat/Until| 99 | Repeat/Until | 99, 99| Dyadic until described below |
| ```$.```|```M$.```/```F$.```/```S$.```| Wrapped| 99 | Wrapped | 99|\`: : alt. of `!` map indexing. \`C: arbitrary execution, yields function. \`{}: yields callable function from `Type`. |

#### Monad vs. Dyad ```u".v```
For instance, in the case of:
```
(2*)".(8<) 2
```
It is calculated as thus:
1. `2 * 2` ⇒ `4`
2. `2 (8<) 4` ⇒ `8 < 4` ⇒ `0`
3. `2 * 4` ⇒ `8`
4. `4 (8<) 8` ⇒ `8 < 8` ⇒ `0`
5. `2 * 8` ⇒ `16`
6. `8 (8<) 16` ⇒ `8 < 16` ⇒ `1`
7. `16`
While for the case of:
```
2 *". (40<) 4
```
It is calculated as:
1. `2 * 4` ⇒ `8`
2. `(40<) 8` ⇒ `0`
3. `8 * 4` ⇒ `32`
4. `(40<) 32` ⇒ `0`
5. `32 * 4` ⇒ `128`
6. `(40<) 128` ⇒ `1`
7. `128`
## Library Builtins
TODO. Some basic standard library features are provided by me, and baked into the binary.
    
    []import 'std'
    []import 'math'
    []import 'str'
    []import 'ops'
    []import 'time'
As I think of useful features, I'll throw them in. Some of the current functions will probably become symbols.

If importing `ops`, note that the parsing step will become *marginally* slower for accessing items from the environment. Although the difference
is slight (in the ns for literals, for example), it does exist, thus any operator block that triggers this behavior is placed in this file.

## FFI
lead supports a rudimentary FFI interop with C. Link C files with the provided `ffi/liblead.h`. For example,
```c
// liblinkingtest.so
#include "liblead.h"
#include <stdlib.h>

// If monadic b is NULL
Lead_List do_things(Lead_List* a, Lead_List* b) {
    if (b != NULL) exit(-1);
    Lead_List r = {0};
    r.t = a->t;
    r.c = a->c;
    r.i = calloc(r.c, sizeof(long));
    r.d = a->d;
    r.r = malloc(sizeof(size_t) * r.d);
    memcpy(r.r, a->r);
    if (r.d == 0) return r;

    switch (a->t) {
    CHAR: BOX: BOOLEAN:
        break;
    INTEGER:
        for(int i=0;i<r.c;i++)
            r.i[i] = abs(a->i[i]);
        break;
    FLOAT:
        for(int i=0;i<r.c;i++)
            r.i[i] = abs(*a->i[i] | 0);
        break;
    }
    return r;
}
```
And then in lead
```    
    []extern'liblinkingtest.so'
    test:[:]{do_things:[]link'do_things'}
    test.do_things _65 _4
65 4
```
Additionally, linking to general foreign functions via the C ABI is also supported. For example,
```
    []extern'libc.so'
    printf: 'void' 'char*' []foreign 'printf'
    printf <'Hello, World!'
Hello, World!
```
Currently the linked library must be a direct path to the shared object file, there is no way to provide search paths.

## Quick examples
As I think of them

    -- equiv. to J's dyadic `;`.
    -- First separator between if/else is literal tab, since it is within a group.
    cmb:{{((`X=[?]x):x <x),(`X=[?]y):y)<y}}

    -- comparison
    enc:{{(y):(x,`2|y)v y%2)x}}@1 0&`()
    enc2:()&{{(*/|,y):x)(x,`2|y)v y%2}}@=@1

Outdated since lead's `#:` does this too and is kuch faster: enc is a version of `#:` I implemented in `ayr`. Not only does `enc2` represent `B:` / `ENC` (see above), which is a matrix output of binary representations of
each inputted integer, it is also ~*15x* faster.. thought that was an interesting example to include. Sometimes I forget how useful array languages can be for
certain calculations

    n (],@>@0`#":&:(id#)) A -- lead
    n (],`":#":&:(~:#)) A
    A (],`"\:]:#":i:&#) n  DS. ayr

## Internals
List will be updated as more internals are introduced. These generally are either system functions or modifiable values that alter the behaviour of the interpreter.

|    Name     |     Type     |  Default  |           Usage          |         Flag          | Notes |
|:-----------:|:------------:|:---------:|:------------------------:|:---------------------:|:-----:|
|   `[]IO`    |    \`I inst. | `0`       |Changes indexing behaviour -- why? why not | `-io`|       |
| `[]RANGEI`  |    \`B inst. | `1`       |Swaps 0 and 1-range symbols |  `-0`               |       |
| `[]I`       |  \`C inst.   |  `<stdin>`|Initialized to STDIN      | `-e` evals input      |Not on WASM|
|    `[]BOXC` |  \`C inst.   | `'┌┬┐├┼┤└┴┘│─'`| Characters for box displaying. Can take a scalar char| n/a| |
| `[]STDOUT`  |  Write only  |    n/a    |Directly write value to STDOUT|                   |Not on WASM|
| `[]extern`  |  Function    |    n/a    |Provide external shared object|                   |Requires `ffi` feature|
| `[]link`    |  Function    |    n/a    |Returns function pointer from linked external libs| |Requires `ffi` feature|
| `[]foreign` |  Function    |    n/a    |Returns function pointer from linked external libs| |Requires `ffi` feature|
| `[]time`    |  Function    |    n/a    |  `I []time C` evals lead program `C` `I` times, returns avg.| | |
| `[]import`  |  Function    |    n/a    |Returns map over all global values from provided file| | |

### `[]Fs`
Enabled with the `file` feature. Currently has:
|    Name     |           Usage          |
|:-----------:|:------------------------:|
| `[]Fs.open` | Yields platform-specific file descriptor. Dyadically takes flags (left), in the form of a string or integer, max `0b_1111`. In leading > trailing bits, append \| create \| write \| read |
| `[]Fs.close`| Closes descriptor returned by `[]Fs.open`|
| `[]Fs.seek` | Takes file descriptor, moves cursor in accordance with left arg. `$ = 1` = offset from current position. When the left argument is `$ = 2`, `_1 n` is offset from end, `0 n` is offset from current position, `1 n` is offset from start. |
| `[]Fs.read` | Monadically takes file descriptor *or* literal file path. Dyadically the left argument is the maximum size of the *next* read in bytes, from the current point.|
| `[]Fs.lines`| Reads lines of file descriptor *or* literal file path, returns list of strings. |
| `[]Fs.write`| Takes file descriptor *or* literal file path as left argument, write is any `Type`. |

### `[]Proc`
Currently has:
|    Name      |              Usage          |
|:------------:|:---------------------------:|
| `[]Proc.ARCH`| System architecture |
| `[]Proc.OS`  | Current operating system |
| `[]Proc.VERSION` | Release version or current build hash (if built from source) |
| `[]Proc.NAME` | File name. `cli` if command line, `stdin` if passed to `[]I` via stdin and executed with `-e` |
| `[]Proc.exec`| Runs a command, throws an error if an error code is returned. If `stderr` exists, a boxed list \[`stdout`, `stderr`\] is returned |
