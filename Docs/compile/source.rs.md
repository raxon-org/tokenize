# src/source.rs — the link with the tokenizer

The template is split into tokens by the crate `raxon_tokenize`. That crate has a small [`Value`](../tokenize/value.rs.md) type of
its own; the interpreter works with the larger one of `raxon_data`. This file calls the tokenizer and converts its result,
which is then the same as when a compiled `.json` file is read.

## Functions in this file

| Function | Line | What it does |
|---|---|---|
| `compile(source)` | 7 | Tokenizes on a thread of its own with a large stack. For use from Rust. |
| `compile_here(source)` | 12 | *(crate-internal)* Tokenizes on the current thread, with the limits of the run. |
| `compile_function_here(source)` | 17 | *(crate-internal)* `compile_here` for a function file, which is code without tags. |
| `value(token)` | 21 | Converts one value and everything in it. Checks the stack guard at every level. |
| `rename_limits(error)` | 39 | *(crate-internal)* The tokenizer's errors name its own options. This replaces them by the names used here. |

| In the tokenizer's error | Becomes |
|---|---|
| `(raise it with -limit.nesting=)` | `(raise limit.expression.depth)` |
| `(raise it with -limit.memory=, e.g. -limit.memory=64M)` | `(raise limit.stack.size)` |

The first is a [setting in the data file](main.rs.md#limits-in-the-data-file); the second is also the option `-limit.stack.size=`.
