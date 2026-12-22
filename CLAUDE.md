# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

`tokenize` compiles Raxon `.rax` templates (text with `{{ … }}` tags) to a JSON token structure. It was extracted from the
`raxon_rax` compiler and never executes anything: the interpreter that consumes the JSON is not in this repository. A
change to the JSON shape therefore affects a program you can't test here.

Two independent crates, with no workspace and no dependencies:

- `Rust/tokenize`: the program `tokenize` and the library `raxon_tokenize`.
- `Rust/data`: the library `raxon_data`, a port of Raxon's PHP `Data` class (dotted and bracket paths into a dynamic value).
  The tokenizer does not use it; `tokenize/src/value.rs` is a cut-down copy of `data/src/value.rs`, so a fix in one may
  be needed in the other.

## Commands

`cargo` is not on the PATH in the container. Run it from inside the crate folder; there is no root `Cargo.toml`.

```sh
export PATH="$HOME/.cargo/bin:$PATH"
cd Rust/tokenize                      # or Rust/data

cargo build --release --offline       # target/release/tokenize
cargo test --offline                  # all tests; also run with --release, as the default stack size differs
cargo test --offline modifiers_are    # tests whose name contains this
cargo clippy --offline
cargo fmt                             # moves lines: update the line numbers in Docs/ afterwards

./target/release/tokenize ../../Input/Rax/Example.rax -compact    # JSON on stdout

# static 64-bit ARM build; .cargo/config.toml (only read inside Rust/tokenize) sets the linker
rustup target add aarch64-unknown-linux-musl
cargo build --release --offline --target aarch64-unknown-linux-musl
```

## Architecture of the tokenizer

`main.rs` (command line) → `parser.rs` → `expr.rs` → `value.rs` (JSON writer), run on the thread made by `stack.rs`.

- **`parser.rs`** splits the source into text and tag nodes, keyed by line number. `parse_tag` tries the kinds in a fixed
  order: marker (`{{/if}}`), method (the whole tag is one call), variable (`$name[index]… operator value`), and
  otherwise expression. A tag that doesn't fit a kind exactly falls through to expression without an error.
- **`expr.rs`** turns tag contents into a mostly flat token list: grouping parentheses are plain symbols. Only arrays, method
  arguments and modifier (`|>name:arg`) arguments nest, by calling `tokenize` again through `value_of`.
- **Nesting is guarded twice**: a per-thread depth limit (`-limit.nesting=`, default 1024) and a stack guard
  (`-limit.memory=`). New recursion must go through `tokenize`/`Nest`; elsewhere the code uses loops or explicit stacks
  (such as `to_json` and `Drop` for `Value`) so that hostile input gives an error, not a crash.
- **`main.rs`** compiles every input before it writes anything, so an error leaves no partial output.

PHP is the reference for semantics (escapes, number formats, octal, append indexes, trailing commas). Malformed input
should be an error with a position, not a silent guess.

## Tests

`tests/Example.json` is the tokenizer's own earlier output for `tests/Example.rax`: it catches changes, but doesn't prove
the output right. The CLI tests run the built program. After changing the tokenizer, also compare its output for
`Input/Rax/*.rax` before and after; only the intended files should differ.

## Docs

`Docs/` describes the tokenizer file by file and is kept in sync with the code: `json-format.md` is the reference for the
output, `main.rs.md` for options and errors, `tests.md` lists every test. The function tables contain **line numbers**, which
need updating when code moves. `data.md` covers the `raxon_data` crate. `Docs/README.md` lists every intended difference from the original `raxon_rax`.

## Repository notes

- `Input/`, `Release/` and `target/` are git-ignored. `Input/Rax` holds sample templates; tests must not depend on it.
- `Release/` holds hand-copied builds for GitHub releases and doesn't update itself.
- The version is in both `Cargo.toml` files, both `Cargo.lock` files and `Docs/Cargo.toml.md`. Raise it before creating the tag.
