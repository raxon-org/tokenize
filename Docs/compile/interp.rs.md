# src/interp.rs — building and running the program

The interpreter. It turns the tokens of a template into a **program tree** and runs it. What the language can do is described in
[template.md](template.md); this page is about how it works.

```
tokens ──► items_from_json ──► strip_standalone ──► Builder ──────────► exec / eval ──► text
           one item per tag    drops lines with     nodes (blocks) and
           or text             only silent tags     Expr (expressions)
```

## Building

1. `items_from_json` makes an `Item` of every tag and text, with its line. `return (…)` is a call to the tokenizer; `return_value`
   turns it back into the word `return` and a value.
   The tokenizer leaves out a tag with only a comment; `place` finds it back as a gap between the columns of two items.
2. `strip_standalone` removes the white space and line end of a line that holds only tags that print nothing, or comments.
3. `Builder` reads the items in order and nests the blocks. An `{{elseif}}` chain is a flat list, so a long one doesn't nest.
4. `P` turns the tokens of an expression into an `Expr` tree. `prec` holds the [order of the operators](template.md#operators).

## Running

`exec` runs a node, `eval` works out an expression. Every node and loop round counts as a step. The output is collected in a
list of texts: a function call and a block get their own, so their output can be used as a value.

Every function call has its own variables, in a `Data` of the crate [`raxon_data`](../tokenize/data.md). Values are shared, not copied:
an array is only copied when one of its users changes it.

## Limits

Everything runs on one thread with a stack of a known size. Its limits:

| Limit | Default | Field | Error |
|---|---|---|---|
| Nesting in one expression | 1024 | `max_expr_depth` | `expression nested deeper than 1024 levels (raise limit.expression.depth)` |
| Calls and `require` | 4096 | `max_depth` | `recursion limit exceeded` |
| Steps | 5000000 | `max_steps` | `step limit exceeded (infinite loop?)` |
| One string, array or output | 256 MB | `max_string_size` | `… longer than … (raise limit.string.size)` |
| Stack | 32 MB; 256 MB in a debug build | `stack_size` | An error of the stack guard of the tokenizer, before the stack is full |

The [`limit` entry of the configuration](main.rs.md#limits-in-the-data-file) wins from the fields, and the `…_override` fields (the
command line options) win from both.

## `struct Interpreter`

| Method | Line | Description |
|---|---|---|
| `Interpreter::new()` | 2220 | An interpreter with the defaults. |
| `set(name, value)` | 2246 | Sets a variable of the template. Dots separate keys. |
| `get(name)` | 2249 | Reads a variable, also after a run. |
| `run_file(path)` | 2363 | Runs a template, or a compiled `.json` file. Sets `base_dir` to its folder. |
| `run_source(text)` | 2375 | Runs a template from a string. |
| `run_value(value)` | 2384 | Runs what `raxon_compile::compile` gave, or compiled JSON that was read. |

| Field | Holds |
|---|---|
| `config` | What `config('…')` reads, with the entries `limit` and `block`. |
| `function_dirs` | The folders with function files. |
| `base_dir` | The folder `require` starts from, and whose `Function` folder is searched last. `.` until `run_file` sets it. |
| `warnings` | After a run: its [warnings](main.rs.md#warnings), without the `warning: `. |
| `max_depth`, `max_expr_depth`, `max_steps`, `max_string_size`, `stack_size` | The limits. |
| `call_depth_override`, `string_size_override`, `stack_size_override` | Limits that win from the configuration. |

An interpreter can be used again, also after an error. The variables stay; function files are read again.

## Other public items

| Item | Line | Description |
|---|---|---|
| `enum Expr` | 18 | An expression: a value, variable, call, item, array, operator, cast or choice. |
| `enum Node` | 368 | A step of the program: text, output, assignment, block, loop, … |
| `struct FuncDef` | 617 | A function from a file: parameters, return type and contents. |
| `struct Param` | 610 | One parameter: name, type and default. |
| `struct Type` | 456 | The type of an argument, or the one after the parentheses. |
| `type Blocks` | 894 | The names in the `block` configuration. |
| `build(root, declared)` | 1484 | Compiled JSON → program tree. |
| `arith(op, a, b)` | 1673 | One calculation. |
| `display(value)` | 1595 | The text of a value, as printed. |
| `parse_number(text)`, `numeric_string(text)` | 1637, 1804 | A number from text; the second allows white space around it. |
| `parse_size(text)`, `parse_string_size(text)` | 3330, 3338 | A size such as `32M` in bytes. |
| `MAX_DEPTH`, `STACK_SIZE`, `MAX_STEPS`, `MAX_STRING_SIZE` | 2165, 2170, 2176, 1545 | The defaults. |
| `MIN_STACK_SIZE`, `MIN_STRING_SIZE`, `MAX_LIMIT` | 3327, 3335, 3389 | The smallest sizes, and the highest call and expression depth. |

## Internal functions

| Function | Line | What it does |
|---|---|---|
| `P::ternary`, `bin`, `unary`, `power`, `primary`, `value` | 125, 145, 163, 201, 231, 263 | Reading an expression, from the weakest operator to a single value. `primary` adds the brackets and modifiers after a value. |
| `parse_key`, `parse_array` | 306, 319 | The key in `[ ]`, and an array. |
| `items_from_json`, `place`, `strip_standalone` | 767, 751, 1449 | See [building](#building). |
| `jump_kind`, `jump_levels`, `jump` | 685, 723, 1213 | Reads `break` and `continue` with their number, and makes the warnings. |
| `code_kind`, `is_return` | 704, 734 | What a statement of a [code block](template.md#code-blocks) is: as its tag, but only `echo` and `print` print. |
| `Builder::block`, `parse_if`, `parse_switch`, `loop_body` | 915, 1302, 1282, 1205 | Nesting the blocks. |
| `stmt` | 1333 | The first and last part of a `for`. |
| `binop`, `concat`, `cast_value`, `whole` | 2111, 1609, 2073, 1660 | Operators and casts. |
| `compare`, `loose_eq` | 1827, 2002 | The order of values and `==`, as in PHP 8, without recursion. |
| `on_big_stack`, `with_stack`, `limits` | 2256, 3301, 2277 | The thread and its limits. |
| `declared_blocks` | 2404 | Reads the `block` configuration. |
| `exec_block`, `exec`, `exec_inner`, `eval` | 2447, 2457, 2469, 2811 | Running. |
| `call_with` | 2924 | Calls a function; the built-in ones are in here. |
| `load` | 3015 | Reads a file and keeps its warnings, once for every file. |
| `load_function`, `invoke` | 3031, 3070 | Finds and reads a function file, and calls it. |
| `Type::parse`, `accept` | 482, 555 | Reads a type, and tests a value. |
| `Type::returned`, `check`, `printed` | 468, 568, 574 | Reads the return type, and checks the value of a call: from `return`, or the printed text. |
| `key_value` | 3134 | The key that `foreach` gives. |
| `key_path`, `element_path`, `item`, `element`, `append` | 3142, 2803, 3157, 3182, 3215 | Reading and writing items in brackets. |
| `load_nodes` | 3254 | Reads a template or compiled JSON from a file. A `.rax` file in a folder named `Function` is read as code. |
| `load_function_nodes` | 3271 | Reads a function file, from any folder. |
| `add_frame` | 3282 | Adds `(in name())` to an error. |

**A new built-in function** goes in `call_with`. **A new operator** needs the tokenizer first, then `prec` and `binop` here.

## Errors

An error stops the run and gives no output. Behind the message is the line, and the functions it happened in:

```
division by zero (line 2) (in half()) (in page())
```

The line belongs to the file where it went wrong: with `(in half())` that is `half.rax`. In a file run with `require`, the line is
that of the required file, but the message doesn't name the file. At most five functions are listed, then `...`.

| Message | Cause |
|---|---|
| `if without {{/if}}`, `foreach without {{/foreach}}`, … | A block isn't closed. The line is where it starts. |
| `unexpected {{/if}}`, `unexpected {{else}}`, `unexpected {{elseif}}` | A closing tag or branch without its block. |
| `{{break}} can only be used inside while, for or foreach` | Also for `{{continue}}`. In a `switch` they are allowed too. |
| `cannot break 2 levels: there are 1 around it` | More than there are loops and `switch` around it. |
| `break takes a whole number from 1, as in break 2` | `break 0`, `break -1`, `break 1 + 1`. With a variable it ends in what that holds: `…, not string`. |
| `unexpected '$a' after break` | Something else after it, such as `break $a + 1`: often a missing `;`. |
| `expected exactly one condition` | `{{if()}}` or `{{if($a, $b)}}`. |
| `for expects 'init; condition; step'` | Not two `;`. |
| `foreach expects 'list as $value' or 'list as $key => $value'` | Another form in the tag. |
| `foreach expects an array or object` | A number, text or boolean. |
| `unexpected '…' in expression`, `unexpected end of expression`, `expected ')'`, `expected ':' in ternary` | An expression that isn't right. |
| `[] has no key: it can only append, as in {{$r[] = value}}` | `[]` where a value is read. |
| `an array cannot be a key` | An array or object in `[ ]`. |
| `cannot append to $a: it is …`, `cannot set an element of $a: … has no elements` | The variable, or a value on the way, is a number, text or `true`. |
| `'…' is not numeric`, `array is not numeric` | Text or an array in a calculation or a cast. |
| `division by zero`, `modulo by zero`, `bit shift by a negative number` | |
| `unknown cast (…)`, `unknown function '…'` | |
| `…() expects 1 argument, got 2` | A wrong number of arguments for a built-in function. |
| `missing argument $a for name()` | A parameter without a default wasn't given. |
| `a second function(...): a file holds one function` | A function file with two. |
| `name() expects int for $a, not string` | An argument of another [type](functions.md#argument-types). |
| `unknown argument type '…'`, `… in an argument type`, `an argument type …`, `void is no argument type …` | The type of an argument isn't written right. |
| `a function needs a return type, as in function($a): string { ... } …` | See [return types](functions.md#return-types). |
| `unknown return type '…'`, `… in a return type`, `a return type …`, `mixed and void stand alone …`, `expected ': type' after function(...)` | The type isn't written right. |
| `name() must return string, not int`, `… but it ended without return` | The function gave another type. |
| `<path>: no function: write function($a): string { ... }` | A function file without a function. |
| `function() can only be used in its own function file` | `{{function(…)}}` in a template, or a function file that is run or used with `require`. |
| `a function has no name in its tag: …` | `{{function name($a)}}`: the file name is the name. |
| `config 'limit.…' must be …`, `unknown config 'limit.…'`, `config 'block' must be …` | A mistake in the data file. |
| `bad line key '…'`, `line N: expected array`, `line N: unknown node`, `compiled json must be an object keyed by line number` | A `.json` input that wasn't made by `tokenize`. |

The [limits](#limits) have errors of their own, and those of the tokenizer are in [parser.rs.md](../tokenize/parser.rs.md#errors) and
[expr.rs.md](../tokenize/expr.rs.md#errors).
