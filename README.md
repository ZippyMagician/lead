# lead
Redesign + rewrite of `ayr`, a toy array language intended for code golfing. The rewrite takes a more general purpose approach, although most of the symbols will be lifted from the previous version.

See [the specs](./specs/README.md) for a more detailed guide on the language.

## Installation
Run
```sh
cargo install lead-cli
```
to directly install from <https://crates.io>. Alternatively, building from source is naturally available.

## Building
Clone the repository to a local location. Run
```sh
cargo install --path lead-cli
```
Use
```
cargo install --path lead-cli --features ffi
```
to compile with the supporting FFI linking internals `[]extern`, `[]link`, and `[]foreign`.

In order to drop the syntax highlighting/readline support in the CLI, use
```
cargo install --path lead-cli --no-default-features
```
For a full list of features, see the specs, linked above, or check the `lead-cli` crate's [Cargo.toml](./lead-cli/Cargo.toml).

For building the web assembly target, ensure you have `wasm-bindgen` installed and accessible on the path. Use
```
RUSTFLAGS='--cfg=getrandom_backend="wasm_js"' cargo build --package lead-wasm --target=wasm32-unknown-unknown --profile release-wasm
wasm-bindgen --out-dir ./docs/pkg ./target/wasm32-unknown-unknown/release-wasm/lead_wasm.wasm --target web
```
to build the files into the `./docs` directory.

Building is kinda slow, especially following the change to `Array<T: Scalar>` from general `List`.. probably from all the macro and generic spam + aggressive inlining.
## Performance
Unlike the original Javascript (and then Typescript) implementations, this rewrite is far more reasonable in terms of performance. It's still not bleeding edge,
and the interpreter is single-threaded, but it is mostly on the higher end of what you'd expect.. at least usually.
## Syntax
The core syntax is still the same as `ayr`, so it is very reminiscent of J or K (at least in terms of being ascii). However, there are some differences:
- Literals can have unicode names
- Blocks have `xx` and `yy` for function arguments, and can recurse with `v`
- Basic assignment destructuring exists
- Maps exist
- etc.
```
fib: {{ > (+/,>)".y ] 1 }}
gcd:{{
    (*/0=y): +x
    y v y|x
}}
mkC2: (,=) #`&:,: 2_ $ ,\@~/&$

_filter: {{ y # yy" y }}
(10>:) _filter 7 + ~5

map: [:] { first: 1; second: 2 }
map.second
```

## TODO
- [x] Non-instant groups (mainly trains)
- [x] Operators
- [x] Proper `@` rank support
- [x] Recursive blocks via `v`
- [x] Port symbols + operators from typescript impl
- [ ] Port symbols + operators from original impl
    - Need to look at `/:`, `\\:`, `;.`, `@.`, `[.`, `].`, `?.`, `?:`, `{:`, `{.`, `}:` mainly
- [x] Support maps in some functions
- [x] Maps
- [ ] Support variadic accessors?
- [x] Accessors
- [x] FFI to general C ABI
- [ ] More internal capabilities
    - [x] Filesystem
    - [x] Some control over indexing/ranges
    - [x] FFI
    - [ ] Audio?
    - etc.

## Dependencies
To keep track
#### `lead`
- `ordered_float`: provides a wrapped type for proper ordering, so I don't have to do it myself (:p)
- `rustc_hash`: provides `FxHashBuilder` for maps, which is more performant, albeit not cryptographically secure. Only used for the environment literals.
- `smallvec`: rank located on the stack for 1-2 dimensional arrays, which is pretty standard
- `typed-arena`: nice simple arena allocator that the `Heap` type wraps for collecting + freeing boxes
- `rand`: `std::random` is nightly
#### `lead-cli`
- `mimalloc`: faster allocation algorithm then the default
- `rustyline`: provides a wrapper around readline features
