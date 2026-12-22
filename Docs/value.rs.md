# src/value.rs — the `Value` type and the JSON writer

The tokenizer builds its result as a tree of `Value`s. `to_json` turns that tree into JSON text.

## `enum Value`

| Variant | Holds | JSON |
|---|---|---|
| `Null` | — | `null` |
| `Bool(bool)` | `true` / `false` | `true` / `false` |
| `Int(i64)` | 64-bit integer | `42` |
| `Float(f64)` | 64-bit float | `2.5`, `1.0`, `1e300`; NaN and infinity become `null` |
| `String(Arc<String>)` | text | `"…"` (escaped) |
| `Array(Arc<Vec<Value>>)` | list | `[ … ]` |
| `Object(Arc<Vec<(String, Value)>>)` | key/value pairs **in insertion order** | `{ … }` |

Arrays and objects are shared with `Arc`, so cloning a value is cheap: it only bumps a reference count.
Objects keep their keys in the order they were added. That's why the JSON keys always come out in the same order.

## Methods

| Method | Line | Description |
|---|---|---|
| `Value::array(items)` | 23 | An array from a `Vec<Value>`. |
| `Value::object_from(pairs)` | 28 | An object from `(String, Value)` pairs, in order. |
| `as_str()` | 32 | `Some(&str)` for a string, otherwise `None`. |
| `as_i64()` | 36 | `Some(i64)` for an int. |
| `as_bool()` | 40 | `Some(bool)` for a boolean. |
| `entries()` | 45 | Key/value pairs of an object, or index/value pairs of an array. |
| `get_path(&["1", "0", "tag"])` | 53 | Walks into objects (by key) and arrays (by index). `None` if the path isn't there. |
| `to_json(pretty: bool) -> String` | 68 | Writes JSON. `true`: 4-space indentation and `": "`. `false`: one line, no spaces. |

## The JSON writer

- Pretty output uses 4 spaces per level, `"key": value`, empty arrays as `[]` and empty objects as `{}`. It is
  close to, but not the same as, PHP's `JSON_PRETTY_PRINT`: PHP writes `/` as `\/` and non-ASCII characters as `\u`
  escapes, and this writer doesn't. (The reference `Input/Json/Example.json`, no longer in the project, used 2 spaces
  and `\/`; it read back to the same data, apart from one array `string` that was garbled in the reference.)
- In strings, `"` `\` newline, carriage return and tab are written as `\"` `\\` `\n` `\r` `\t`. Other control
  characters (below U+0020) are written as `\u00XX`. Everything else, including non-ASCII text such as `é` or
  emoji, is written as is (UTF-8), not as `\u` escapes.
- A float keeps a decimal point (`1.0`, not `1`) so it reads back as a float.
- The writer uses its own stack instead of recursion, so a very deeply nested value can't overflow the stack.

## Other traits

| Trait | Description |
|---|---|
| `Clone`, `Debug` | Derived. |
| `PartialEq` | Compares structure. Object keys must be in the same order. `NaN != NaN`. No recursion. |
| `Drop` | Takes nested values apart one level at a time, so dropping a deeply nested value can't overflow the stack. |
| `From<&str>`, `From<String>`, `From<i64>`, `From<i32>`, `From<f64>`, `From<bool>` | `Value::from(x)` or `x.into()`. |

## Difference from the original

The original `raxon_data::Value` (`Rust/data/src/value.rs`) also has `set_path`, `get_path_mut`,
`delete_path`, `is_scalar`, `is_null`, `object()` and `to_json_max`. The interpreter needs those; the tokenizer
doesn't, so they were left out. The JSON output is the same.
