pub mod exec;
pub mod internals;
pub mod lex;
pub mod parse;
pub mod scope;

pub mod array;
pub mod utils;

pub mod builtins;

pub mod function;
pub mod types;

#[cfg(feature = "ffi")]
pub mod ffi;

pub mod build {
    /// Version
    pub const VERSION: &str = env!("CARGO_PKG_VERSION");

    /// Hash
    pub const GIT_HASH: Option<&'static str> = option_env!("LEAD_BUILD_HASH");

    // Standard library
    include!(concat!(env!("OUT_DIR"), "/std_imports.rs"));

    // TODO: use this more
    pub(crate) const SIMD_SIZE: usize = if cfg!(target_feature = "avx512f") {
        512
    } else if cfg!(target_feature = "avx") {
        256
    } else {
        16
    };
}
