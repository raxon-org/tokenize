//! Running the tokenizer on a thread with a big stack. Extracted from `interp.rs` (`with_big_stack`, `with_stack`,
//! `STACK_SIZE`): the rest of the interpreter is not needed to tokenize.
use crate::expr::guard_stack;

/// Default stack of the tokenizer thread (`-limit.memory=` changes it). Deep nesting (up to the 1024-level expression limit) recurses, and debug builds
/// use far more stack per call than release builds.
pub const STACK_SIZE: usize = if cfg!(debug_assertions) {
    256 * 1024 * 1024
} else {
    32 * 1024 * 1024
};

/// Smallest stack `parse_size` accepts.
pub const MIN_STACK_SIZE: usize = 1024 * 1024;

/// Parses a stack size: bytes (`67108864`) or a number with a suffix `K`, `M`, `G` or `T` (`64M`, `1g`, `2048KB`); at least 1 MB.
pub fn parse_size(s: &str) -> Result<usize, String> {
    let invalid =
        || format!("invalid memory size '{s}' (use bytes or a K, M, G or T suffix, e.g. 64M)");
    let digits = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    let (num, suffix) = s.split_at(digits);
    let unit: u64 = match suffix.to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "k" | "kb" => 1 << 10,
        "m" | "mb" => 1 << 20,
        "g" | "gb" => 1 << 30,
        "t" | "tb" => 1 << 40,
        _ => return Err(invalid()),
    };
    if num.is_empty() {
        return Err(invalid());
    }
    // only digits are left, so the one way to fail is a number that does not fit
    let bytes = num
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(unit))
        .and_then(|b| usize::try_from(b).ok())
        .filter(|&b| b <= isize::MAX as usize)
        .ok_or_else(|| format!("memory size '{s}' is too large"))?;
    if bytes < MIN_STACK_SIZE {
        return Err(format!("memory size '{s}' is too small (minimum 1M)"));
    }
    Ok(bytes)
}

pub(crate) fn with_big_stack<R: Send>(
    f: impl FnOnce() -> Result<R, String> + Send,
) -> Result<R, String> {
    with_stack(STACK_SIZE, f)
}

/// Runs `f` on a thread with a stack of `size` bytes.
pub(crate) fn with_stack<R: Send>(
    size: usize,
    f: impl FnOnce() -> Result<R, String> + Send,
) -> Result<R, String> {
    std::thread::scope(|s| {
        let handle = std::thread::Builder::new()
            .name("raxon-tokenizer".into())
            .stack_size(size)
            .spawn_scoped(s, move || {
                guard_stack(size);
                f()
            })
            .map_err(|e| {
                format!(
                    "cannot start the tokenizer thread ({} MB stack): {e}",
                    size >> 20
                )
            })?;
        match handle.join() {
            Ok(r) => r,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}
