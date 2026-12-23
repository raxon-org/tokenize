# src/parser.rs — source → lines, text and tags

`parser.rs` reads a whole `.rax` source. It splits it into **text** and **tags** (`{{ … }}`), works out the kind of
each tag, and builds the result: an object keyed by line number. The inside of each tag is passed to
[expr.rs](expr.rs.md) to be split into tokens.

## Public functions

| Function | Line | Description |
|---|---|---|
| `compile_file(path: &str) -> Result<Value, String>` | 6 | Reads the file (UTF-8) and tokenizes it on a thread with the default stack. A read error becomes `"<path>: <system error>"`. |
| `struct Options` | 12 | The limits: `stack_size` in bytes (`-limit.memory=`) and `nesting` (`-limit.nesting=`). `Options::default()` gives the defaults. |
| `compile_file_with(path: &str, options: &Options) -> Result<Value, String>` | 29 | `compile_file` with other limits. A file in a folder `Function` is read as [code](#function-files). |
| `compile(source: &str) -> Result<Value, String>` | 53 | Tokenizes `source` on a big-stack thread (see [stack.rs](stack.rs.md)) and returns the result. |
| `compile_inner(source)` | 74 | *(crate-internal)* The actual work, on the current thread. |
| `compile_here(source)` | 59 | Tokenizes `source` on the current thread, for a program such as [`compile`](../compile/README.md) that has a thread with a stack guard of its own. |
| `compile_function_here(source)` | 64 | `compile_here` for a [function file](#function-files). |
| `is_function_file(path)` | 43 | Whether the file is in a folder named `Function`. |
| `runaway_quote_in(tag)` | 426 | `runaway_quote` for a whole tag, for errors that are found after tokenizing. |
| `runaway_quote(inner, info)` | 384 | *(crate-internal)* Detects `'C:\'}}`-style mistakes, to explain an error better. Only when the tag would be right with the backslash written twice, so a string such as `"\"}}"` doesn't cause the hint. |

## How the source is read

`compile_inner` walks the source one character at a time, counting **line** (from 1) and **column** (from 1, in
characters, not bytes):

- A UTF-8 **byte order mark** at the very start of the file is skipped. Some Windows editors save one, and it is not
  text.
- **Text** is collected until a newline or a `{{`.
  - At a newline, the text so far (including the `\n`) becomes a *multi-line* text node.
  - Before a `{{` and at the end of the file, the text so far becomes a *single-line* text node.
  - With Windows line endings the text keeps its `\r\n` as written, but the `\r` is not counted in the node's
    `length` and columns, just like the `\n`.
- **A tag** starts at `{{` and ends at the first `}}` that is **not inside a quoted string** (`'…'` or `"…"`;
  a backslash inside a string skips the next character). A tag may span several lines.
- Each node is added to the array of the line where it **starts**. Lines with nothing on them don't appear at all
  (an empty line still has its `"\n"` text node, so it does appear).

### Comments in a tag

Comments are skipped, as in PHP: `/* … */`, and `//` or `#` up to the end of the line or the `}}` of the tag.

- Each comment counts as one space. It doesn't show up in the tokens or in a `string`, but `tag`, `length` and `column` still
  include it.
- A tag that holds only a comment (`{{/* x */}}`) gives no node.
- Quotes and `}}` inside `/* … */` mean nothing, so it can switch off text with tags in it.
- `//`, `/*` and `#` inside a string are text, and `#[` doesn't start a comment.
- Outside a tag and in a literal block there are no comments: it is all text.

### `{{literal}} … {{/literal}}`

After a `{{literal}}` marker, everything up to the next `{{/literal}}` is plain text, even if it contains `{{`.
Spaces and comments are allowed inside the closing tag's braces (`{{ /literal /* x */ }}`), but no comment with `{{` in it. The closing tag itself becomes a normal
marker node. A literal block can't contain `{{/literal}}` itself.

### `{{code}} … {{/code}}`

After a `{{code}}` marker come statements instead of text, up to the `{{/code}}`. [code.rs](code.rs.md) makes a node of each one.

### Function files

A file in a folder named `Function` holds a function. It is code from start to end, without `{{code}}` and `{{/code}}`:

```
function($a): string {
    return upper($a);
}
```

Only the name of the folder counts, so a template in such a folder is read as code too. In any other folder the file above is text. `compile`
also reads the files in its `-functions=` folders this way; `tokenize` can't know those.

## How a tag's kind is chosen

The text between `{{` and `}}` is trimmed. Then `parse_tag` (line 534) tries these in order. The **first** that
fits wins:

### 1. Marker: `{{name}}` or `{{/name}}`

- An optional `/` at the start makes it a closing marker.
- The name starts with a letter or `_`. Every character is a letter, digit, `_`, `.`, `\` or `-`.
- Every `-` is followed by a letter or `_`. A dash joins words, so `{{my-block}}` is a marker, but `{{total-1}}`
  and `{{a-}}` are expressions (a subtraction).
- The name is not `true`, `false` or `null` (in any case).

Examples: `{{RAX}}`, `{{/script}}`, `{{literal}}`, `{{else}}`, `{{my-block}}`, `{{html.target}}`.

Result key: `"marker"` with `value`, `is_close` and `name`.

### 2. Method: `{{name(arguments)}}`

- The tag is **only** a call: an identifier, `(`, the arguments, and the matching `)` as the very last character.
- The name is letters, digits, `_`, `.` or `\` (so `html.target.create(...)` is one name).
- Spaces may come between the name and the `(`: `{{foreach ($list as $x)}}`. The exception is a keyword
  (`as`, `and`, `or`, `xor`, `instanceof`, `true`, `false`, `null`): with a space after it, it isn't a method.
- The arguments are split on top-level commas (commas inside quotes or brackets don't count). Each argument is
  tokenized separately. One trailing comma is allowed (`f(1, 2,)`); an empty argument anywhere else is an error.

Examples: `{{require('a.tpl')}}`, `{{script('module')}}`, `{{foreach([1] as $x)}}`, `{{if ($a)}}`.
Not methods: `{{f(1) + 1}}` (more after the `)`), which is an expression.

Result key: `"method"` with `name` and `argument`.

### 3. Variable: `{{[!…][(cast)]$name[index]… [operator value]}}`

```
!          zero or more: negation (is_not)
(int)      optional cast: a type name made of letters; spaces may follow it: (int) $a
$name      the variable; a "." is part of the name when a name character follows it: $a.b.c, $a.0
[index]    zero or more, only with an operator: the element to assign to: $a[$k], $a['x'][0]
operator   optional, one of:  =  +=  -=  *=  /=  .=  %=  **=  ??=  []=  ++  --
           &=  |=  ^=  <<=  >>=
value      required after an assignment operator; not allowed after ++ / -- / no operator
```

- `$r[] = value` appends: the operator becomes `"[]="` (not allowed together with a cast).
- `$r[$k] = value` assigns to an element. Every operator works, and `$r[$k][] = value` appends to an element.
  Without an operator (`{{$r[$k]}}`) it is an expression. So is an empty `[]` before another index (`{{$r[][0] = 1}}`).
- `=` counts only when it isn't `==` or `=>`.
- An assignment without a value (`{{$a = }}`) is an error: `missing value after '='`.
- Parentheses that aren't a type name, directly before the `$` (`{{(1)$a}}`), are an error: `invalid cast '(1)'`.
- When the text doesn't fit this pattern exactly (`{{$a + 1}}`, `{{$a == 1}}`), it falls through to expression.

Examples: `{{$a}}`, `{{!$a}}`, `{{$a++}}`, `{{$a += 2}}`, `{{(int)$a = '5'}}`, `{{$request.method = 'x'}}`, `{{$r[$k] = 3}}`.

Result key: `"variable"` with `is_assign`, `is_not`, `operator`, `name`, `index` (only with an index), `value` (only with an assignment) and `cast`.

### 4. Expression: anything else

Examples: `{{1 + 2}}`, `{{$a ?? 'none'}}`, `{{'text'}}`, `{{true}}`, `{{f(1) + g(2)}}`,
`{{$a|>string.to.upper}}` (a value with [modifiers](expr.rs.md#modifier)).

Result key: `"expression"`: a `{string, array}` pair, see [expr.rs](expr.rs.md).

The exact JSON for each kind is in [json-format.md](json-format.md).

## Errors

Errors from inside a tag get ` (line L, column C)` added, which is where the tag starts.

| Message | Cause |
|---|---|
| `<path>: <system error>` | `compile_file` can't read the file. |
| `unterminated tag at line L, column C` | A `{{` with no `}}` after it. |
| `unterminated string in the tag at line L, column C: the string at line L2, column C2 runs past the }}` | A quote opened in the tag runs past the `}}`. If the cause is an escaped quote, it adds: `(a backslash before ' escapes it: to end a string with a backslash, write two, as in 'C:\\')`. |
| `unterminated comment in the tag at line L, column C: the /* at line L2, column C2 has no */` | A `/*` without its `*/`. |
| `empty tag (line L, column C)` | `{{}}` or `{{   }}`. |
| `…; this tag runs on past a }}, as a backslash before ' escaped the quote that should have ended a string: …` | Added to a tag error when `'C:\'}}` swallowed the real end of the tag. |
| `{{literal}} without {{/literal}} (line L, column C)` | A literal block that is never closed. |
| any [code.rs error](code.rs.md#errors) | A problem in a code block. |
| `missing value after '<op>' (line L, column C)` | An assignment with nothing after the operator: `{{$a = }}`, `{{$r[] =}}`. |
| `invalid cast '(<text>)': a cast is a type name, as in (int) $a (line L, column C)` | `{{(1)$a}}`: something other than a type name in the cast's parentheses. |
| `empty argument in <name>(...) (line L, column C)` | `{{f(1,,2)}}`, `{{f(,1)}}`. |
| any [expr.rs error](expr.rs.md#errors) + ` (line L, column C)` | A problem inside the tag. |

## Internal functions

| Function | Line | What it does |
|---|---|---|
| `tag_node(info, last, is_code, kind)` | 183 | The node of a tag or statement: its position and its kind. |
| `find_close_tag(c, j, name)` | 218 | Where the next `{{/name}}` starts. |
| `is_close_tag(c, j, name)` | 224 | Whether `{{/name}}` is at `j`. |
| `comment_end(c, j)` | 260 | Whether a comment starts at `j`, and where it ends. |
| `line_comment_end(c, j)` | 273 | Where a `//` or `#` comment ends. |
| `without_comments(inner)` | 280 | The inside of a tag with a space for each comment. |
| `push(out, line, node)` | 308 | Adds a node to the array of its line. |
| `flush_text(...)` | 315 | Turns the collected text into a single- or multi-line text node. |
| `unterminated_tag(...)` | 442 | Builds the "unterminated tag / string" message. |
| `find_tag_end(c, j)` | 506 | Index of the `}}` that closes a tag, skipping quoted strings and comments. |
| `parse_tag(inner, info)` | 534 | Picks marker / method / variable / expression and builds that node. |
