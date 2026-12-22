//! Compiles and runs Raxon `.rax` templates: the `-compile` half of `raxon_rax`. The tokenizer is the crate
//! `raxon_tokenize`; this crate turns its tokens into a program tree and executes it, with user functions loaded from
//! separate `.rax` files.
#![forbid(unsafe_code)] // no unsafe Rust in this crate; the compiler rejects any that is added
pub mod interp;
pub mod json;
pub mod search;
pub mod source;

pub use interp::Interpreter;
pub use raxon_data::Value;
pub use source::compile;
