//! Tokenizer for Raxon `.rax` source files, extracted from the `raxon_rax` compiler (Input/Rust/rax).
//! Turns a `.rax` source into the JSON structure of `Input/Json/Example.json`: keyed by line number,
//! each line holding its text and `{{ }}` tag nodes. It does not execute anything.
#![forbid(unsafe_code)] // no unsafe Rust in this crate; the compiler rejects any that is added
mod code;
pub mod expr;
pub mod parser;
mod stack;
pub mod value;

pub use parser::{compile, compile_file, compile_file_with, Options};
pub use stack::{parse_size, MIN_STACK_SIZE, STACK_SIZE};
pub use value::Value;
