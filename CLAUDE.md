# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

`tokenize` compiles Raxon `.rax` templates (text with `{{ … }}` tags) to a JSON token structure. It was extracted from the
`raxon_rax` compiler and never executes anything. `compile` runs templates: it is the interpreter of `raxon_rax` on top of
the tokenizer. Other programs may read the JSON too, so a change to its shape can affect a program you can't test here.

Three crates, with no workspace and no external dependencies:

- `Rust/tokenize`: the program `tokenize` and the library `raxon_tokenize`.
- `Rust/data`: the library `raxon_data`, a port of Raxon's PHP `Data` class (dotted and bracket paths into a dynamic value).
  The tokenizer does not use it; `tokenize/src/value.rs` is a cut-down copy of `data/src/value.rs`, so a fix in one may
  be needed in the other.
- `Rust/compile`: the program `compile` and the library `raxon_compile`. It depends on both other crates by path, so run its
  tests too after changing either.

## Commands

`cargo` is not on the PATH in the container. Run it from inside the crate folder; there is no root `Cargo.toml`.

```sh
export PATH="$HOME/.cargo/bin:$PATH"
cd Rust/tokenize                      # or Rust/data, Rust/compile

cargo build --release --offline       # target/release/tokenize
cargo test --offline                  # all tests; also run with --release, as the default stack size differs
cargo test --offline modifiers_are    # tests whose name contains this
cargo clippy --offline
cargo fmt                             # moves lines: update the line numbers in Docs/ afterwards

./target/release/tokenize ../../Input/Rax/Example.rax -compact    # JSON on stdout

# static 64-bit ARM build; .cargo/config.toml (in Rust/tokenize and Rust/compile) sets the linker
rustup target add aarch64-unknown-linux-musl
cargo build --release --offline --target aarch64-unknown-linux-musl
```

## Architecture of the tokenizer

`main.rs` (command line) → `parser.rs` → `expr.rs` → `value.rs` (JSON writer), run on the thread made by `stack.rs`.

- **`parser.rs`** splits the source into text and tag nodes, keyed by line number. `parse_tag` tries the kinds in a fixed
  order: marker (`{{/if}}`), method (the whole tag is one call), variable (`$name[index]… operator value`), and
  otherwise expression. A tag that doesn't fit a kind exactly falls through to expression without an error.
- **`code.rs`** reads `{{code}} … {{/code}}`: PHP-like statements, each made into the node of the tag that does the same, with `is_code`.
  In such a node `interp.rs` only lets `echo` and `print` print. A function file (in a folder `Function`, or in one given with
  `-functions=`) is code from start to end: tags in it, also `{{code}}`, are an error.
- **`expr.rs`** turns tag contents into a mostly flat token list: grouping parentheses are plain symbols. Only arrays, method
  arguments and modifier (`|>name:arg`) arguments nest, by calling `tokenize` again through `value_of`.
- **Nesting is guarded twice**: a per-thread depth limit (`-limit.nesting=`, default 1024) and a stack guard
  (`-limit.memory=`). New recursion must go through `tokenize`/`Nest`; elsewhere the code uses loops or explicit stacks
  (such as `to_json` and `Drop` for `Value`) so that hostile input gives an error, not a crash.
- **`main.rs`** compiles every input before it writes anything, so an error leaves no partial output.

PHP is the reference for semantics (escapes, number formats, octal, append indexes, trailing commas). Malformed input
should be an error with a position, not a silent guess.

## Architecture of `compile`

`main.rs` (options) → `source.rs` (calls the tokenizer, converts its `Value` to that of `raxon_data`) → `interp.rs`, which
builds expression trees and a program tree from the tokens and runs them. A new token or operator in the tokenizer also needs
support in `interp.rs`; what it doesn't know must be an error. It shares the tokenizer's depth limit and stack guard.

## Tests

`tests/Example.json` is the tokenizer's own earlier output for `tests/Example.rax`: it catches changes, but doesn't prove
the output right. The CLI tests run the built program. After changing the tokenizer, also compare its output for
`Input/Rax/*.rax` before and after; only the intended files should differ.

## Docs

`Docs/tokenize/` and `Docs/compile/` describe the crates file by file and are kept in sync with the code. In both, `tests.md`
covers the tests and `main.rs.md` the options and errors. In `Docs/tokenize/`, `json-format.md` is the reference for the
output. The function tables contain **line numbers**, which
need updating when code moves. `data.md` covers the `raxon_data` crate. In `Docs/compile/`,
`template.md` is the reference for the language, `functions.md` lists the functions, and `README.md` the differences from the original.
`Docs/tokenize/README.md` lists every intended difference from the original `raxon_rax`.

## Repository notes

- `Input/`, `Release/` and `target/` are git-ignored. `Input/Rax` holds sample templates; tests must not depend on it.
- `Release/` holds hand-copied builds for GitHub releases and doesn't update itself.
- The version is in the three `Cargo.toml` files, the three `Cargo.lock` files (`compile` lists all three crates) and `Cargo.toml.md` in both docs folders. Raise it before creating the tag.
