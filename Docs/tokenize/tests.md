# tests/ — the test suite

```
tests/
├── tokenize_test.rs     the tests
├── Example.rax          the sample source (a copy of Input/Rax/Example.rax)
├── Example.json         the expected output for Example.rax
└── common/
    ├── mod.rs           makes json.rs usable from the tests
    └── json.rs          a small JSON reader (from the original compiler's src/json.rs), used to check the output
```

## Running

```sh
cd /Application/Rust/tokenize
~/.cargo/bin/cargo test                       # all tests
~/.cargo/bin/cargo test example_rax           # tests whose name contains "example_rax"
~/.cargo/bin/cargo test -- --nocapture        # show printed output
```

The tests are ported from the original compiler's tests: all of `rax_test.rs`, the compiler section of
`errors_test.rs`, and its `-tokenize` command line tests. On top of those, one test for each [bug fix](README.md#bug-fixes-compared-to-the-original).

## The tests

### Library: output shape (from `rax_test.rs`)

| Test | Checks |
|---|---|
| `example_rax_matches_example_json` | `tests/Example.rax` gives the same structure as the reference `tests/Example.json`. Key order, `#comment` keys and an array's `string` are ignored in the comparison. The reference is the tokenizer's own earlier output, so this catches changes; it doesn't prove that output right. |
| `json_output_roundtrips` | The JSON (pretty and compact) reads back to the same value. |
| `scalar_types` | String, int, negative int, float, `true`, `FALSE`, `null`. |
| `i64_extremes_and_overflow` | `9223372036854775807` is an int; one more is a float. |
| `nested_arrays_with_variables` | `[1, [true, $y], 'k' => 2.0]` gives 9 tokens, with the nested array inside. |
| `function_with_many_args` | `sum(1, 2.5, 'a,b', [1,2], max(3, 4))` has 5 arguments; the comma inside the string doesn't split. |
| `variable_forms` | `$a`, `!$a`, `$a++`, `$a += 2`, `(int)$a = '5'`. |
| `text_and_lines` | Text nodes, line keys and columns. |
| `errors` | A few inputs that must fail. |

### Library: error messages (from `errors_test.rs`)

| Test | Checks |
|---|---|
| `compile_file_missing` | The error names the missing file. |
| `compile_unterminated_tag` | `unterminated tag at line 2, column 3`, and the "string runs past the }}" message. |
| `compile_empty_tag` | `empty tag (line …, column …)`. |
| `compile_unterminated_string` | `unterminated`. |
| `compile_empty_variable_name` | `empty variable name`. |
| `compile_unclosed_paren_and_bracket` | `unclosed '(' after foo`, `unclosed '['`. |
| `compile_errors_carry_position` | Errors include `line 3, column 4`. |
| `nested_calls_and_arrays_are_capped_by_the_tokenizer` | 1100 nested calls, 1100 and 5000 nested arrays give `expression nested deeper than 1024 levels`. Compiling still works afterwards. |

### Command line

These run the built `tokenize` program.

| Test | Checks |
|---|---|
| `cli_no_arguments_prints_usage` | No input → usage text, exit code 2. |
| `cli_tokenize_compiles_to_json_on_stdout_or_into_a_file` | Same output as the library; `-tokenize` is rejected as an unknown option. `-compact` gives one line, in any position. Writing to a file prints nothing. Missing, bad and empty inputs fail with the right message. |
| `cli_limit_memory_sets_the_stack_size` | Every way to write a `-limit.memory=` size gives the same output; 1000 nested calls fail cleanly on 1 MB and work on 256 MB; missing, invalid, too small, too large and repeated sizes are errors. |
| `cli_limit_nesting_sets_the_nesting_limit` | 1500 nested calls or arrays fail by default and work with `-limit.nesting=2000`; a lower limit works; a too small stack is still an error; missing, invalid, out of range and repeated numbers are errors. |
| `cli_input_and_output_options` | `-input[]=` / `-output[]=` with several files; an output equal to the input; a count mismatch; unknown options (`-compakt`, `-compile`). |
| `cli_writes_nothing_when_a_later_input_fails` | Two inputs, the second one broken: an error, and the first output file isn't written either. |

### Bug fixes (new)

One test for each [bug fix](README.md#bug-fixes-compared-to-the-original). Each checks the fixed case, and that the
nearby cases that already worked still do.

| Test | Checks |
|---|---|
| `a_number_too_large_is_an_error_not_null` | `1e400`, `-1e400` and a 400-digit int give `number too large`; `1e308` and `99999999999999999999` still work. |
| `a_byte_order_mark_is_not_text` | A leading BOM is skipped and the columns start at 1; a BOM elsewhere is still text. |
| `a_dash_before_a_digit_is_a_subtraction_not_a_marker` | `{{total-1}}` and `{{a-}}` are expressions; `{{my-block}}` and `{{/my-block}}` are still markers. |
| `an_empty_argument_is_an_error` | `f(1,,2)`, `f(,1)`, `f(,)` and a nested `g(1, ,2)` fail; `f()`, `f( )` and `f(1, 2,)` work; commas inside strings and arrays don't count. |
| `an_assignment_without_a_value_is_an_error` | `$a = `, `$a .=`, `$r[] = ` fail; `$a++` and `$a == 1` still work. |
| `an_assignment_to_an_element_has_an_index` | `$data[$two] = 3`, several indexes, `[]=` after an index, `++` and a cast give a variable with `index`; reading or comparing an element is still an expression; plain variables have no `index`. |
| `modifiers_are_tokens_with_arguments` | `\|>name` and `\|>name:arg:arg` after a variable, method, element and parentheses, and in an assigned value, argument and array; strings holding `\|>` or `:` stay whole. |
| `a_modifier_argument_is_one_value` | Every kind of argument; an operator ends it; the `:` of a ternary isn't taken as an argument. |
| `a_broken_modifier_is_an_error` | No value, no name, no argument, or `(…)` instead of `:`. |
| `a_cast_must_be_a_type_name` | `(1)$a` and `!(1 + 2)$a = 3` fail; `(int)$a`, `(int) $a = 1` and `(1 + 2)` still work. |
| `a_word_does_not_end_in_a_dot` | `a. 1` is `a` `.` `1`; `a.b.c` and `html.target.create(1)` keep their dots. |
| `windows_line_endings_are_not_counted_as_text` | `ab\r\ncd` keeps `\r\n` in the text but has the same `length` and columns as `ab\ncd`. |
| `spaces_may_come_before_the_parenthesis_of_a_method` | `foo (1)`, `foreach ($list as $x)` and `1 + foo (2)` are methods; `$x as ($y)` and `true (1)` aren't; `and(2)` without a space still is. |
| `a_method_name_is_a_whole_name` | `1(2)`, `.(1)` and `a.(1)` are expressions; `_f(1)` and `\Ns\f(1)` are methods. |
| `a_marker_name_does_not_end_in_a_dot_or_backslash` | `{{a.}}`, `{{a\}}` and `{{a..b}}` aren't markers; `{{a.b}}` and `{{my-block.x}}` are. |
| `hex_octal_and_binary_integers` | `0x1F`, `0XfF`, `0o17`, `0b101`, `-0x10` and `0xFF_FF` are ints; past int64 it is a float; `0x`, `0b12`, `0x1G` and `0o8` fail. |
| `an_underscore_only_stands_between_digits` | `1_000`, `1.000_5` and `1_0.5e1_0` work; `1_`, `1__0`, `1_.5` and `1._5` fail. |
| `a_negative_number_may_start_with_a_dot` | `-.5` and `.5` are floats; in `$a -.5` the `-` is still a subtraction. |
| `a_leading_zero_makes_an_int_octal` | `0755` is 493, `-010` is -8, `0_17` is 15; past int64 it is a float; `0755.5` and `09e1` stay decimal; `089` fails. |
| `a_minus_after_an_increment_subtracts` | `$a++ -1`, `$a++-1` and `$a-- -1` have a `-` symbol; `$b * -1` is still the number `-1`. |
| `a_number_may_end_in_a_dot` | `1.` and `1.e3` are floats, also as a modifier argument; `1.'a'` and `1. $a` still join. |
| `a_power_goes_before_a_minus_sign` | `-2 ** 2` starts with a `-` symbol; `(-2) ** 2` and `2 ** -1` keep the negative number. |
| `bit_operators_can_assign` | `&=`, `\|=`, `^=`, `<<=`, `>>=` on a variable and an element, and as one symbol in an expression; `&`, `<<`, `<=`, `&&` stay the same. |
| `unbalanced_parentheses_are_an_error` | A `(` too many, and a `)` or `]` too many; parentheses in a string don't count. |
| `the_escaped_quote_hint_is_only_given_for_a_tag_that_runs_on` | No hint for `"\"}}"`; still a hint for `'C:\'}}`, also after a string that is fine; 20,000 such strings stay fast. |
| `a_dot_and_digits_after_a_cast_or_a_word_is_a_number` | `(int) .5` and `$a and .5` hold the number `0.5`; after `(1)`, `($a)`, `('int')` or another word the dot still joins. |
| `a_dot_after_a_number_that_ends_in_a_dot_joins` | `1. . 2` and `1..'x'` are `1.0`, a dot and a value. |
| `a_long_number_is_read_in_linear_time` | 60,000 digits followed by 60,000 times `.1` give an error within 3 seconds. |
| `not_equal_nullsafe_and_spread_are_one_symbol` | `<>`, `?->` and `...`; `?->` is part of a modifier's argument and doesn't start a ternary. |
| `comments_in_a_tag_are_skipped` | `/* … */`, `//` and `#` in every kind of tag, holding quotes, brackets and `}}`; `tag` and `length` keep them; in a string they are text. |
| `a_tag_with_only_a_comment_gives_no_node` | The text around it keeps the right lines and columns; `{{ }}` is still an error. |
| `a_comment_without_an_end_is_an_error` | The error names the `/*`; a quote in a comment starts no string; text and literal blocks have no comments. |
| `a_code_block_gives_the_nodes_of_tags` | The statements of a [code block](code.rs.md) give the same nodes as the same tags. |
| `a_code_block_has_positions` | `tag`, `line`, `length` and `column` of statements, also over two lines and after a comment. |
| `a_code_block_that_is_wrong_is_an_error` | Every error of a code block, with its position. |
| `a_switch_gives_nodes` | `switch`, `case`, `default` and the end of a `switch`. |
| `a_file_in_a_function_folder_is_code` | Its nodes and positions, a byte order mark, an empty file, and tags in it as an error; in another folder it is text. |
| `the_end_of_a_block_may_hold_a_comment` | `{{/code /* x */}}` and `{{/literal // x}}`, and what doesn't end a block. |

## Comparing with the original compiler

The tests don't run the original `raxon_rax`. Its source (`Input/Rust/rax`) is no longer in the project, so
comparing by hand needs a copy of the original that knows `-tokenize`:

```sh
diff <(raxon_rax -tokenize file.rax) <(tokenize file.rax)
```

Of the 17 `.rax` files in `Input/Rax`, 15 give identical output, pretty and compact. The two that differ are
`Input.rax` and `Require.rax`: they have Windows line endings, so the line break after the first tag now has `length` 0 instead of 1
([fix 8](README.md#bug-fixes-compared-to-the-original)). `Array.rax`, added later, differs too: `$data[$two] = 3` is now a
variable with an `index`, where the original gives an expression, and so does `Modifier.rax`: the original
gives the symbols `|` and `>` instead of `modifier` tokens. The other fixes only change input that used to give
wrong output, so a diff on such input is expected.

A random-input fuzz run (4,000 inputs built from `{{`, quotes, brackets, `$`, `.`, `-`, escapes, …) gave no
panics, and every successful run produced valid JSON.
