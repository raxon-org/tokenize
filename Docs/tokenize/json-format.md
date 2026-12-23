# The JSON output format

The output is **one JSON object** whose keys are **line numbers** (as strings, in order). Each line holds an
**array of nodes**, in the order they appear on that line. A node is either a **text node** or a **tag node**.

```json
{
    "1": [ text node, tag node, text node, … ],
    "2": [ … ],
    …
}
```

- Lines and columns count from 1. Columns count characters, not bytes.
- A node belongs to the line where it **starts**. A tag that spans lines 3–5 is under `"3"`.
- A line with nothing on it is left out. An empty line still contains its `"\n"`, so it appears.

## Text nodes

Text is split at every newline. Text that ends in a newline is *multi-line*; other text (before a tag, or at the
end of the file) is *single-line*.

### Single-line

```json
{
    "text": "hi ",
    "is_multiline": false,
    "line": 1,
    "length": 3,
    "column": { "start": 1, "end": 4 }
}
```

| Key | Meaning |
|---|---|
| `text` | The text. |
| `is_multiline` | `false`. |
| `line` | The line number. |
| `length` | Number of characters. |
| `column.start` / `column.end` | First column, and the column just after the text. |

### Multi-line (ends with `\n`)

```json
{
    "text": "two\n",
    "is_multiline": true,
    "line": { "start": 1, "end": 2 },
    "length": { "start": 3, "end": 0 },
    "column": {
        "1": { "start": 1, "end": 4 },
        "2": { "start": 1, "end": 1 }
    }
}
```

| Key | Meaning |
|---|---|
| `text` | The text, including the final `\n` (or `\r\n` with Windows line endings, kept as written). |
| `line.start` / `line.end` | This line, and the next one. |
| `length.start` | Characters on this line, not counting the line break (`\n`, or `\r\n`). `length.end` is always `0`. |
| `column."<line>"` | Start/end column on this line; on the next line always `{1, 1}`. |

## Tag nodes

Every tag node starts with these position keys, followed by **one** key that says its kind:

```json
{
    "tag": "{{$a = 1}}",
    "line": 1,
    "length": 10,
    "column": { "start": 4, "end": 14 },
    "variable": { … }          ← or "marker", "method", "expression"
}
```

| Key | Meaning |
|---|---|
| `tag` | The full tag text, `{{` and `}}` included. |
| `line` | The line number, or `{"start": L1, "end": L2}` when the tag spans several lines. |
| `length` | Number of characters in `tag`. |
| `column.start` | Column of the `{{`. |
| `column.end` | Column just after the `}}`, **on the line where the tag ends**. |

