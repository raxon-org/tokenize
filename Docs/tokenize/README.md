# tokenize — documentation

`tokenize` turns a Raxon `.rax` source file into a JSON file. It is the tokenize part of the
`raxon_rax` compiler taken out on its own: it reads and tokenizes, and never executes anything.

Source: `/Application/Rust/tokenize`

To run a template instead, use the program `compile`: see [its documentation](../compile/README.md).

## Quick start

```sh
cd /Application/Rust/tokenize
~/.cargo/bin/cargo build --release

./target/release/tokenize Input.rax Output.json      # pretty JSON into a file
./target/release/tokenize Input.rax -compact        # one line of JSON on stdout
```

All commands and options are described in [main.rs.md](main.rs.md).

## How it works

```
 input.rax ──► main.rs ──► parser.rs ──────────────► expr.rs ────────► value.rs ──► output.json
               (command    compile_file / compile    tokenize          Value::to_json
                line)      splits text and {{tags}}  (tag contents     (writes JSON)
                           and sorts each tag:       → tokens)
                           marker / method /
                           variable / expression
                               │
                               └── stack.rs: runs on a thread with a big stack
```

1. **main.rs** reads the command line, then calls `compile_file` for each input.
2. **parser.rs** walks the source one character at a time. Plain text becomes *text nodes*. Each `{{ … }}` becomes a
   *tag node*, sorted into one of four kinds: marker, method, variable or expression.
3. **expr.rs** splits the inside of a tag into tokens: strings, numbers, booleans, null, variables, method calls,
   arrays and symbols.
4. **value.rs** holds the result as a `Value` tree and writes it as JSON.
5. **stack.rs** runs all of this on a thread with a large stack, so deeply nested input gives an error instead of
   a crash.

## Documentation per file

| File | Doc | What it is |
|---|---|---|
| `src/main.rs` | [main.rs.md](main.rs.md) | The `tokenize` program: **all commands, options, exit codes and errors** |
| `src/lib.rs` | [lib.rs.md](lib.rs.md) | The library entry point: what you can use from Rust |
| `src/parser.rs` | [parser.rs.md](parser.rs.md) | Source → lines of text and tag nodes; how a tag's kind is chosen |
| `src/code.rs` | [code.rs.md](code.rs.md) | The statements in `{{code}} … {{/code}}` |
| `src/expr.rs` | [expr.rs.md](expr.rs.md) | The expression tokenizer: all token types, symbols, string escapes, nesting limit |
| `src/value.rs` | [value.rs.md](value.rs.md) | The `Value` type and the JSON writer |
| `src/stack.rs` | [stack.rs.md](stack.rs.md) | The big-stack thread the tokenizer runs on |
| `tests/` | [tests.md](tests.md) | The test suite and how to run it |
| `Cargo.toml` | [Cargo.toml.md](Cargo.toml.md) | Package, build targets, building |
| — | [json-format.md](json-format.md) | **Full reference of the JSON output** |
| `Rust/data` | [data.md](data.md) | The separate `raxon_data` crate: how paths to values work. The tokenizer doesn't use it. |

## Where it came from

The `Input/Rust/rax` sources are no longer in the project; those paths show where the code came from. The `raxon_data`
crate is now in `Rust/data` (it was `Input/Rust/data`).

| New file | Original | Changes |
|---|---|---|
| `src/parser.rs` | `Input/Rust/rax/src/parser.rs` | import paths, and the bug fixes below |
| `src/expr.rs` | `Input/Rust/rax/src/expr.rs` | import path, and the bug fixes below |
| `src/code.rs` | — | new: [code blocks](code.rs.md) |
| `src/value.rs` | `Rust/data/src/value.rs` | cut down to building values, reading them, and `to_json` |
| `src/stack.rs` | `with_big_stack` / `with_stack` / `STACK_SIZE` from `Input/Rust/rax/src/interp.rs` | thread renamed `raxon-tokenizer` |
| `src/main.rs` | the `-tokenize` half of `Input/Rust/rax/src/main.rs` | `run` / `-compile` and their options removed; the `-tokenize` option removed (the program is called `tokenize`) |
| `tests/common/json.rs` | `Input/Rust/rax/src/json.rs` | used by the tests only |

The program is `tokenize`; the library crate is `raxon_tokenize`.

## Bug fixes compared to the original

The tokenizer fixes these bugs of `raxon_rax -tokenize`. It also adds five
things, listed below the table. For all other input the JSON is byte-for-byte the same as the original's.

