# src/stack.rs — running on a big stack

The tokenizer is recursive: each nested method call or array is one more level. On the normal main thread
(often 8 MB of stack, less on some systems), deep nesting could crash the program with a stack overflow.
`stack.rs` runs the whole tokenizer on its own thread, with a stack big enough for the 1024-level
[nesting limit](expr.rs.md#nesting-limit-and-stack-guard).

This module is internal: it isn't part of the public library.

## Items

| Item | Line | Description |
|---|---|---|
| `STACK_SIZE` | 7 | The thread's stack: **32 MB** in release builds, **256 MB** in debug builds (a debug build uses much more stack per call). Only the part actually used costs memory. |
| `with_big_stack(f)` | 9 | Runs `f` with `STACK_SIZE`. Used by [`compile`](parser.rs.md). |
| `with_stack(size, f)` | 14 | Starts a thread named `raxon-tokenizer` with a `size`-byte stack. It calls [`guard_stack`](expr.rs.md#nesting-limit-and-stack-guard) first, then `f`, and waits for the result. A panic inside is passed on to the caller. |

## Errors

| Message | Cause |
|---|---|
| `cannot start the tokenizer thread (<N> MB stack): <system error>` | The system refused to create the thread, for example because there wasn't enough memory. |

## Why both a depth limit and a stack guard

- The **depth limit** (1024) gives a clear message for nesting that is simply too deep.
- The **stack guard** is a safety net in case the stack is too small for the limit (for example, if `STACK_SIZE`
  were lowered). It gives an error instead of a crash.

With the default sizes the depth limit is always reached first. That is tested with 1100 and 5000 levels in
[tests](tests.md).