How the kind is chosen is described in [parser.rs.md](parser.rs.md#how-a-tags-kind-is-chosen).

### Statements in `{{code}} … {{/code}}`

`{{code}}` and `{{/code}}` are markers. Each statement between them is a node with the same keys as a tag, and with `"is_code": true`
after `column`. Its kind is that of the tag that does the same:

| Statement | Node |
|---|---|
| `if ($a) {`, `while (…) {`, `for (…) {`, `foreach (…) {`, `switch (…) {` | `method` |
| `case 1:` | `method` with the name `case` and the value as argument |
| `default:` | `marker` |
| `else if (…) {`, `elseif (…) {` | `method` with the name `elseif` |
| `else {`, `break;`, `continue;`, `return;` | `marker` |
| the `}` that ends an `if`, `while`, … | `marker` with `is_close`: `true` and the name `if`, `while`, … |
| `echo $a, 'b';`, `print $a;` | `method` with the name `echo` or `print`, and the values as arguments |
| any other, such as `$a = 1;`, `f($a);`, `return $a;`, `break 2;` | as the tag `{{$a = 1}}`, `{{f($a)}}`, `{{return $a}}`, `{{break 2}}` |

`tag` is the text of the statement as written, with its `;` or `{`. White space and comments between statements give no nodes.
A [function file](parser.rs.md#function-files) has only such nodes, without the two markers.

```json
{
    "tag": "echo $a;",
    "line": 2,
    "length": 8,
    "column": { "start": 1, "end": 9 },
    "is_code": true,
    "method": { "name": "echo", "argument": [ { "string": " $a", "array": [ tokens… ] } ] }
}
```

### `marker`: `{{RAX}}`, `{{/if}}`

```json
"marker": {
    "value": {
        "string": "{{/if}}",
        "array": [
            { "type": "symbol", "value": "/" },
            { "type": "string", "value": "if", "execute": "if", "is_raw": true }
        ]
    },
    "is_close": true,
    "name": "if"
}
```

| Key | Meaning |
|---|---|
| `value.string` | The full tag text. |
| `value.array` | A `/` symbol (only when closing), then the name as a raw string token. |
| `is_close` | `true` for `{{/name}}`. |
| `name` | The name, as written (case kept). |

### `method`: `{{require('a.tpl')}}`

```json
"method": {
    "name": "require",
    "argument": [
        { "string": "'a.tpl'", "array": [ tokens… ] }
    ]
}
```

| Key | Meaning |
|---|---|
| `name` | The method name (may contain dots: `html.target.create`). |
| `argument` | One `{string, array}` pair per argument. `string` is the raw argument text, spaces included. `array` holds its tokens. |

### `variable`: `{{!(int) $a += -2.5}}`

```json
"variable": {
    "is_assign": true,
    "is_not": true,
    "operator": "+=",
    "name": "a",
    "value": { "string": "-2.5", "array": [ { "type": "float", "value": -2.5, "execute": -2.5 } ] },
    "cast": "int"
}
```

| Key | Meaning |
|---|---|
| `is_assign` | `true` when there is an operator. |
| `is_not` | `null` with no `!`; with one or more, `true` for an odd count and `false` for an even count. |
| `operator` | `null`, or one of `=` `+=` `-=` `*=` `/=` `.=` `%=` `**=` `??=` `&=` `\|=` `^=` `<<=` `>>=` `[]=` `++` `--`. |
| `name` | The variable name without `$` (may contain dots: `request.method`). |
| `index` | Only when assigning to an element (`$data[$two] = 3`): one `{string, array}` pair per `[…]`, outermost first. `string` is the text between the brackets, trimmed. |
| `value` | Only when there is an assignment operator (not with `++` / `--`): a `{string, array}` pair. |
| `cast` | `false`, or the cast name (`"int"`). |

### `expression`: anything else

```json
"expression": {
    "string": "$a ?? null === true",
    "array": [
        { "type": "variable", "value": "$a", "name": "a" },
        { "type": "symbol", "value": "??" },
        { "type": "null", "value": null, "execute": null },
        { "type": "symbol", "value": "===" },
        { "type": "boolean", "value": true, "execute": true }
    ]
}
```

`string` is the tag's inside, trimmed. `array` holds its tokens.

## Tokens

Every `array` above holds tokens. Each has a `type`:

| `type` | Keys | Example |
|---|---|---|
| `string` (quoted) | `value` (raw, with quotes), `execute` (escapes applied), `is_single_quoted` or `is_double_quoted` | `'a'` |
| `string` (bare word) | `value`, `execute`, `is_raw: true` | `as` |
| `int` | `value`, `execute` (both the number) | `42`, `-7`, `1_000` |
| `float` | `value`, `execute` | `3.14`, `.5`, `1e3` |
| `boolean` | `value`, `execute` | `true`, `FALSE` |
| `null` | `value: null`, `execute: null` | `null` |
| `variable` | `value` (with `$`), `name` (without) | `$a.b` |
| `method` | `method: {name, argument}`, `tag`, `line`, `length`, `column` | `max(1, 2)` |
| `modifier` | `string` (raw), `modifier: {name, argument}` | `\|>string.concat:'23'` |
| `array` | `string` (raw), `array` (`[` symbol, tokens, `]` symbol) | `[1, 2]` |
| `symbol` | `value` | `+`, `===`, `=>`, `(` |

The details of each token are in [expr.rs.md](expr.rs.md#tokens).

## A complete example

Input:

```
hi {{$a = 1}}
```

Output:

```json
{
    "1": [
        {
            "text": "hi ",
            "is_multiline": false,
            "line": 1,
            "length": 3,
            "column": { "start": 1, "end": 4 }
        },
        {
            "tag": "{{$a = 1}}",
            "line": 1,
            "length": 10,
            "column": { "start": 4, "end": 14 },
            "variable": {
                "is_assign": true,
                "is_not": null,
                "operator": "=",
                "name": "a",
                "value": {
                    "string": "1",
                    "array": [ { "type": "int", "value": 1, "execute": 1 } ]
                },
                "cast": false
            }
        }
    ]
}
```

(The real output puts every key on its own line. Short objects are shown on one line here to save space.)

A larger real example: `Rust/tokenize/tests/Example.rax` → `Rust/tokenize/tests/Example.json`.
