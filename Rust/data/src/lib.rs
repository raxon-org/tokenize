//! Rust port of `Input/Php/Data.php` (Raxon Data), dependency free.
#![forbid(unsafe_code)] // no unsafe Rust in this crate; the compiler rejects any that is added
pub mod data;
pub mod value;

pub use data::Data;
pub use value::Value;
