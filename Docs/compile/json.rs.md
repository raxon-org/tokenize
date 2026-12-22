# src/json.rs — the JSON reader

Reads the `-data` files and the `.json` files made by `tokenize`.

- It accepts **strict JSON** only: no comments, no comma after the last item, and no numbers such as `+5`, `01`, `.5` or `NaN`.
- A key that is given twice keeps the last value, in the place of the first.
- A whole number that doesn't fit in 64 bits becomes a float.
- `\u` escapes work, also in pairs (`"\ud83d\ude00"`). Half a pair becomes `U+FFFD`.
- Arrays and objects may nest 1000 levels deep.

## Functions in this file

| Function | Line | What it does |
|---|---|---|
| `MAX_JSON_DEPTH` | 6 | 1000: the deepest nesting. |
| `parse(text)` | 8 | Reads one document. Anything after it is an error. |
| `ws(…)` | 20 | Skips white space. |
| `value(…)` | 26 | Reads one value. |
| `is_number(word)` | 123 | Whether a word is a JSON number. |
| `hex4(…)` | 162 | The four digits after `\u`. |
| `string(…)` | 171 | Reads a string with its escapes. |

## Errors

A position is the number of characters before it, from 0.

| Message | Cause |
|---|---|
| `unexpected end` | The text stops where a value belongs. |
| `trailing data at N` | Something after the document. |
| `expected ':' at N`, `expected ',' or '}' at N`, `expected ',' or ']' at N` | A missing sign. |
| `expected a value at N` | Nothing where a value belongs, as in `[1,]`. |
| `expected string at N` | A key without double quotes. |
| `bad token '…' at N` | A word that is no value. |
| `unterminated string`, `bad escape`, `bad escape '\x' at N`, `bad \u escape`, `bad \u escape at N` | A mistake in a string. |
| `control character in string at N (write it as an escape such as \n)` | A line end or tab as it is, in a string. |
| `nested deeper than 1000 levels at N` | Too many `[` or `{` in each other. |
