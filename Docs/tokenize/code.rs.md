# src/code.rs — statements in `{{code}} … {{/code}}`

`code.rs` reads the inside of a code block: statements as in PHP, without `{{` and `}}`. [parser.rs](parser.rs.md) calls it after a
`{{code}}` marker.

```
{{code}}
$a = 1;
if ($a) {
    echo 'yes';
}
{{/code}}
```

Each statement becomes the node of the tag that does the same, so a program that reads the JSON sees `if ($a) {` as `{{if($a)}}` and its `}`
as `{{/if}}`. These nodes have `"is_code": true`: see [the JSON format](json-format.md#statements-in-code--code). What the statements
mean is described with [the template language](../compile/template.md#code-blocks).

## How it is read

1. `without_comments` looks for the `{{/code}}` that ends the block and replaces every comment by spaces, so all positions stay the same.
   `{{/code}}` in a string or in `/* … */` doesn't count; at the end of a `//` or `#` comment it does, as `?>` in PHP.
2. `Reader` reads one statement at a time. It keeps a list of what is still open instead of calling itself, so any depth is safe here.
3. The text of a statement, or `name(…)` before a `{`, goes to `parse_tag` of [parser.rs](parser.rs.md#how-a-tags-kind-is-chosen). `echo` and
   `print` are read here.

- `if`, `elseif`, `else`, `while`, `for`, `foreach` and `function` always need `{` and `}`, also around one statement.
- The last statement of the block may go without its `;`.
- `function(…): type { … }` has no name, as in the tag.

## Errors

Each has ` (line L, column C)` added.

| Message | Cause |
|---|---|
| `{{code}} without {{/code}}` | A code block that is never closed. |
| `unterminated string in a code block` | A quote that isn't closed, or one too many, as in `'it's'`. |
| `unterminated comment: /* has no */` | |
| `missing ';' in a code block` | A statement right before a `}`. |
| `unexpected '{' in a code block`, `unexpected '}' in a code block` | A `{` that doesn't follow one of the words above, also after `switch` and `do`; a `}` too many. |
| `unexpected '{{': a code block holds statements, not tags` | |
| `the { of 'if' has no } in this code block` | |
| `missing '{' after 'if(...)'`, `missing '{' after 'else'` | `if (…) echo 1;`, `else echo 2;`. The position is where the `{` belongs. `else if` is called `elseif`. |
| `'else' without 'if'` | Also for `elseif`. |
| `missing '(' after 'if'`, `unclosed '(' after 'if'` | |
| `a function in a code block has no name of its own, …` | `function f() { … }`. |
| `unknown statement '<text>'` | A word on its own, such as `foo;`. |
| `missing value after 'echo'`, `missing value after ',' in echo` | Also for `print`. |
| `print takes one value: use echo for more` | |

A forgotten `;` between two lines is found by `compile`: `unexpected '$b' in expression; is a ';' missing before it?`

## Functions

| Function | Line | What it does |
|---|---|---|
| `struct Place` | 11 | A position, with its line and column. |
| `without_comments(c, tag, from)` | 40 | The block without its comments. |
| `nodes(source, c, from)` | 107 | The nodes of a block. |
| `struct Open` | 88 | A statement that isn't closed yet. |
| `struct Reader` | 95 | Reads the statements. |
| `Reader::add(end, kind)` | 141 | Adds a node. |
| `Reader::statement()` | 162 | Reads one statement, or a `}`. |
| `Reader::simple(word, word_end)` | 210 | A statement up to its `;`. |
| `Reader::header(name, tag, paren)` | 265 | `name(…)` and its `{`. |
| `Reader::open_brace(name, what, end, text)` | 297 | The `{` that must follow. |
| `Reader::close(o)` | 321 | A `}`: reads the `else` after it, or closes the statement. |
| `output(word, rest, info)` | 342 | The node of `echo` and `print`. |
