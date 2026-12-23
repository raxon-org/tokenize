# The template language

A template is text with tags: `{{ … }}`. The text is printed as it is, and every tag is run. In the examples below, the part after
`→` is the output.

## Printing

```rax
{{1 + 2 * 3}} {{'a' . 'b'}} {{$none ?? 'nothing'}}      → 7 ab nothing
{{$name = 'Ada'}}Hello {{$name}}                        → Hello Ada
```

| Value | Prints as |
|---|---|
| null, or a variable that doesn't exist | nothing |
| boolean | `true` or `false` |
| int, float | the number; a float keeps its point (`1.0`) |
| array, object | JSON on one line |

A line that holds only tags that print nothing, such as `{{$a = 1}}`, `{{if(…)}}` or a comment, is removed. So this template:

```
one
{{$a = 1}}
two
{{/* a comment */}}
three
```

gives

```
one
two
three
```

Empty lines of the template itself stay.

## Values

How strings, numbers and arrays are written is described with the tokenizer: [strings](../tokenize/expr.rs.md),
[all token types](../tokenize/json-format.md). An array with keys is an **object**: `['name' => 'Ada']`. Comments are `/* … */`, `// …` and
`# …`, inside a tag.

## Variables

```rax
{{$a = 5}}{{$a += 2}}{{$a++}}{{$a}}                      → 8
{{$t = 'a'}}{{$t .= 'b'}}{{$t}}                          → ab
{{$a ??= 1}}{{$a ??= 2}}{{$a}}                           → 1
{{(int) $a = '7'}}{{json($a)}}                           → 7
{{$user.name = 'Ada'}}{{$user.name}} {{json($user)}}     → Ada {"name":"Ada"}
```

The operators are `=` `+=` `-=` `*=` `/=` `%=` `**=` `.=` `??=` `&=` `|=` `^=` `<<=` `>>=` `++` and `--`. An assignment is a tag of its
own: it can't be part of an expression. A copy of an array is separate: changing one doesn't change the other.

## Items in brackets

Read an item with `$a[$k]` or `$a.name`. When there is none, the result is null.

```rax
{{$a = [1, 2, 3]}}{{$a[0]}} {{$a.1}} {{$a[count($a) - 1]}}      → 1 2 3
{{$u = ['tags' => ['x', 'y']]}}{{$u['tags'][1]}}{{$u.tags[0]}}  → yx
{{$a = [1]}}{{$a[9] ?? 'none'}} {{[4, 5][1]}}                   → none 5
{{$s = 'abc'}}{{$s[0]}}{{$s[-1]}}                               → ac
```

Assign to an item with any operator, and add one with `[]`. What doesn't exist on the way becomes an array.

```rax
{{$a[] = 1}}{{$a[] = 2}}{{json($a)}}                            → [1,2]
{{$a['x']['y'] = 1}}{{$a['x']['y'] += 4}}{{json($a)}}           → {"x":{"y":5}}
{{$a['list'][] = 'one'}}{{json($a)}}                            → {"list":["one"]}
```

