# src/lib.rs — the library

The crate `raxon_tokenize` can be used as a Rust library as well as through the program. `lib.rs` declares the
modules and re-exports the main functions. It forbids `unsafe` code in the whole crate (`#![forbid(unsafe_code)]`).

## Modules

| Module | Public | Doc |
|---|---|---|
| `expr` | yes | [expr.rs.md](expr.rs.md) |
| `parser` | yes | [parser.rs.md](parser.rs.md) |
| `value` | yes | [value.rs.md](value.rs.md) |
| `stack` | no (internal) | [stack.rs.md](stack.rs.md) |

## Re-exports

| Item | Description |
|---|---|
| `raxon_tokenize::compile(source: &str) -> Result<Value, String>` | Tokenize a source string. |
| `raxon_tokenize::compile_file(path: &str) -> Result<Value, String>` | Read a file and tokenize it. |
| `raxon_tokenize::Value` | The result tree. Call `.to_json(pretty)` to get the JSON text. |

## Using it from another crate

```toml
# Cargo.toml
[dependencies]
raxon_tokenize = { path = "/Application/Rust/tokenize" }
```

```rust
use raxon_tokenize::{compile, compile_file};

fn main() -> Result<(), String> {
    // from a string
    let v = compile("hello {{$name}}\n")?;
    println!("{}", v.to_json(true));        // pretty
    println!("{}", v.to_json(false));       // one line

    // from a file, written to a file
    let v = compile_file("Input/Rax/Example.rax")?;
    std::fs::write("Example.json", v.to_json(true)).map_err(|e| e.to_string())?;

    // reading the result
    let first_tag = v.get_path(&["1", "0", "tag"]).and_then(|t| t.as_str());
    println!("{first_tag:?}");
    Ok(())
}
```

Errors are plain `String`s that already contain the line and column, for example
`empty tag (line 1, column 1)`.