| # | Input | Original `raxon_rax` | Now | Where |
|---|---|---|---|---|
| 1 | `{{1e400}}` (a number beyond the float range) | `"value": null`: the number was lost without an error | error `number too large: '1e400' …` | [expr.rs](expr.rs.md#number-int--float) |
| 2 | a file that starts with a UTF-8 byte order mark (from some Windows editors) | the mark became text, and columns on line 1 were off by one | the mark is skipped | [parser.rs](parser.rs.md#how-the-source-is-read) |
| 3 | `{{total-1}}` | a **marker** named `total-1` | an expression: `total` `-` `1`. `{{my-block}}` is still a marker | [parser.rs](parser.rs.md#1-marker-name-or-name) |
| 4 | `{{f(1,,2)}}`, `{{f(,1)}}` | the empty argument was silently dropped | error `empty argument in f(...)`. One trailing comma `f(1,)` is allowed, as in PHP | [expr.rs](expr.rs.md#main-functions) |
| 5 | `{{$a = }}` | silently became an expression | error `missing value after '='` | [parser.rs](parser.rs.md#3-variable-castnameindex-operator-value) |
| 6 | `{{(1)$a}}` | a cast named `"1"` | error `invalid cast '(1)' …` | [parser.rs](parser.rs.md#3-variable-castnameindex-operator-value) |
| 7 | `{{a. 1}}` | the word `a.`, the dot included | the word `a`, the symbol `.`, then `1`, the same rule as for variable names | [expr.rs](expr.rs.md#bare-word) |
| 8 | Windows line endings (`\r\n`) | the `\r` counted in `length` and the columns | not counted, like the `\n`. The text still contains `\r\n` | [json-format.md](json-format.md#multi-line-ends-with-n) |
| 9 | `{{foo (1)}}` (a space before `(`) | not a method: the word `foo` and the symbols `(`, `1`, `)` | the method `foo(1)`, except after a keyword such as `as` or `and` | [expr.rs](expr.rs.md#method) |
| 10 | `{{$x = $a++ -1}}` | `$a` `++` and the number `-1`: the minus was lost | `$a` `++` `-` `1` | [expr.rs](expr.rs.md#number-int--float) |
| 11 | `{{1. + 2}}`, `{{1.e3}}` | `1` and the text operator `.` | the floats `1.0` and `1000.0`, as in PHP | [expr.rs](expr.rs.md#number-int--float) |
| 12 | `{{-2 ** 2}}` | the number `-2`, so 4 | `-` `2` `**` `2`, so -4, as in PHP | [expr.rs](expr.rs.md#number-int--float) |
| 13 | `{{(1 + 2}}`, `{{1 + 2)}}`, `{{1]}}` | accepted | error `unclosed '('`, `')' without '('` or `']' without '['` | [expr.rs](expr.rs.md#symbol) |
| 14 | `{{foo("\"}}", ,1)}}` | the error had a wrong hint about an escaped quote | the error without the hint | [parser.rs](parser.rs.md#errors) |
| 15 | `{{(int) .5}}`, `{{$a and .5}}` | the text operator `.` and the number `5` | the number `0.5`, as in PHP | [expr.rs](expr.rs.md#number-int--float) |

Added, where the original gives an expression of loose symbols:

- **Assigning to an element**, `{{$data[$two] = 3}}`: a variable with an `index`. See [parser.rs](parser.rs.md#3-variable-castnameindex-operator-value).
- **Modifiers**, `{{$a|>string.concat:'23'}}`: `modifier` tokens. See [expr.rs](expr.rs.md#modifier).
- **Assigning with a bit operator**, `{{$a |= 1}}`, also `&=`, `^=`, `<<=` and `>>=`: a variable with that `operator`,
  and one symbol inside an expression.
- **One symbol for `<>`, `?->` and `...`**: these were `<` `>`, `?` `->` and three dots. See [expr.rs](expr.rs.md#symbol).
- **Comments in a tag**, `{{$a = 1 /* x */}}`, also `//` and `#`: skipped. See [parser.rs](parser.rs.md#comments-in-a-tag).
- **Code blocks**, `{{code}} … {{/code}}`: statements without `{{` and `}}`. In the original `{{code}}` was a marker like any other.
  See [code.rs](code.rs.md).
- **Function files**: a file in a folder `Function` is code without tags. See [parser.rs](parser.rs.md#function-files).

Of the sample files in `Input/Rax`, only four come out different: `Input.rax` and `Require.rax` use Windows line
endings (fix 8), `Array.rax` assigns to an element, and `Modifier.rax` uses modifiers.
