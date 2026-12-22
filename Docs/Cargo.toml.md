# Cargo.toml — package and build

```toml
[package]
name = "raxon_tokenize"
version = "0.1.0"
edition = "2021"

[lib]                     # the library: src/lib.rs
[[bin]]                   # the program:  src/main.rs → tokenize
[dependencies]            # none
```

There are no dependencies: only the Rust standard library is used.

## Building

`cargo` is in `~/.cargo/bin`, which isn't on the PATH in this container. Either use the full path, or run
`export PATH="$HOME/.cargo/bin:$PATH"` first.

| Command | Result |
|---|---|
| `cargo build --release` | `target/release/tokenize`: optimized, 32 MB tokenizer stack. **Use this one.** |
| `cargo build` | `target/debug/tokenize`: slower, 256 MB tokenizer stack. |
| `cargo test` | Builds and runs the [tests](tests.md). |
| `cargo run --release -- Input.rax Output.json` | Builds and runs in one step. The arguments after `--` go to the program. |
| `cargo install --path .` | Installs `tokenize` into `~/.cargo/bin`. |

## Files

```
/Application/Rust/tokenize/
├── Cargo.toml
├── src/
│   ├── lib.rs       library entry           → lib.rs.md
│   ├── main.rs      the program             → main.rs.md
│   ├── parser.rs    text and tags           → parser.rs.md
│   ├── expr.rs      expression tokens       → expr.rs.md
│   ├── value.rs     Value and JSON writer   → value.rs.md
│   └── stack.rs     big-stack thread        → stack.rs.md
└── tests/                                   → tests.md
```
