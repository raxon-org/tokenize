# src/expr.rs — the expression tokenizer

`expr.rs` splits the text inside a tag (or a part of it, such as one method argument or an assigned value) into a
flat list of **tokens**. Arrays are the exception: an array's tokens are nested inside it. It also holds the
nesting limit and the stack guard.

## Main functions

| Function | Line | Description |
|---|---|---|
| `tokenize(c: &[char], info: &TagInfo, unknown: bool) -> Result<Vec<Value>, String>` | 392 | Splits `c` into tokens. `unknown = true` means method tokens get placeholder positions (see [Method](#method)). |
| `value_of(raw: &str, info, unknown) -> Result<Value, String>` | 258 | Returns `{"string": raw, "array": tokenize(raw)}`. This is the shape of every expression, value and argument. |
| `split_args(c) -> Result<Vec<String>, String>` | 209 | Splits method arguments on top-level commas. Text inside quotes and `()`, `[]`, `{}` is kept together, and spaces are kept in the raw text. One trailing comma is allowed (`f(1, 2,)`, as in PHP), and `f()` has no arguments. An empty argument anywhere else (`f(1,,2)`, `f(,1)`) gives the error `empty argument`. |
| `is_keyword(word) -> bool` | 250 | `as`, `and`, `or`, `xor`, `instanceof`, `true`, `false`, `null` (any case): words that stay words before a parenthesis with a space in between (see [Method](#method)). |
| `find_close(c, open) -> Option<usize>` | 163 | Index of the bracket that closes the `(`, `[` or `{` at `open`. Quotes are skipped. |
| `var_name_end(c, s) -> usize` | 69 | Where a variable name that starts at `s` ends (see [Variable](#variable)). |
| `is_ident(ch) -> bool` | 118 | A name character: letter, digit, `_`, `.` or `\`. |
| `obj(items) -> Value` | 102 | Builds an object `Value` from `(key, value)` pairs, keeping their order. |
| `struct TagInfo` | 110 | Position of the enclosing tag (`tag`, `line`, `length`, `start`, `end`), copied onto method tokens. |

## Tokens

`tokenize` skips whitespace and reads one token at a time, trying these in order:

### String

`'…'` or `"…"`.

```json
{ "type": "string", "value": "\"a\\n\"", "execute": "a\n", "is_double_quoted": true }
```

- `value` is the raw text, quotes included. `execute` is the text with escapes applied.
- The last key is `is_single_quoted` or `is_double_quoted` (always `true`).

Escapes (as in PHP):

| Quotes | Escape | Result |
|---|---|---|
| single `'…'` | `\\` `\'` | `\` `'` |
| single `'…'` | any other `\x` | stays as written (`'a\nb'` is `a`, `\`, `n`, `b`) |
| double `"…"` | `\n` `\t` `\r` `\v` `\e` `\f` | newline, tab, carriage return, vertical tab, escape, form feed |
| double `"…"` | `\\` `\"` `\$` | `\` `"` `$` |
| double `"…"` | `\0` … `\777` (1–3 octal digits) | that byte (above `\377` it wraps: `\400` is `\0`) |
| double `"…"` | `\x41` (1–2 hex digits) | that byte |
| double `"…"` | `\u{1F600}` (1–6 hex digits, leading zeros allowed) | that Unicode character |
| double `"…"` | any other `\x` | stays as written (`"C:\dir"` is `C:\dir`) |

Bytes from `\x` and octal escapes are read together as UTF-8 (`"\xC3\xA9"` is `é`). Bytes that aren't valid UTF-8
become U+FFFD.

### Number: `int` / `float`

```json
{ "type": "int",   "value": 42,   "execute": 42 }
{ "type": "float", "value": -2.5, "execute": -2.5 }
```

- Starts with a digit. It can also start with `-` or `.` followed by a digit (or `-.` followed by a digit, as in `-.5`), but only when the previous token was
  **not a value**. So in `-1 - -1` the second `-` is the minus symbol and the third is part of `-1`. `$a++` is still a
  value, so `$a++ -1` subtracts 1.
- Before `**` the `-` is always a symbol of its own: `-2 ** 2` is `-` `2` `**` `2`, because PHP reads it as `-(2 ** 2)`.
  `(-2) ** 2` keeps the number `-2`.
- After a cast (`(int) .5`) or a word such as `and` (`$a and .5`), `.5` is a number too. The `-` in `(int) -5` stays a symbol.
- `_` between two digits is ignored: `1_000` is `1000`, `1.000_5` is `1.0005`. A `_` anywhere else (`1_`, `1__0`, `1_.5`, `1._5`) is an error: `bad number`.
- `0x1F` (hex), `0o17` (octal) and `0b101` (binary) are ints, as in PHP, `_` allowed between digits. Past int64 they become a float. `0x` with no digits, or a digit outside the base (`0b12`, `0x1G`), is an error: `bad number`.
- An int with a leading `0` is octal, as in PHP: `0755` is `493`, `-010` is `-8`. A digit 8 or 9 in it (`089`) is an error: `bad number`. A float stays decimal: `0755.5` is `755.5`, `09e1` is `90.0`.
- It is a **float** when there is a decimal part (`3.14`, `.5`), a `.` at the end (`1.`, `1.e3`) or an exponent (`1e3`, `2.5E-3`). Otherwise it
  is an **int**.
- Before a value, a `.` straight after an int is not part of the number: `1.'a'` and `1. $a` join two texts. PHP gives
  a syntax error there. In `1. . 2` the first dot belongs to the number and the second one joins, as in PHP.
- An int too big for 64 bits becomes a float: `9223372036854775808` → `9.223372036854776e18`.
- A number beyond the float range (`1e400`, or an int of more than about 309 digits) is an error:
  `number too large: '1e400' (the largest is about 1.8e308)`. JSON can't write infinity, so the number would
  otherwise come out as `null`.

### Boolean / null

`true`, `false` and `null` in any case (`TRUE`, `Null`, …):

```json
{ "type": "boolean", "value": true, "execute": true }
{ "type": "null", "value": null, "execute": null }
```

### Variable

`$` followed by a name:

```json
{ "type": "variable", "value": "$a.b", "name": "a.b" }
```

The name is made of name characters (`is_ident`). A `.` belongs to the name only when a name character (not
another `.`) follows it. So `$a.b` and `$a.0` are one variable, `$a.= 'x'` is `$a` `.=` `'x'`, and `$a.'x'` is
`$a` `.` `'x'`.

### Method

An identifier followed by `(`. Spaces may come in between (`foo (1)`), except after a keyword (`is_keyword`):
`$x as ($y)` is the word `as` followed by a parenthesized `$y`, and `true (1)` is `true` followed by `(1)`.
Without a space, a keyword is still a call (`and(1)`).

```json
{
  "type": "method",
  "method": { "name": "max", "argument": [ { "string": "2", "array": [ … ] } ] },
  "tag": "{{1 + max(2)}}", "line": 1, "length": 14, "column": { "start": 1, "end": 15 }
}
```

- Each argument is a `{string, array}` pair. `string` is the raw argument text, spaces included.
- The position fields (`tag`, `line`, `length`, `column`) are copied from the enclosing tag. For a method that is
  **directly an argument of another method** (`f(g(1))`, the `g`), the position isn't known, and the fields are
  `"tag": ""`, `"line": "unknown"`, `"length": "unknown"`, `"column": {"start": 0, "end": 0}`.

### Bare word

Any other identifier (starts with a letter, `_` or `\`):

```json
{ "type": "string", "value": "as", "execute": "as", "is_raw": true }
```

A word (and a method name) ends by the same rule as a variable name: a `.` belongs to it only when a name character
follows. So `a.b.c` is one word, but `a. 1` is the word `a`, the symbol `.` and `1`.

### Array

`[ … ]`. The tokens inside are nested, between `[` and `]` symbols:

```json
{
  "type": "array",
  "string": "[1, 'a']",
  "array": [
    { "type": "symbol", "value": "[" },
    { "type": "int", "value": 1, "execute": 1 },
    { "type": "symbol", "value": "," },
    { "type": "string", "value": "'a'", "execute": "a", "is_single_quoted": true },
    { "type": "symbol", "value": "]" }
  ]
}
```

### Modifier

`|>name`, with any arguments after it, each behind a `:` (`|>name:argument:argument`). It works on the value before
it. Several modifiers follow each other as separate tokens and apply from left to right:

`$string|>string.to.upper|>string.concat:'23'` gives

```json
{ "type": "variable", "value": "$string", "name": "string" },
{ "type": "modifier", "string": "|>string.to.upper", "modifier": { "name": "string.to.upper", "argument": [] } },
{ "type": "modifier", "string": "|>string.concat:'23'", "modifier": { "name": "string.concat", "argument": [ { "string": "'23'", "array": [ … ] } ] } }
```

- `string` is the raw text. Each argument is a `{string, array}` pair, as for a method; a method in it has unknown
  position fields.
- An argument is **one value**: a string, number, variable, word, method call, `[…]` or `(…)`, with any `!`, `-` or
  `(cast)` before it and `[index]`, `->name`, `?->name` or `::name` after it. An operator ends it: in `$a|>f:1 + 2` the argument is
  `1`. Use parentheses for more: `$a|>f:(1 + 2)`.
- Before a `$`, any word in parentheses is a cast. Before another value (`(int)'5'`) only a PHP type is: `int`, `integer`,
  `float`, `double`, `string`, `bool`, `boolean`, `array`, `object` or `binary`.
- Spaces may come around the `|>` and the `:`. The exception is a ternary, where a `:` after a space belongs to
  the ternary: in `$x ? $a|>f:1 : 2` the argument is `1`, and `2` is the ternary's last part.
  Parentheses start afresh: in `$x ? ($a|>f : 2) : 3` the argument is `2`.

### Symbol

Everything else. The longest match wins:

| Length | Symbols |
|---|---|
| 3 | `===` `!==` `<=>` `??=` `**=` `<<=` `>>=` `?->` `...` |
| 2 | `=>` `==` `!=` `<>` `<=` `>=` `&&` `\|\|` `++` `--` `+=` `-=` `**` `*=` `/=` `%=` `.=` `&=` `\|=` `^=` `??` `->` `::` `<<` `>>` |
| 1 | any other single character: `+ - * / % . = < > ! ? : , ( ) { } & \| ^ ~ @ #` … |

```json
{ "type": "symbol", "value": "??" }
```

Parentheses for grouping are **not** nested: `(1 + 2)` gives the symbols `(` and `)` around the tokens.
They must be balanced, and so must `[` and `]`. `{` and `}` are not checked.
After `)` or `]` the next `-` or `.` counts as an operator, not as part of a number (except a `.` after a [cast](#number-int--float)).

## Nesting limit and stack guard

Method arguments and arrays call `tokenize` again, recursively. Two guards stop a malicious or broken input from
crashing the program:

| Item | Line | Description |
|---|---|---|
| `MAX_EXPR_DEPTH` | 6 | 1024: default deepest nesting of method calls and arrays. [`-limit.nesting=`](main.rs.md#arguments-and-options) changes it. |
| `expr_limit()` / `set_expr_limit(n)` | 14 / 18 | Read or change the limit **for the current thread**. Note: `compile()` runs on its own new thread, so calling `set_expr_limit` before `compile()` has no effect on it. Only a direct call to `expr::tokenize` uses it; for a file, use `compile_file_with` and `Options::nesting`. |
| `too_deep()` | 22 | The message `expression nested deeper than 1024 levels (raise it with -limit.nesting=)`. |
| `guard_stack(size)` | 44 | Called first on a new thread with a `size`-byte stack. Marks how low the stack may go, keeping a safety margin (a quarter of the stack, at most 1 MB). |
| `stack_check()` | 51 | Fails before the stack runs out. Called on every level of recursion. |
| `struct Nest` | 81 | Counts the current depth. The count is restored on every exit, also after an error. |

## Errors

Inside a tag, [parser.rs](parser.rs.md) adds ` (line L, column C)` to these.

| Message | Cause |
|---|---|
| `unterminated string` | A quote without its closing quote. |
| `empty variable name` | `$` with no name after it (`{{$}}`, `{{ $ + 1 }}`). |
| `unclosed '(' after <name>` | `name(` without a matching `)`. |
| `missing value before '\|>'` | A modifier with nothing to work on: `{{\|>f}}`, `{{1 + \|>f}}`. |
| `missing modifier name after '\|>'` | `{{$a\|>}}`, `{{$a\|>'x'}}`. |
| `missing argument after ':' in \|><name>` | `{{$a\|>f:}}`, `{{$a\|>f::1}}`. |
| `modifier <name> takes its arguments after a ':', as in \|><name>:1` | `{{$a\|>f(1)}}`. |
| `unclosed '('` | A grouping `(` without its `)`: `{{(1 + 2}}`, `{{$x = [(1, 2]}}`. |
| `')' without '('` / `']' without '['` | `{{1 + 2)}}`, `{{1]}}`. |
| `unclosed '['` | `[` without a matching `]`. |
| `bad float '<text>'` / `bad number '<text>'` | A number Rust can't read (rare). |
| `number too large: '<text>' (the largest is about 1.8e308)` | A number beyond the float range, such as `1e400`. |
| `empty argument in <name>(...)` | A method call with an empty argument: `f(1,,2)`, `f(,1)`, `f(,)`. |
| `unterminated \u{...} escape: write \u{41}` | `"\u{41"` with no `}`. |
| `invalid \u{<hex>} escape: not a Unicode character (use \u{0} to \u{10FFFF}, no surrogates)` | Out of range, a surrogate, or not hex. |
| `expression nested deeper than <N> levels (raise it with -limit.nesting=)` | More nested calls or arrays than the limit, 1024 by default. |
| `nested too deeply for the <N> MB stack (raise it with -limit.memory=, e.g. -limit.memory=64M)` | The stack guard fired before the depth limit did. With the default stack this doesn't happen, only with a small `-limit.memory=` or a high `-limit.nesting=`. |
