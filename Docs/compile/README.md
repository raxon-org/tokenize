# compile — documentation

`compile` turns a Raxon `.rax` template into its output: it compiles the template **and runs it**. It is the `-compile`
mode of the original `raxon_rax` as a program of its own. To get the JSON tokens instead, use
[`tokenize`](../tokenize/README.md).

Source: `/Application/Rust/compile`

## Quick start

```sh
cd /Application/Rust/compile
~/.cargo/bin/cargo build --release

./target/release/compile page.rax                                    # the output on stdout
./target/release/compile page.rax page.html                          # the output into a file
./target/release/compile page.rax -data=config.json -set=name=Ada    # with configuration and a variable
```

All commands and options are described in [main.rs.md](main.rs.md), and what a template can do in
[template.md](template.md).

## How it works

```
 page.rax ──► main.rs ──► source.rs ───────► interp.rs ─────────► interp.rs ──► page.html
              (command    raxon_tokenize     build                run
               line)      source → tokens    tokens → program     program → text
                                             tree of nodes and      │
                                             expressions            ├── search.rs: binary search
                                                                    └── Function/*.rax: functions in files
 page.json ─► main.rs ──► json.rs ─────────► (the same)
```

1. **main.rs** reads the command line, then makes a new `Interpreter` for each input.
2. **source.rs** lets the crate `raxon_tokenize` split the template into tokens, and turns them into values of the crate
   `raxon_data`. A `.json` file made by `tokenize` is read by **json.rs** instead, and gives the same values.
3. **interp.rs** first builds a program tree: blocks such as `if` and `foreach` with their contents, and expressions in
   order of precedence. A block that isn't closed is an error here, before anything runs.
4. **interp.rs** then runs the tree and collects the text. A function that isn't built in is loaded from its own `.rax`
   file when it is first called.

All of this runs on a thread with a large stack and with limits, so a template that nests too deep or never ends gives an
error instead of a crash.

## Documentation per file

| File | Doc | What it is |
|---|---|---|
| `src/main.rs` | [main.rs.md](main.rs.md) | The `compile` program: **all commands, options, exit codes and errors** |
| `src/lib.rs` | [lib.rs.md](lib.rs.md) | The library entry point: what you can use from Rust |
| `src/source.rs` | [source.rs.md](source.rs.md) | The link with the tokenizer |
| `src/interp.rs` | [interp.rs.md](interp.rs.md) | The program tree, running it, the limits and the errors |
| `src/search.rs` | [search.rs.md](search.rs.md) | Binary search in a sorted list |
| `src/json.rs` | [json.rs.md](json.rs.md) | The JSON reader |
| `Function/` | [functions.md](functions.md) | **All functions**: built in, external, and how to write your own |
| `tests/` | [tests.md](tests.md) | The test suite and how to run it |
| `Cargo.toml` | [Cargo.toml.md](Cargo.toml.md) | Package, build targets, building |
| — | [template.md](template.md) | **Full reference of the template language** |

## Where it came from

| New file | Original | Changes |
|---|---|---|
| `src/interp.rs` | `Input/Rust/rax/src/interp.rs` | the differences below |
| `src/search.rs` | `Input/Rust/rax/src/search.rs` | none in behavior |
| `src/json.rs` | `Input/Rust/rax/src/json.rs` | uses the stack guard of `raxon_tokenize` |
| `src/main.rs` | `Input/Rust/rax/src/main.rs` | only the half that runs templates |
| `src/source.rs` | — | new: replaces the original's own copy of the tokenizer |

## Differences from the original

New:

- Items in [brackets](template.md#items-in-brackets): `$a[$k]`, `$a[$k]['x'] = 1` and `$a['x'][] = 1`. The original only had `$a.x`
  and `$a[] = 1`.
- [Modifiers](template.md#modifiers): `$a|>name:1`.
- [Code blocks](template.md#code-blocks): `{{code}} … {{/code}}` with statements as in PHP, such as `echo`, `print` and `switch`.
- [`break 2` and `continue 2`](template.md#choices-and-loops), and higher numbers, with a [warning](main.rs.md#warnings) for `continue` in a `switch`.
- The operators `&` `|` `^` `<<` `>>` `~`, with `&=` `|=` `^=` `<<=` `>>=`, and `<>`.
- What the newer tokenizer can do, such as comments in tags: see
  [its list](../tokenize/README.md#bug-fixes-compared-to-the-original).
- [Argument types](functions.md#argument-types): `function(string $a, ?int $b = null): string { … }`.

Changed:

- `$a ??= f()` doesn't call `f` when `$a` has a value, as in PHP.
- A [function file](functions.md#writing-your-own) is code without tags: `{{function($a)}} … {{/function}}` becomes `function($a): string { … }`. The
  [return type](functions.md#return-types) is required.
- `trim` is an [external function](functions.md#external-functions) instead of a built-in one.
- `1e400` is an error instead of infinity, and an unclosed `(` is found before anything runs.
- The words `-compile`, `run` and `-tokenize` are gone from the command line.
- Without an input the exit code is 2 instead of 1.
- A line with only a [comment](template.md#printing) is removed, like a line with only an assignment.
- `{{return($a)}}`, without a space, works.
- The key of `foreach` is an int when it is a whole number, also in an array with other keys: it was a text, so `$k + 1` gave `51`.
- A second function in a function file is an error; it was ignored.

## Known differences from PHP

- `+` joins when one side is a text: `'5' + 1` is `51`, where PHP gives 6. Text that is no number is an error in other
  arithmetic.
- Booleans print as `true` and `false`. PHP prints `1` and nothing.
- `(int) 'abc'` is an error. PHP gives 0.
- A dot in a key separates two keys, see [`data`](../tokenize/data.md#a-dot-always-separates-keys).
- A float outside the 64-bit range becomes the nearest integer for `%`, `&`, `<<` and so on. PHP wraps it around.
- `?->`, `...`, `and`, `or`, `xor` and `instanceof` are not supported and give an error.
