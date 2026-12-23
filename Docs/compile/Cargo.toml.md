# Cargo.toml — package and build

```toml
[package]
name = "raxon_compile"
version = "2026.12.10"
edition = "2021"

[lib]                     # the library: src/lib.rs
[[bin]]                   # the program:  src/main.rs → compile

[dependencies]
raxon_data = { path = "../data" }
raxon_tokenize = { path = "../tokenize" }
```

The two dependencies are the other crates of this project, found by their path, so `Rust/data` and `Rust/tokenize` must be
next to `Rust/compile`. Nothing is downloaded.

`Cargo.lock` lists the versions of all three crates. After a new version of one of them, the next build updates it.

## Building

`cargo` is in `~/.cargo/bin`, which isn't on the PATH in this container. Either use the full path, or run
`export PATH="$HOME/.cargo/bin:$PATH"` first.

| Command | Result |
|---|---|
| `cargo build --release` | `target/release/compile`: optimized, 32 MB stack. **Use this one.** |
| `cargo build` | `target/debug/compile`: slower, 256 MB stack. |
| `cargo test` | Builds and runs the [tests](tests.md). |
| `cargo run --release -- page.rax page.html` | Builds and runs in one step. The arguments after `--` go to the program. |
| `cargo install --path .` | Installs `compile` into `~/.cargo/bin`. |

The program doesn't contain the [external functions](functions.md#external-functions): copy the folder `Function` along with it.

### 64-bit ARM (aarch64) Linux

```sh
rustup target add aarch64-unknown-linux-musl     # once
cargo build --release --target aarch64-unknown-linux-musl
```

The result is `target/aarch64-unknown-linux-musl/release/compile`. It works the same as for
[`tokenize`](../tokenize/Cargo.toml.md#64-bit-arm-aarch64-linux): `.cargo/config.toml` selects Rust's own linker, and is only
read when `cargo` runs inside `Rust/compile`.

## Files

```
/Application/Rust/compile/
├── Cargo.toml
├── .cargo/config.toml   linker for the ARM build
├── Function/        external functions      → functions.md
├── src/
│   ├── lib.rs       library entry           → lib.rs.md
│   ├── main.rs      the program             → main.rs.md
│   ├── source.rs    link with the tokenizer → source.rs.md
│   ├── interp.rs    program tree, running   → interp.rs.md
│   ├── search.rs    binary search           → search.rs.md
│   └── json.rs      JSON reader             → json.rs.md
└── tests/                                   → tests.md
```
