# tests/ — the test suite

```
tests/
├── errors_test.rs    errors, limits and the command line (133 tests)
├── interp_test.rs    the results of templates (58)
├── search_test.rs    binary search (15)
├── new_test.rs       what the original couldn't do (25)
└── Rax/              sample templates, copied from Input/Rax
```

Together 231 tests. The first three files are the tests of the original compiler, without those that only tested the tokenizer: these are
in [`Rust/tokenize`](../tokenize/tests.md).

## Running

```sh
cd /Application/Rust/compile
~/.cargo/bin/cargo test --release             # all tests, about 15 seconds
~/.cargo/bin/cargo test                       # the debug build, about a minute: other stack size, and checks for overflow
~/.cargo/bin/cargo test --test new_test       # one file
~/.cargo/bin/cargo test bit_operators         # tests whose name contains "bit_operators"
```

Run these also after a change in `Rust/tokenize` or `Rust/data`.

## The tests

### Errors: messages, limits and the command line (`errors_test.rs`)

| About | Tests |
|---|---|
| Tokenizer errors, with their position | `compile_unterminated_tag`, `compile_empty_tag`, `compile_unterminated_string`, `compile_empty_variable_name`, `compile_unclosed_paren_and_bracket`, `compile_errors_carry_position`, `a_variable_name_ends_before_a_dot_that_starts_an_operator`, `unicode_escape_errors`, `a_string_cannot_end_with_a_lone_backslash` |
| The JSON reader | `json_errors`, `json_valid_escapes_still_parse`, `json_rejects_what_is_not_json`, `json_surrogate_pairs_make_one_character`, `json_nesting_is_capped_instead_of_overflowing_the_stack`, `json_repeated_keys_and_control_characters` |
| Compiled JSON as input | `expr_bad_array_in_compiled_json`, `compiled_json_shape`, `compiled_json_variable_errors`, `deep_array_in_compiled_json_is_rejected_by_the_parser`, `deep_compiled_json_on_a_small_stack_is_an_error_not_a_crash` |
| Mistakes in an expression | `expr_unexpected_token`, `expr_unexpected_end`, `expr_ternary_and_paren`, `expr_error_inside_method_argument_and_array`, `power_modulo_and_short_ternary_errors` |
| Blocks and loops that are not right | `if_errors`, `stray_terminators`, `loop_terminator_errors`, `foreach_syntax_errors`, `for_syntax_errors`, `function_syntax_errors`, `declared_block_without_end`, `config_block_errors`, `foreach_needs_collection`, `block_call_errors`, `break_and_continue_outside_a_loop`, `literal_block_errors` |
| Calculations, casts and assignments | `division_and_modulo_by_zero`, `not_numeric`, `arith_unknown_operator`, `unknown_cast`, `errors_are_tagged_with_the_line`, `modulo_by_a_float_zero_says_modulo`, `array_assignments_in_a_template`, `inf_and_nan_are_not_numeric_strings`, `double_not_prints_a_boolean`, `increment_and_decrement_are_always_numeric`, `casts_with_spaces_and_in_any_case`, `append_errors`, `int_and_float_casts_of_non_numeric_text_are_errors`, `append_and_function_tag_errors` |
| Functions and `require` | `function_tag_outside_function_file`, `builtin_argument_errors`, `require_argument_errors`, `unknown_function`, `function_file_errors`, `function_search_path_errors`, `require_errors`, `run_file_errors`, `interpreter_usable_after_an_error`, `error_frames_list_only_the_innermost_five`, `require_recursion_hits_the_same_limit`, `a_reused_interpreter_loads_functions_from_the_new_directory` |
| Limits: nesting, calls, steps, stack and size | `step_limit_in_every_loop_kind`, `call_depth_limit_is_4096`, `nested_parentheses_are_capped_at_1024`, `long_operator_chains_are_capped`, `chains_and_nesting_add_up`, `nested_unary_and_casts_are_capped`, `nested_ternaries_are_capped`, `nested_calls_and_arrays_are_capped_by_the_tokenizer`, `nesting_budget_is_shared_between_calls_arrays_and_parentheses`, `deep_but_allowed_expression_runs_without_overflowing_the_stack`, `parse_size_accepts_bytes_and_suffixes`, `parse_size_errors`, `interpreter_stack_size_field`, `cli_stack_size_flag`, `cli_stack_size_errors`, `cli_stack_size_too_big_for_the_machine`, `config_limit_call_depth`, `config_limit_expression_depth`, `config_limit_does_not_leak_between_runs`, `config_limit_stack_size`, `config_limit_errors`, `cli_limits_from_the_data_file`, `config_limit_steps`, `config_limit_steps_errors`, `data_files_with_their_own_limits_apply_to_their_input_only`, `limit_functions_and_limit_set_change_the_count`, `a_stack_size_above_isize_max_is_too_large_not_negative`, `the_stack_size_flag_does_not_hide_a_broken_limit_config`, `cli_call_depth_flag`, `cli_call_depth_flag_errors`, `call_depth_override_in_the_library`, `nesting_too_deep_for_the_stack_is_an_error_not_a_crash`, `a_long_elseif_chain_does_not_nest`, `growing_strings_and_arrays_stop_at_the_string_size_limit`, `config_limit_string_size`, `cli_limit_string_size`, `comparing_values_built_from_shared_copies_ends` |
| Input, output, data and other options of the program | `cli_no_arguments_prints_usage`, `cli_compile_errors`, `cli_run_argument_errors`, `cli_run_errors_from_the_program`, `cli_success_paths_still_work`, `cli_reports_a_failed_interpreter_thread`, `cli_steps_from_the_data_file`, `cli_old_double_dash_names_are_rejected_with_a_hint`, `cli_functions_and_set_options`, `cli_compile_executes_to_stdout_or_into_a_file`, `input_option_single_file`, `input_array_runs_every_file_on_its_own_interpreter`, `first_failing_input_stops_the_rest`, `input_and_output_option_errors`, `one_data_file_is_used_for_every_input`, `several_data_files_match_the_inputs_in_order`, `data_file_count_must_match_the_input_count`, `data_option_errors`, `input_output_and_data_accept_at_most_1024_files`, `functions_and_set_use_the_equals_form`, `functions_and_set_follow_the_single_and_array_rules`, `functions_and_set_default_to_20000_values`, `max_flag_errors`, `a_data_file_must_be_a_json_object`, `a_set_name_cannot_be_empty`, `a_set_name_has_at_most_1000_parts`, `cli_set_words_stay_text`, `cli_argument_that_is_not_utf8`, `cli_output_must_not_overwrite_an_input_or_another_output`, `cli_empty_set_value_before_a_bare_argument`, `cli_set_values_as_the_readme_shows` |
| A closed pipe | `closing_the_pipe_early_is_quiet`, `a_reader_that_reads_everything_still_gets_everything` |

