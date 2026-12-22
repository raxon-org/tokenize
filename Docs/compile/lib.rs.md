# src/lib.rs — the library

The crate `raxon_compile` can be used as a Rust library as well as through the program. `lib.rs` declares the modules and
re-exports the main items. It forbids `unsafe` code in the whole crate (`#![forbid(unsafe_code)]`).

## Modules

| Module | Public | Doc |
|---|---|---|
| `interp` | yes | [interp.rs.md](interp.rs.md) |
| `json` | yes | [json.rs.md](json.rs.md) |
| `search` | yes | [search.rs.md](search.rs.md) |
| `source` | yes | [source.rs.md](source.rs.md) |

## Re-exports

| Item | Description |
|---|---|
| `raxon_compile::Interpreter` | Runs templates. See [its methods and fields](interp.rs.md#struct-interpreter). |
| `raxon_compile::compile(source: &str) -> Result<Value, String>` | Only tokenizes: the structure `Interpreter::run_value` takes. |
| `raxon_compile::Value` | The value type, from the crate `raxon_data`. |

## Using it from another crate

```toml
# Cargo.toml
[dependencies]
raxon_compile = { path = "/Application/Rust/compile" }
```

```rust
use raxon_compile::{json, Interpreter};

fn main() -> Result<(), String> {
    let mut i = Interpreter::new();
    i.function_dirs.push("/Application/Rust/compile/Function".into());
    i.config.merge(json::parse(r#"{"site": {"name": "Raxon"}}"#)?);
    i.set("user.name", "Ada");

    // from a string
    let out = i.run_source("Hello {{$user.name|>upper}}, welcome to {{config('site.name')}}")?;
    println!("{out}"); // Hello ADA, welcome to Raxon

    // from a file; variables stay from one run to the next
    let page = i.run_file("page.rax")?;
    println!("{page}");
    Ok(())
}
```

Errors are plain `String`s that already contain the line, for example `division by zero (line 2)`.
