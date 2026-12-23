# Functions

A function is called as `{{name(1, 2)}}`, in an expression, or as a [modifier](template.md#modifiers). A name can hold dots.
The program looks for it in this order:

1. the built-in functions;
2. `name.rax` in the folders of `-functions=` or `-functions[]=`, in the order given;
3. `name.rax` in the folder `Function` next to the input file.

So a file with the name of a built-in function is never used. An unknown name gives `unknown function 'name' (line N)`.

## Built-in functions

| Function | Gives |
|---|---|
| `count($a)` | The number of items of an array or object; 0 for anything else. |
| `length($a)` | The number of characters of a text, or of items of an array or object. |
| `upper($text)`, `lower($text)` | The text in capitals or small letters, also for letters such as `é`. |
| `json($a)` | The value as JSON on one line. |
| `type($a)` | `null`, `boolean`, `int`, `float`, `string`, `array` or `object`. |
| `config($name)` | A value of the [`-data` file](main.rs.md#the-data-file), such as `config('app.name')`; null when there is none. |
| `require($file)` | Runs another file in this place, with the same variables. |
| `require($file, $data)` | The same, but the file only sees the variables in the object `$data`. |
| `array.binarysearch.record(…)`, `array.binarysearch.list(…)` | Find items in a sorted list: see [search.rs.md](search.rs.md). |

They want exactly these arguments: one too many is an error. The path in `require` is relative to the folder of the input
file, also inside a file that was itself required.

```rax
{{count([1, 2, 3])}} {{count('text')}} {{length('héllo')}}      → 3 0 5
{{upper('héllo')}} {{type(1.0)}} {{json(['a' => null])}}        → HÉLLO float {"a":null}
```

## External functions

These are not in the program: they are files in `Rust/compile/Function`. Copy them to the folder `Function` next to your
template, or give their folder with `-functions=`.

| Function | Gives |
|---|---|
| `string.to.upper($text)`, `string.to.lower($text)` | The same as `upper` and `lower`. |
| `string.concat($a, $b, …)` | All arguments joined, as `.` does. |
| `trim($text)` | The text without the spaces, tabs, line ends, NUL characters and vertical tabs around it, as in PHP. |
| `day.type(int\|string $day)` | `workday`, `almost weekend`, `weekend` or `unknown day`, for an English name in any case or a number from 1 (Monday) to 7. An example of [`switch`](template.md#switch). |
| `debug($a, …)` | Every argument as JSON over several lines. Text has quotes, so `'5'` and `5` look different. |
| `debug.value($value, $indent = '')` | One value as `debug` shows it. The lines after the first start with `$indent`. |

`debug` uses `debug.value`: copy both files.

```rax
{{string.to.upper('abc')}} {{string.concat('a', 1, true)}} [{{trim('  a b ')}}]      → ABC a1true [a b]
{{debug('5')}} {{debug(5)}} {{debug(null)}}                                          → "5" 5 null
{{day.type('Sunday')}} {{day.type(5)}} {{day.type('x')}}                                       → weekend almost weekend unknown day
```

## Sample functions

Small functions to learn from, used by the sample templates. They are in `Rust/compile/tests/Rax/Function`, and
those of the demo in `Rust/compile/tests/Rax/Demo/Function`. Copy the ones you want to use, as above.

| Function | Gives |
|---|---|
| `badge(string $label = 'info')` | A [block](template.md#blocks-of-your-own): its text as `[LABEL: text]`. |
| `clamp(int\|float $value, int\|float $min, int\|float $max)` | `$value`, but not below `$min` or above `$max`. |
| `html.target.create(string $tag, array $attribute = [])` | An object with `tag`, `attribute` and `selector`, such as `form[name="login"]`. |
| `join(array $list, string $separator = ', ')` | The items as one text, with `$separator` in between. |
| `script(string $type = 'text/javascript')` | A block: its text in a `<script>` tag with that `type`. |
| `square(int\|float $n)` | `$n * $n`. |
| `total(array $list)` | The sum of the items; 0 for an empty list. |
| `fib(int $n)` | Demo: the Fibonacci number `$n`. An example of a function that calls itself. |
| `greet(string $name, string $greeting = 'Hello')` | Demo: `Hello, Ada!`. |
| `max(int\|float $a, int\|float $b)` | Demo: the larger of two values. |
| `sum(int $n)` | Demo: 1 + 2 + … + `$n`. An example of `while`. |

```rax
{{badge('new')}}hi{{/badge}} {{clamp(12, 1, 10)}} {{join([1, 2, 3])}} {{join(['a', 'b'], '-')}}      → [NEW: hi] 10 1, 2, 3 a-b
{{$form = html.target.create('form', ['name' => 'login'])}}{{$form.selector}}                  → form[name="login"]
{{script('module')}}run(){{/script}}                                                           → <script type="module">run()</script>
{{square(1.5)}} {{total([1, 2, 3])}} {{fib(10)}} {{greet('Ada')}} {{max(3, 7)}} {{sum(100)}}            → 2.25 6 55 Hello, Ada! 7 5050
```

## Writing your own

One function per file, a second one is an error; the **file name** is the function's name. `Function/greet.rax`:

```
function(string $name, string $greeting = 'Hello'): string {
    return $greeting . ', ' . $name . '!';
}
```

A function file is code from start to end: statements as in a [code block](template.md#code-blocks), but without `{{code}}` and `{{/code}}`.
Those two, and any other tag, are an error in it. The function has no name between `function` and `(`.

- `{{greet('Ada')}}` gives `Hello, Ada!`.
- A parameter without a default must be given: `missing argument $name for greet()`. Extra arguments are ignored; `$arguments`
  is the list of all of them.
- A function has its own variables. It doesn't see those of the template, and can't change them.
- An argument can have a [type](#argument-types): `string $name`.
- The [return type](#return-types) after the parentheses is **required**.
- It gives the value of `return …;`. Without a `return` it gives the text it printed with `echo` and `print`.
- It can call itself and other functions, 4096 levels deep (`-limit.call.depth=`).
- Called with a closing tag, `{{box('red')}} … {{/box}}`, it is a [block](template.md#blocks-of-your-own): the text in between is in
  `$content`.
- A file is read once per run.

### Argument types

A type in front of an argument is optional, as in PHP: `function(string $name, ?int $age = null, $rest = []): string { … }`. An argument
without a type takes everything.

The names are those of the [return types](#return-types), except `void`; `?int` and `int|string` work too.

- Another type is an error: `greet() expects string for $name, not int (line 3)`. The line is that of the call.
- Nothing is converted: the text `'5'` is no `int`. The one exception is an int for `float`, which becomes a float, as in PHP.
- A default has to fit too. For `null` write `?int $age = null`; with `int $age = null` a call without `$age` is an error.
- Extra arguments, which are only in `$arguments`, have no type.

A [cast](template.md#casts) gives a value the type that is asked for. With the sample function `square(int|float $n)`:

| Template | Result |
|---|---|
| `{{square('5')}}` | error: `square() expects int\|float for $n, not string (line 1)` |
| `{{square((int) '5')}}` | `25` |
| `{{type(square((int) '5'))}}` | `int` |
| `{{square((int) '-5')}}` | `25` |
| `{{square((float) '1.5')}}` | `2.25` |
| `{{$a = '5'}}{{square((int) $a)}} {{type($a)}}` | `25 string`: `$a` itself stays text |
| `{{square((int) '5' + 1)}}` | `36`: the cast is only for `'5'` |
| `{{code}}echo square((int) '5');{{/code}}` | `25` |
| `{{((int) '5')\|>square}}` | `25` |
| `{{(int) '5'\|>square}}` | error: `square() expects int\|float for $n, not string (line 1)`. A [modifier](template.md#modifiers) takes the one value before it, so the cast needs parentheses. |
| `{{square((int) 'abc')}}` | error: `'abc' is not numeric (line 1)`. PHP gives 0. |

### Return types

The type comes after the parentheses, as in PHP: `function($a): string { … }`. A function without one gives an error when it is first
called.

| Type | Allows |
|---|---|
| `string` | Text. |
| `int` or `integer` | A whole number. |
| `float` or `double` | A number with a point; an int becomes one. |
| `bool` or `boolean` | `true` or `false`. |
| `null` | Only null. |
| `array` | A list or an array with keys. |
| `object` | Only an array with keys. |
| `mixed` | Everything. |
| `void` | No value: only `return;` without one. What the function prints still appears, also as `f();` in a [code block](template.md#code-blocks). |
| `?int` | The type or null. |
| `int\|float` | One of several types. |

- Another type is an error: `greet() must return string, not int (line 3)`. The line is that of the call.
- Nothing is converted: the text `'5'` is no `int`. The one exception is an int for `float`, which becomes a float, as in PHP.
- Without `return` the value is the printed text, so that needs `string`. If only white space was printed, it is an empty text, or
  null when the type allows null.