### Results: what a template gives (`interp_test.rs`)

| About | Tests |
|---|---|
| Values and how they print | `types_and_display`, `text_is_preserved`, `globals_can_be_preset`, `errors_have_lines`, `printing_as_the_readme_shows` |
| Calculating, joining and comparing | `arithmetic_and_precedence`, `int64_overflow_becomes_float`, `strings_and_concat`, `comparison_and_logic`, `loose_equality_of_arrays_and_objects`, `php8_string_comparison`, `spaceship_operator`, `arrays_are_ordered_as_in_php`, `booleans_and_null_compare_as_booleans`, `concatenation_binds_below_plus_and_minus`, `string_escapes`, `modulo_works_on_whole_numbers`, `increment_and_decrement_of_null_and_booleans`, `power_operator`, `short_ternary`, `unary_minus_as_php` |
| Variables, arrays and casts | `variables_and_operators`, `arrays_and_objects`, `cast_array_to_object`, `appending_with_dot_equals_is_in_place`, `a_named_key_on_an_array_keeps_its_items`, `append_with_empty_brackets`, `append_after_keys_that_are_not_indexes`, `int_cast_of_infinity_and_nan_is_zero`, `append_in_for_clauses`, `array_cast_as_in_php` |
| Copies are separate, and cheap | `a_copy_does_not_change_when_the_original_does`, `a_function_cannot_change_the_callers_value`, `foreach_works_on_a_snapshot`, `copies_are_cheap`, `deeply_nested_values_are_built_compared_written_and_dropped_without_recursion`, `strings_are_shared_too` |
| Choices, loops and white space | `control_flow`, `foreach_loops`, `for_loops`, `loops_inside_function_files_can_return`, `control_tag_lines_leave_no_whitespace`, `literal_blocks` |
| Functions, blocks, `require` and configuration | `functions_from_rax_files`, `default_function_dir_next_to_file`, `runs_compiled_json`, `require_and_config`, `require_with_data_has_its_own_variables`, `require_example_passes_data`, `recursion_limit`, `block_call_passes_rendered_body_as_content`, `blocks_declared_in_config`, `full_example_config_works`, `trim_as_php` |
| Whole templates from `tests/Rax` | `demo_program`, `example_rax_runs`, `example_rax_output_is_tight`, `example3_runs` |

