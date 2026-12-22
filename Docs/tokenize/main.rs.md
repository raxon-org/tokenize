# src/main.rs — the `tokenize` program

The command line program. It reads the arguments, works out the input and output files, tokenizes each input
with [`compile_file`](parser.rs.md), and writes the JSON to a file or to stdout.

## Synopsis

```
tokenize <input.rax> [output.json] [-compact] [-limit.memory=<size>] [-limit.nesting=<number>]
tokenize -input=<file> [-output=<file>] [-compact] [-limit.memory=<size>] [-limit.nesting=<number>]
tokenize -input[]=<file> -input[]=<file> ... [-output[]=<file> ...] [-compact] [-limit.memory=<size>] [-limit.nesting=<number>]
```

## Commands

The program is called `tokenize` and does one thing: tokenize the input files. There is no subcommand or mode
option:

```sh
tokenize Example.rax
```

The original compiler's `-tokenize` option is gone, since the program name already says it. `raxon_rax -tokenize a.rax`
becomes `tokenize a.rax`, and `tokenize -tokenize a.rax` gives `unknown option '-tokenize'`.
The original compiler's other commands (`run`, `-compile`) are not part of this program either. `-compile` gives
`unknown option '-compile'`.

## Arguments and options

| Argument | Meaning |
|---|---|
| `<input.rax>` | The first plain argument: the file to tokenize (if no `-input` was given). Any extension works (`.rax`, `.tpl`, `.js`, …). |
| `[output.json]` | The second plain argument: the file to write the JSON to (if no `-output` was given). Without it, the JSON goes to stdout. |
| `-input=<file>` | The input file, as an option. May be given **once**. |
| `-input[]=<file>` | One of several input files. Repeat it for each file (at most 4096). |
| `-output=<file>` | The output file, as an option. May be given **once**. |
| `-output[]=<file>` | One of several output files, matched to the inputs in order (at most 4096). |
| `-compact` | Write the JSON on one line. Without it, the JSON is pretty-printed with 4-space indentation, like PHP's `JSON_PRETTY_PRINT`. |
| `-limit.memory=<size>` | The stack size of the [tokenizer thread](stack.rs.md): bytes, or a number with a `K`, `M`, `G` or `T` suffix (`64M`, `1g`, `2048KB`). At least `1M`; may be given **once**. Without it: 32 MB (256 MB in a debug build). |
| `-limit.nesting=<number>` | How deep calls and arrays may [nest](expr.rs.md#nesting-limit-and-stack-guard) in one tag: a whole number from `1` to `100000`; may be given **once**. Without it: 1024. |

`-limit.memory` only sets the stack, which is what deeply nested calls and arrays use. It is not a limit on the total memory
of the program, it doesn't raise the nesting limit (`-limit.nesting` does), and it doesn't make tokenizing faster.

With a high `-limit.nesting`, input that really nests that deep gets expensive: every level repeats the text of the
levels inside it, so twice the depth gives four times the JSON. In a release build 10,000 nested calls take about 2
seconds and give 150 MB of compact JSON. If the stack runs out first, the error says to raise `-limit.memory`.

Rules:

- Options and plain arguments can come in **any order**. `-compact` can be first, last, or in between.
- Plain arguments fill whatever the options left open: first the input, then the output.
  `tokenize -input=a.rax b.json` writes to `b.json`.
- A third plain argument is an error (`unexpected argument`).
- `-input=` and `-input[]=` can't be mixed. The same goes for `-output=` and `-output[]=`.
- With several inputs, give **no** output (everything goes to stdout, one JSON document after another) or
  **exactly one output per input**.
- An output file can't be one of the input files, and two inputs can't write to the same output. Paths are
  compared after resolving them, so `a.json`, `./a.json` and a link to it count as the same file.
- Any other argument that starts with `-` (and is longer than just `-`) is an error: `unknown option`.
  A lone `-` is treated as a file named `-`. It does **not** mean stdin.

## Output

| Destination | What is written |
|---|---|
| stdout | the JSON followed by a newline |
| a file | the JSON with **no** trailing newline (an existing file is replaced) |

With several inputs, all of them are tokenized, in order, before anything is written. The **first** error stops the
program, so when an input can't be read or tokenized, no output is written at all. Only an error while writing (a full
disk, for example) can leave the outputs written before it on disk.

If stdout is closed early (`tokenize big.rax | head -1`), the program exits quietly with code 141
instead of panicking.

The format of the JSON is described in [json-format.md](json-format.md).

## Examples

