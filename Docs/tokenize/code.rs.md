# src/code.rs — statements in `{{code}} … {{/code}}`

`code.rs` reads the inside of a code block: statements as in PHP, without `{{` and `}}`. [parser.rs](parser.rs.md) calls it after a
`{{code}}` marker, and for a [function file](parser.rs.md#function-files), which is code from start to end.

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
   In a function file it never does.
2. `Reader` reads one statement at a time. It keeps a list of what is still open instead of calling itself, so any depth is safe here.
3. The text of a statement, or `name(…)` before a `{`, goes to `parse_tag` of [parser.rs](parser.rs.md#how-a-tags-kind-is-chosen). `echo` and
   `print` are read here.

- `if`, `elseif`, `else`, `while`, `for`, `foreach`, `switch` and `function` always need `{` and `}`, also around one statement.
- `case value:` and `default:` are statements of their own, directly in a `switch`. The first `:` that isn't in a string, in brackets or part of
  a `? :` ends the value.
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
| `unexpected '{' in a code block`, `unexpected '}' in a code block` | A `{` that doesn't follow one of the words above, also after `do`; a `}` too many. |
| `unexpected '{{': a code block holds statements, not tags` | |
| `unexpected '{{': a function file is code, without tags: …` | A function file that starts with a tag, also `{{code}}`. |
| `the { of 'if' has no } in this code block` | |
| `missing '{' after 'if(...)'`, `missing '{' after 'else'` | `if (…) echo 1;`, `else echo 2;`. The position is where the `{` belongs. `else if` is called `elseif`. |
| `'else' without 'if'` | Also for `elseif`. |
| `'case' without 'switch'`, `'default' without 'switch'` | Also in an `if` or loop inside the `switch`. |
| `a switch starts with 'case ...:' or 'default:'`, `a switch has one 'default'` | |
| `missing ':' after 'case'`, `missing value after 'case'`, `unexpected '1' after 'default'` | |
| `missing '(' after 'if'`, `unclosed '(' after 'if'` | |
| `a function in a code block has no name of its own, …` | `function f() { … }`. |
| `unknown statement '<text>'` | A word on its own, such as `foo;`. |
| `missing value after 'echo'`, `missing value after ',' in echo` | Also for `print`. |
| `print takes one value: use echo for more` | |

A forgotten `;` between two lines is found by `compile`: `unexpected '$b' in expression; is a ';' missing before it?`

## Functions

| Function | Line | What it does |
|---|---|---|
| `struct Place` | 12 | A position, with its line and column. |
| `without_comments(c, tag, from)` | 42 | The block without its comments. Without a `tag` it is a whole file. |
| `nodes(source, c, from)` | 138 | The nodes of a block. |
| `file_nodes(c)` | 98 | The nodes of a function file. |
| `struct Open` | 116 | A statement that isn't closed yet. |
| `struct Reader` | 126 | Reads the statements. |
| `Reader::add(end, kind)` | 172 | Adds a node. |
| `Reader::statement()` | 193 | Reads one statement, or a `}`. |
| `Reader::simple(word, word_end)` | 252 | A statement up to its `;`. |
| `Reader::case(word, word_end)` | 307 | `case value:` or `default:`. |
| `Reader::header(name, tag, paren)` | 339 | `name(…)` and its `{`. |
| `Reader::open_brace(name, what, end, text)` | 371 | The `{` that must follow. |
| `Reader::close(o)` | 397 | A `}`: reads the `else` after it, or closes the statement. |
| `label_end(c, j)` | 419 | The `:` that ends the value of a `case`. |
| `output(word, rest, info)` | 448 | The node of `echo` and `print`. |