### The binary search functions (`search_test.rs`)

| About | Tests |
|---|---|
| Every operator gives the same as looking at each item | `every_operator_matches_a_linear_scan`, `prefix_search_matches_a_linear_scan` |
| Called from a template, with all arguments | `record_and_list_from_rax`, `filter_operator_names_are_the_same_as_the_symbols`, `count_limit_and_offset_as_php_int` |
| The order of different types | `arrays_in_the_order_of_php`, `start_compares_the_lower_case_text`, `text_in_a_list_of_numbers`, `numeric_strings_sort_as_numbers`, `loose_equal_to_null_and_booleans`, `numbers_in_text_follow_the_language`, `booleans_and_null_in_the_list` |
| Errors, and a million items | `search_errors`, `a_million_items`, `targets_that_cannot_be_compared` |

### What the original couldn't do (`new_test.rs`)

| Test | Checks |
|---|---|
| `an_item_is_read_with_brackets` | Reading `$a[$k]`: lists, objects, texts, missing items and keys with a dot. |
| `an_element_is_assigned_with_brackets` | `$a[$k]… = v` and `[]`, with every operator, and in `for`. |
| `a_modifier_calls_a_function_with_the_value_before_it` | `|>` with arguments, in a row, with a function file, and its place among the operators. |
| `external_functions` | The files in `Function/`; `debug` writes the same as the JSON writer; without their folder they are unknown. |
| `return_with_a_value_in_parentheses` | `{{return ($a) . 'b'}}` and the like. |
| `a_function_has_a_return_type` | Every return type with values that fit and that don't, printed text, and types that aren't written right. |
| `a_function_can_have_argument_types` | Every argument type with values that fit and that don't, defaults, `$arguments`, and types that aren't written right. |
| `foreach_gives_whole_number_keys_as_int` | The type of the keys of an array with keys, as in PHP. |
| `stray_tags_and_functions_name_their_line` | `{{else}}`, `{{/if}}`, `{{elseif}}` and `function` in a wrong place. |
| `a_function_file_holds_one_function` | A second function in a file is an error with its line, in tags and code blocks; text and comments around one function are fine. |
| `a_void_function_prints_in_a_code_block` | What a `void` function prints, in a tag and a code block, also after `return`. |
| `bit_operators` | `&` `\|` `^` `<<` `>>` `~`, their assignments and their order. |
| `the_newer_tokenizer` | `<>`, `-2 ** 2`, comments, and `??=` that doesn't run its right side. |
| `compiled_json_of_the_newer_tokenizer_runs` | The new syntax, by way of JSON text. |
| `a_line_with_only_comments_is_removed` | Comment lines, also in blocks, with Windows line ends and from compiled JSON; other empty lines stay. |
| `a_code_block_runs_statements` | Every statement in `{{code}}`, comments, what prints and what doesn't, and between tags. |
| `a_switch_in_a_code_block` | Falling through, `default`, `==`, a `:` in a value, `break` and `continue` with loops, and `switch` as a function name in a tag. |
| `break_and_continue_with_a_number` | `break 2`, `continue 2` and higher in tags and code blocks, with a `switch` as a level, and every number that is wrong. |
| `break_and_continue_with_a_variable` | `break $break` with `$break = 5` in six loops, `continue` too, an item, another number each round, and values that are wrong. |
| `continue_in_a_switch_gives_a_warning` | The texts, once for every place, from function files and `require`, and on stderr. |
| `errors_in_a_code_block` | Errors name the right line, a missing `;` gets a hint, and very deep nesting is an error. |
| `a_function_file_is_code` | Function files without tags, in both kinds of folder. Tags in one, an open string, comment or `{`, and no function are errors with the right line. |
| `a_cast_gives_an_argument_its_type` | `square((int) '5')` works where `square('5')` is an error, also with a modifier and in a code block. |
| `the_new_sample_templates_run` | `Switch.rax`, `Array.rax`, `Modifier.rax` and `Config.rax` from `tests/Rax`. |
| `the_literal_tags_can_be_printed` | The three ways to print `{{/literal}}`. |
