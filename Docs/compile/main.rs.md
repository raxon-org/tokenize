# src/main.rs — the `compile` program

The command line program. It reads the arguments, works out the input, output and data files, runs each input with an
[`Interpreter`](interp.rs.md#struct-interpreter) of its own, and writes the result to a file or to stdout.

## Synopsis

```
compile <file.rax|file.json> [output] [options]
compile -input=<file> [-output=<file>] [options]
compile -input[]=<file> -input[]=<file> ... [-output[]=<file> ...] [options]
```

There is no subcommand. The original's `run` and `-compile` are gone, since the program name already says it:
`raxon_rax -compile a.rax` becomes `compile a.rax`. `-compile` and `-tokenize` give `unknown option`.

## Arguments and options

| Argument | Meaning |
|---|---|
| `<file>` | The first plain argument: the template (if no `-input` was given). A file that ends in `.json` is read as the output of [`tokenize`](../tokenize/main.rs.md); any other extension is a template. |
| `[output]` | The second plain argument: the file to write to (if no `-output` was given). Without it, the output goes to stdout. |
| `-input=<file>` | The input file, as an option. May be given **once**. |
| `-input[]=<file>` | One of several input files. Repeat it for each file (at most 1024). |
| `-output=<file>` | The output file, as an option. May be given **once**. |
| `-output[]=<file>` | One of several output files, matched to the inputs in order (at most 1024). |
| `-functions=<dir>` | A folder with [function files](functions.md). May be given **once**. The folder `Function` next to the input is always searched too, last. |
| `-functions[]=<dir>` | One of several folders, searched in order (at most 20000, see `-limit.functions=`). |
| `-data=<file.json>` | The [data file](#the-data-file), for every input. May be given **once**. |
| `-data[]=<file.json>` | One of several data files. One is used for every input; several need exactly one per input, in order (at most 1024). |
| `-set=<name>=<value>` | A variable for the template. May be given **once**. |
| `-set[]=<name>=<value>` | One of several variables (at most 20000, see `-limit.set=`). |
| `-limit.stack.size=<size>` | The stack size: bytes, or a number with a `K`, `M` or `G` suffix. At least `1M`. Without it: 32 MB (256 MB in a debug build). |
| `-limit.string.size=<size>` | The largest string, array or output, written the same way. At least `1K`; may be given **once**. Without it: 256 MB. |
| `-limit.call.depth=<number>` | How deep functions and `require` may call each other: `1` to `100000`; may be given **once**. Without it: 4096. |
| `-limit.functions=<number>` | How many `-functions[]=` are accepted: `1` to `1000000`; may be given **once**. Without it: 20000. |
| `-limit.set=<number>` | The same for `-set[]=`. |

Rules:

- Options and plain arguments can come in **any order**.
- Plain arguments fill whatever the options left open: first the input, then the output. A third one is an error.
- The forms `-name=` and `-name[]=` of one option can't be mixed.
- With several inputs, give **no** output (everything goes to stdout, one after the other) or **exactly one output per input**.
- An output file can't be one of the input or data files, and two inputs can't write to the same output. Paths are compared
  after resolving them, so `a.txt`, `./a.txt` and a link to it count as the same file.
- Any other argument that starts with `-` (and is longer than just `-`) is an error: `unknown option`.

### Values of `-set`

| Written | Is |
|---|---|
| `-set=n=5`, `-set=n=1.5` | A number. |
| `-set=n=true`, `false`, `null` | A boolean or null. |
| `-set=n=abc`, `-set=n=inf` | Text. |
| `-set=n=` | An empty text. |
| `-set=user.name=Ada` | A key in an object: `$user.name`. At most 1000 parts. |
| `-set=n=a=b` | The text `a=b`: only the first `=` separates. |

An empty value followed by a plain argument is an error, because `-set=a= 5` without quotes would otherwise write to a file `5`.
Write `"-set=a= 5"`.

## The data file

A JSON object. The template reads it with `config('app.name')`. Two entries have a meaning for the program itself:

```json
{
    "app": { "name": "Raxon" },
    "block": ["script", "style"],
    "limit": { "steps": 1000000 }
}
```

`block` names the functions that are used as a [block](template.md#blocks-of-your-own): a list, or an object to use another function,
such as `{"css": "html.style"}`.

### Limits in the data file

| Entry in `limit` | Meaning | Default |
|---|---|---|
| `"stack": {"size": "64M"}` | As `-limit.stack.size=` | 32 MB |
| `"string": {"size": "1M"}` | As `-limit.string.size=` | 256 MB |
| `"call": {"depth": 500}` | As `-limit.call.depth=` | 4096 |
| `"expression": {"depth": 128}` | How deep one expression may nest, `1` to `100000`. No option. | 1024 |
| `"steps": 1000000` | How many tags and loop rounds one run may take. No option. | 5000000 |

An option wins from the data file. An unknown entry in `limit` is an error.

## Output

The output is written exactly as the template made it, with no newline added. An existing file is replaced.

With several inputs, each one is run and written before the next one starts. The **first** error stops the program: the outputs
of the inputs before it are already written, the failed one writes nothing.

If stdout is closed early (`compile big.rax | head -1`), the program exits quietly with code 141 instead of panicking.

## Examples

```sh
# to the screen
compile Input/Rax/Modifier.rax

# into a file, with configuration
compile Input/Rax/Example.rax Example.html -data=Input/Rax/Example.config.json

# with the external functions of this project
compile page.rax -functions=/Application/Rust/compile/Function

# several variables
compile page.rax -set[]=title=Home -set[]=user.name=Ada

# several files at once, one output each, one data file for both
compile -input[]=a.rax -input[]=b.rax -output[]=a.html -output[]=b.html -data=config.json

# tokenize first, run later
tokenize page.rax page.json
compile page.json page.html
```

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Every input was run and written. |
| `1` | An error. The message is on stderr, starting with `error: `. |
| `2` | No input file was given. The usage text is printed on stderr. |
| `141` | stdout was closed by the reader (broken pipe). |

## Warnings

A warning goes to stderr. The template still runs, and the output and the exit code stay the same. There is one kind, with the text of PHP:

```
warning: page.rax: "continue" targeting switch is equivalent to "break". Did you mean to use "continue 2"? (line 5)
```

It is given for a `continue` that ends a [`switch`](template.md#switch), once for every place where it is written, also when that is never
reached. A function file, or a file of `require`, is only checked when it is used.
With the number in a variable, as in `continue $n`, there is no warning. Write `break` or `continue 2` to be rid of it.

## Error messages

Command line errors (exit code 1, each starting with `error: `):

| Message | Cause |
|---|---|
| `unknown option '<arg>'` | An argument starting with `-` that is not one of the options above. |
| `-input needs a file: -input=file or -input[]=file` | The option without `=`. Same for `-output`, `-data`, `-functions` (a directory) and `-set` (name=value). |
| `-input= needs a file` / `-input[]= needs a file` | Nothing after the `=`. |
| `-input= and -input[]= cannot be mixed` | Both forms used. |
| `-input= was given twice; use -input[]= for several files` | `-input=` repeated. |
| `-input accepts at most 1024 files` | Too many. For `-functions` and `-set` the message names the option that raises it. |
| `unexpected argument '<arg>'` | A third plain argument, or one when input and output were already given. |
| `-set= needs name=value, as in -set=name=value` | No `=` after the name. |
| `-set= needs a name before the =, without empty parts between dots: '…'` | Such as `-set==5` or `-set=a..b=5`. |
| `-set= name has more than 1000 parts` | |
| `-set=a= has an empty value and is followed by '5', …` | See [values of -set](#values-of--set). |
| `-limit.stack.size needs a size, e.g. -limit.stack.size=32M` | No `=`. Same for `-limit.string.size`. |
| `invalid stack size '<s>' (use bytes or a K, M or G suffix, e.g. 32M)` | Not a size. `string size` for the other option. |
| `stack size '<s>' is too small (minimum 1M)` / `… is too large` | Out of range. |
| `-limit.call.depth needs a number: -limit.call.depth=N` | No `=`. Same for `-limit.functions` and `-limit.set`. |
| `-limit.call.depth= needs a whole number from 1 to 100000, as in …` | Not a number, or out of range. |
| `-limit.call.depth= was given twice` | Repeated. Same for `-limit.functions=`, `-limit.set=` and `-limit.string.size=`. |
| `N input file(s) but M output file(s): give no output, or one per input (-output[]=)` | The counts don't match. |
| `N data file(s) but M input file(s): give one data file for all inputs, or one per input` | The counts don't match. |
| `output file '<f>' is given twice; each input needs its own output` | Two outputs are the same file. |
| `output file '<f>' is also the input file '<g>'; it would be overwritten` | Or the data file. |
| `<path>: a data file must be a json object ({...})` | The file holds another value. |
| `<path>: <system error>` | A file can't be read or written. |
| `cannot write to stdout: <system error>` | Writing failed for a reason other than a closed pipe. |
| `argument is not valid UTF-8: <arg>` | An argument (often a file name) is not valid UTF-8. |
| `'--set' is now '-set=name=value'`, `'--functions' is now '-functions=dir'` | The old names. |

A mistake in a data file is listed in [json.rs.md](json.rs.md#errors). Errors in or while running a template are in
[interp.rs.md](interp.rs.md#errors).

## Functions in this file

| Function | Line | What it does |
|---|---|---|
| `parse_scalar(text)` | 7 | The value of a `-set`. |
| `die(msg)` | 16 | Prints `error: <msg>` on stderr and exits with code 1. |
| `warn(warnings)` | 34 | Writes each warning to stderr. |
| `emit(text)` | 23 | Writes to stdout; exits with 141 on a broken pipe. |
| `USAGE` | 44 | The usage text. |
| `MAX_FILES` | 53 | 1024: the most values `-input`, `-output` and `-data` can take. |
| `MAX_MANY` | 55 | 20000: the same for `-functions` and `-set`, unless an option raises it. |
| `MAX_MANY_LIMIT` | 57 | 1000000: the highest number those two options accept. |
| `struct Files` | 60 | Collects the values of one option and remembers which form was used. |
| `Files::check_max()` | 99 | Errors when there are too many. |
| `Files::take(arg)` | 109 | Takes the argument if it is `-name=…` or `-name[]=…`. |
| `Files::add(value, is_array)` | 137 | Adds one value; enforces "once" for `=` and "no mixing". |
| `max_arg(…)` | 161 | Reads the number of a `-limit.…=` option. |
| `assign(...)` | 175 | Puts the plain arguments into input, then output. |
| `full_path(p)` | 194 | The absolute path, also for a file that doesn't exist yet. Used to compare paths. |
| `check_overwrites(...)` | 211 | Output must not be an input or data file; no output twice. |
| `check_counts(...)` | 240 | No outputs, or exactly one per input. |
| `struct RunOptions` | 252 | Everything needed to make an interpreter. |
| `RunOptions::interpreter(n)` | 263 | A new interpreter for input `n`. |
| `run(args)` | 283 | The whole command: read options, check, run each input, write. |
| `main()` | 439 | Reads the arguments (as UTF-8) and calls `run`. |
