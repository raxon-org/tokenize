# Cargo.toml — package and build

```toml
[package]
name = "raxon_tokenize"
version = "2026.12.10"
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

### 64-bit ARM (aarch64) Linux

```sh
rustup target add aarch64-unknown-linux-musl     # once
cargo build --release --target aarch64-unknown-linux-musl
```

The result is `target/aarch64-unknown-linux-musl/release/tokenize`. It can be built on an x86_64 machine without an ARM
compiler: `.cargo/config.toml` selects Rust's own linker. The program is static, so it needs no glibc and runs on
any 64-bit ARM Linux. The config is only read when `cargo` runs inside `Rust/tokenize`.

To run it on an x86_64 machine, use an emulator (`qemu-aarch64` from Debian's `qemu-user` package):
`qemu-aarch64 target/aarch64-unknown-linux-musl/release/tokenize Input.rax`.

## Files

```
/Application/Rust/tokenize/
├── Cargo.toml
├── .cargo/config.toml   linker for the ARM build
├── src/
│   ├── lib.rs       library entry           → lib.rs.md
│   ├── main.rs      the program             → main.rs.md
│   ├── parser.rs    text and tags           → parser.rs.md
│   ├── expr.rs      expression tokens       → expr.rs.md
│   ├── value.rs     Value and JSON writer   → value.rs.md
│   └── stack.rs     big-stack thread        → stack.rs.md
└── tests/                                   → tests.md
```