```sh
# pretty JSON to the screen
tokenize Input/Rax/Example.rax

# into a file
tokenize Input/Rax/Example.rax Example.json

# one line, into a file
tokenize -input=Input/Rax/Example.rax -output=Example.json -compact

# several files at once, one output each
tokenize -input[]=a.rax -input[]=b.rax -output[]=a.json -output[]=b.json

# with a 64 MB stack
tokenize Input/Rax/Example.rax -limit.memory=64M

# allow 5000 levels of nesting
tokenize Input/Rax/Example.rax -limit.nesting=5000

# several files, all to stdout
tokenize -input[]=a.rax -input[]=b.rax -compact
```

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Every input was tokenized and written. |
| `1` | An error. The message is on stderr, starting with `error: `. |
| `2` | No input file was given. The usage text is printed on stderr. |
| `141` | stdout was closed by the reader (broken pipe). |

## Error messages

Command line errors (exit code 1, each starting with `error: `):

| Message | Cause |
|---|---|
| `unknown option '<arg>'` | An argument starting with `-` that is not one of the options above. |
| `-input needs a file: -input=file or -input[]=file` | `-input` or `-input[]` written without `=file`. Same for `-output`. |
| `-input= needs a file` / `-input[]= needs a file` | Nothing after the `=`. |
| `-input= and -input[]= cannot be mixed` | Both forms used. |
| `-input= was given twice; use -input[]= for several files` | `-input=` repeated. |
| `-input accepts at most 4096 files` | More than 4096 `-input[]=` (same for `-output`). |
| `-limit.memory needs a size, e.g. -limit.memory=64M` | `-limit.memory` without a size. |
| `-limit.memory= was given twice` | `-limit.memory=` repeated. |
| `invalid memory size '<s>' (use bytes or a K, M, G or T suffix, e.g. 64M)` | Not a whole number with an optional suffix. |
| `memory size '<s>' is too small (minimum 1M)` / `… is too large` | Below 1 MB, or more than an address can hold. |
| `-limit.nesting needs a number, e.g. -limit.nesting=2048` | `-limit.nesting` without a number. |
| `-limit.nesting= needs a whole number from 1 to 100000, as in -limit.nesting=2048` | Not a whole number, or out of range. |
| `-limit.nesting= was given twice` | `-limit.nesting=` repeated. |
| `unexpected argument '<arg>'` | A third plain argument, or a plain argument when both input and output were already given. |
| `N input file(s) but M output file(s): give no output, or one per input (-output[]=)` | Output count doesn't match the input count. |
| `output file '<f>' is given twice; each input needs its own output` | Two outputs are the same file. |
| `output file '<f>' is also the input file '<g>'; it would be overwritten` | An output is one of the inputs. |
| `<path>: <system error>` | The input can't be read, or the output can't be written (for example, a directory was given as output). |
| `cannot write to stdout: <system error>` | Writing to stdout failed for a reason other than a closed pipe. |
| `argument is not valid UTF-8: <arg>` | An argument (often a file name) is not valid UTF-8. |

Tokenizer errors (also exit code 1), such as `unterminated tag at line 2, column 3`, are listed in
[parser.rs.md](parser.rs.md#errors) and [expr.rs.md](expr.rs.md#errors).

## Functions in this file

| Function | Line | What it does |
|---|---|---|
| `die(msg)` | 6 | Prints `error: <msg>` on stderr and exits with code 1. |
| `emit(text)` | 13 | Writes to stdout; exits with 141 on a broken pipe. |
| `USAGE` | 23 | The usage text. |
| `MAX_FILES` | 29 | 4096: the most values `-input` and `-output` can take. |
| `MAX_NESTING` | 31 | 100000: the highest number `-limit.nesting=` accepts. |
| `struct Files` | 34 | Collects the values of one option (`-input` or `-output`) and remembers which form was used. |
| `Files::take(arg)` | 59 | Takes the argument if it is `-name=…` or `-name[]=…`. |
| `Files::add(value, is_array)` | 82 | Adds one file; enforces "once" for `=` and "no mixing". |
| `Files::check_max()` | 52 | Errors when more than 4096 files were given. |
| `assign(...)` | 105 | Puts the plain arguments into input, then output. |
| `full_path(p)` | 124 | The absolute path, also for a file that doesn't exist yet. Used to compare paths. |
| `check_overwrites(...)` | 141 | Output must not be an input; no output twice. |
| `check_counts(...)` | 170 | No outputs, or exactly one per input. |
| `tokenize(args)` | 182 | The whole command: read options, check, compile each input, write. |
| `main()` | 251 | Reads the arguments (as UTF-8) and calls `tokenize`. |
