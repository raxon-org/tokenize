# Rust/data — the `raxon_data` crate

`Data` holds a tree of values and reads or changes it by name, like the PHP `Data` class it was ported from. The
tokenizer doesn't use this crate. Run its tests with `cargo test` in `/Application/Rust/data`.

## Names

`set(name, value)` takes all of these forms, in any combination:

| Name | Means |
|---|---|
| `a.b.c` | The key `c` in `b` in `a`. Missing levels are created. Empty parts are skipped: `a..b` is `a.b`. |
| `a[b][c]` | The same as `a.b.c`. |
| `a[$k]` | The value of `k` in the same data as the key. When `k` isn't set, is null or is empty, the key is `""`, as in PHP. `true` is the key `1` and `false` is `0`, also as in PHP. |
| `a[]` | Append: the highest number among the keys, plus one, or `0` without a number, as in PHP. Named keys don't count, and `01` and `+7` are named keys. `a[b][]` and `a[][x]` work too. |

`get`, `get_mut`, `has`, `delete` and `extract` take only the dotted form.

`set` returns the stored value. It returns `None` and stores nothing when the name is empty (`""`), or when `[]` has no
free index left.

### A dot always separates keys

This also goes for a dot inside brackets or in the value of a variable. With `k` set to `x.y`:

```
set("a[$k]", 1)      →  {"a":{"x":{"y":1}}}
```

This is intended. PHP is different: there `$a[$k] = 1` makes one key, `x.y`.

The same goes for a float: with `k` set to `1.7`, `a[$k]` is `a.1.7`. PHP drops the decimals and uses the key `1`.

### Lists

A list (`Value::Array`) keeps its items at `0`, `1`, `2`, …

- Only a number written the usual way is an index. `01` and `+1` are named keys, as in PHP.
- Setting a named key, or an index past the end, turns the list into an object with the items under `"0"`, `"1"`, ….
- Deleting an item moves the ones after it down: `[1,2,3]` without item 1 is `[1,3]`. PHP would keep the keys 0 and 2.

## Flat keys: `do_not_nest_key`

After `do_not_nest_key(Some(true))`, `set("a.b", 1)` stores one key `a.b` instead of two levels. Reading and deleting
look for the flat key first, and then in nested data that was there already. `delete` removes both. `get("a")`
doesn't collect the keys that start with `a.`.

`patch_nested_key()` returns the data with every value under its flat key. Without the option it does the opposite: keys
that hold a dot become levels. Null and empty lists and objects are left out.

## Command line helpers

`Data::flags` reads `--name=value` arguments and `Data::options` reads `-name=value`. An argument without a name (`--`, `-`,
`--=x`) is skipped.
