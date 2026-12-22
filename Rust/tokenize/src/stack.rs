//! Running the tokenizer on a thread with a big stack. Extracted from `interp.rs` (`with_big_stack`, `with_stack`,
//! `STACK_SIZE`): the rest of the interpreter is not needed to tokenize.
use crate::expr::guard_stack;

/// Stack of the tokenizer thread. Deep nesting (up to the 1024-level expression limit) recurses, and debug builds
/// use far more stack per call than release builds.
pub const STACK_SIZE: usize = if cfg!(debug_assertions) { 256 * 1024 * 1024 } else { 32 * 1024 * 1024 };

pub(crate) fn with_big_stack<R: Send>(f: impl FnOnce() -> Result<R, String> + Send) -> Result<R, String> {
    with_stack(STACK_SIZE, f)
}

/// Runs `f` on a thread with a stack of `size` bytes.
pub(crate) fn with_stack<R: Send>(size: usize, f: impl FnOnce() -> Result<R, String> + Send) -> Result<R, String> {
    std::thread::scope(|s| {
        let handle = std::thread::Builder::new()
            .name("raxon-tokenizer".into())
            .stack_size(size)
            .spawn_scoped(s, move || { guard_stack(size); f() })
            .map_err(|e| format!("cannot start the tokenizer thread ({} MB stack): {e}", size >> 20))?;
        match handle.join() { Ok(r) => r, Err(panic) => std::panic::resume_unwind(panic) }
    })
}