- An array whose keys are no longer 0, 1, 2, … becomes an object.
- A dot in a key separates two keys: with `$k = 'a.b'`, `$u[$k]` is `$u['a']['b']`
  ([why](../tokenize/data.md#a-dot-always-separates-keys)).
- `true` is the key `1` and `false` the key `0`. An array can't be a key.
- An item can't be set in a number, a text or `true`.

## Operators

From the weakest to the strongest:

| Operators | |
|---|---|
| `? :`, `?:` | Choice. `$a ?: $b` is `$a` when that is true. |
| `??` | The left value, or the right one when the left is null. |
| `\|\|` | Or |
| `&&` | And |
| `\|` | Bits: or |
| `^` | Bits: either |
| `&` | Bits: and |
| `==` `!=` `<>` `===` `!==` `<=>` | Equal. With `===` the type must be the same too. |
| `<` `<=` `>` `>=` | Order |
| `.` | Joins texts |
| `<<` `>>` | Moves bits |
| `+` `-` | `+` joins when one side is a text, also with a number in it |
| `*` `/` `%` | |
| `!` `-` `+` `~` and casts | Before a value |
| `**` | Power; `-2 ** 2` is `-4` |

`&&`, `||`, `??` and `? :` only run the side they need.

```rax
{{true ? 'yes' : 'no'}} {{0 ?: 'zero'}} {{null ?? 'default'}}   → yes zero default
{{12 & 10}} {{12 | 3}} {{1 << 4}} {{~5}} {{-2 ** 2}}            → 8 15 16 -6 -4
{{10 / 4}} {{10 / 5}} {{'5' + 1}} {{'5' * 2}} {{2 <=> 1}}      → 2.5 2 51 10 1
{{'5' == 5}} {{'5' === 5}} {{!0}}                               → true false true
```

**False** are null, `false`, `0`, `0.0`, `''`, `'0'` and an empty array or object.

## Casts

`(int)`/`(integer)`, `(float)`/`(double)`, `(string)`, `(bool)`/`(boolean)`, `(array)` and `(object)`.

```rax
{{(int) '42' + 1}} {{(float) 3}} {{(bool) ''}} {{json((array) 'a')}}   → 43 3.0 false ["a"]
```

`(string) true` is `1` and `(string) false` is `0`. A cast to a number of text that is no number is an error.

## Modifiers

`$a|>name:1:2` calls `name($a, 1, 2)`. Any [function](functions.md) can be used, and modifiers can follow each other. A modifier belongs to
the **one value** before it.

```rax
{{'Ada'|>upper}} {{[1, 2]|>json}} {{'ab'|>upper|>lower}}        → ADA [1,2] ab
{{'a' . 'b'|>upper}} {{('a' . 'b')|>upper}}                     → aB AB
```

## Choices and loops

```rax
{{$n = 5}}{{if($n > 9)}}big{{elseif($n > 3)}}medium{{else}}small{{/if}}                → medium
{{foreach(['a', 'b'] as $x)}}{{$x}};{{/foreach}}                                       → a;b;
{{foreach(['x' => 1, 'y' => 2] as $k => $v)}}{{$k}}={{$v}} {{/foreach}}                → x=1 y=2
{{for($i = 0; $i < 3; $i++)}}{{$i}}{{/for}}                                            → 012
{{$i = 3}}{{while($i > 0)}}{{$i}}{{$i--}}{{/while}}                                    → 321
{{for($i = 0;; $i++)}}{{if($i == 1)}}{{continue}}{{/if}}{{if($i > 3)}}{{break}}{{/if}}{{$i}}{{/for}}   → 023
```

- The key of `foreach` is an int when it is a whole number, as in PHP: also in an array with other keys.
- `foreach` works on the list as it was at the start. Null gives no rounds; a number or a text is an error.
- Each part of `for` can be left out.
- `{{break 2}}` ends two loops at once, and `{{continue 2}}` goes on with the next round of the second loop around it. Any whole number from 1
  works, up to the number of loops around the tag. A [`switch`](#switch) counts as one too.
- The number may be in a variable, which PHP doesn't allow: with `{{$break = 5}}`, `{{break $break}}` ends five loops. An item works too, as in
  `{{continue $n['up']}}`, but no other expression. It must be an int, and not more than the number of loops, when the tag is run.
- `{{return}}` outside a function stops the template; what it already printed stays.

## Blocks of your own

A call with a closing tag gives the text in between to the function, as `$content`:

```
{{box('red')}}Some {{$text}}{{/box}}
```

Without a `block` entry in the [`-data` file](main.rs.md#the-data-file), every call that has a closing tag is a block. With that entry, only
the names in it are, and those must always be closed.

## Code blocks

Between `{{code}}` and `{{/code}}` you write statements as in PHP, without `{{` and `}}`:

```
{{code}}
$total = 0;
foreach ([5, 10, 20] as $i => $price) {
    if ($price == 10) {
        continue;
    }
    $total += $price;       // comments work too
    echo $i, ': ', $price, "\n";
}
print 'Total: ' . $total;
{{/code}}
```

gives

```
0: 5
2: 20
Total: 25
```

- **Only `echo` and `print` print.** `echo` takes one or more values, `print` one. Anything else on its own, such as `$a;` or
  `f($a);`, prints nothing: write `echo f($a);`. Two calls do print: `require('file.rax');` what that file prints, and a function with the return
  type `void` what it prints itself.
- Values print as they do in a tag, so `echo true;` gives `true`.
- A statement ends with `;`. The last one before `{{/code}}` may go without.
- There are `if`, `elseif` or `else if`, `else`, `foreach`, `for`, `while`, [`switch`](#switch), `break`, `continue` and `return`.
  `do` and `if (…):` … `endif;` don't exist.
- `if`, `elseif`, `else`, `foreach`, `for`, `while` and `switch` always need `{` and `}`, also around one statement. In PHP they may be left out;
  here that is an error.
- Assignments, expressions, functions and modifiers are the same as in a tag, and so are the variables: what a block sets can be used
  after it.
- `{` and `}` must be closed in the same block, and there are no tags in it. The block may be in a loop or an `if` made of tags.
- `{{/code}}` in a string or in `/* … */` doesn't end the block. In a `//` or `#` comment it does.

```rax
{{code}}$a = 2; if ($a > 1) { echo 'more'; } else { echo 'less'; }{{/code}} {{$a}}     → more 2
{{foreach([1, 2, 3] as $x)}}{{code}}if ($x != 2) { echo $x, ';'; }{{/code}}{{/foreach}}   → 1;3;
{{code}}upper('a'); print upper('b');{{/code}}                         → B
```

A [function file](functions.md#writing-your-own) is always written this way, without `{{code}}` and `{{/code}}`.

### switch

```
{{code}}
switch ($size) {
    case 'S':
    case 'M':
        echo 'small';
        break;
    case 'L':
        echo 'large';
        break;
    default:
        echo 'unknown';
}
{{/code}}
```

- As in PHP, it runs from the first `case` that is equal (as with `==`) up to a `break`. Without a `break` it goes on into the next `case`.
- `default` is used when no `case` is equal. It may be in any place, once.
- The value of a `case` can be any expression. A modifier with arguments must be in parentheses there: `case ($a|>name:1):`.
- `continue` does the same as `break`, as in PHP: it ends the `switch`, not the round of a loop around it. That is probably a mistake, so it gives
  a [warning](main.rs.md#warnings). `continue 2` goes on with the next round of the loop around the `switch`, and `break 2` ends that loop.
- There is no `switch` tag: it only works in a code block.

```rax
{{code}}switch (2) { case 1: echo 'a'; case 2: echo 'b'; case 3: echo 'c'; break; default: echo 'd'; }{{/code}}   → bc
{{code}}switch (true) { case 5 < 3: echo 'less'; break; case 5 > 3: echo 'more'; break; }{{/code}}                → more
{{code}}foreach ([1, 2, 3] as $x) { switch ($x) { case 2: continue 2; default: echo $x; } echo ';'; }{{/code}}   → 1;3;
{{code}}foreach ([1, 2, 3] as $x) { switch ($x) { case 2: break 2; default: echo $x; } echo ';'; }{{/code}}      → 1;
```

## Text as it is

Nothing between `{{literal}}` and `{{/literal}}` is run:

```rax
{{literal}}{{$a}} stays{{/literal}}          → {{$a}} stays
{{'{{/literal}}'}}                           → {{/literal}}
```

The block ends at the **first** `{{/literal}}`, also when that is in quotes. To print that tag inside a block, close the block, print it
as above, and open the block again.
