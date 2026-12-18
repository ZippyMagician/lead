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

// Version
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

// Standard library
include!(concat!(env!("OUT_DIR"), "/std_imports.rs"));
