# src/search.rs — binary search in a sorted list

Two built-in functions, from the PHP traits `Array_Binarysearch_Record` and `Array_Binarysearch_List`:

| Function | Gives |
|---|---|
| `array.binarysearch.record($list, $target, $count = 0, $operator = '===')` | The index of the first match, or `false`. |
| `array.binarysearch.list($list, $target, $operator = '===', $count = 0, $limit = 0, $offset = 0)` | The indexes of all matches, in ascending order. |

Mind the order: `$count` comes **before** `$operator` in the first and **after** it in the second, as in PHP.

- `$count`: search only this many items from the start; 0 is the whole list.
- `$limit`, `$offset`: skip the first `$offset` matches and give at most `$limit`; 0 is no limit.

```rax
{{array.binarysearch.record([10, 20, 30], 20)}}                     → 1
{{array.binarysearch.record([10, 20, 30], 25)}}                     → false
{{array.binarysearch.list([10, 20, 20, 30], 20)}}                   → [1,2]
{{array.binarysearch.list([10, 20, 30, 40], [15, 35], '> <')}}      → [1,2]
{{array.binarysearch.list([10, 20, 30, 40], '20..40', '>=<')}}      → [1,2,3]
{{array.binarysearch.list(['ab', 'ac', 'b'], 'a', 'start')}}        → [0,1]
{{array.binarysearch.list([1, 2, 3, 4, 5], 2, '>=', 0, 2, 1)}}      → [2,3]
```

**The list must be sorted** in the order that `<` uses. For `start` that is by the lower case text, for `strictly-start` by the
text. The functions don't check it: with another order, matches are missed.

## Operators

| Operator | Name | Matches |
|---|---|---|
| `===` | `strictly-equal`, `strictly-exact` | The same type and value. |
| `==` | `equal`, `exact` | Loosely equal. |
| `!==` | `not-strictly-equal`, `not-strictly-exact` | |
| `!=` | `not-equal`, `not-exact` | |
| `>` | `greater-than`, `gt` | |
| `>=` | `greater-than-equal`, `gte` | |
| `<` | `lower-than`, `lt` | |
| `<=` | `lower-than-equal`, `lte` | |
| `> <` | `between` | Between two values, without them. The target is `[begin, end]` or `'begin..end'`. |
| `>=<` | `between-equals` | Between two values, with them. |
| — | `start` | The text starts with the target, in any case. |
| — | `strictly-start` | The text starts with the target. |

The other operators of the PHP class `Filter`, such as `in`, `partial` and `end`, give an error: their matches aren't next to
each other in a sorted list.

## How it works

In a sorted list the matches are one or two groups of neighbors. Two binary searches find the edges of a group, so even
a list of a million items needs about 20 steps per edge.

## Functions in this file

| Function | Line | What it does |
|---|---|---|
| `enum Op` | 18 | What to look for: an operator with its target. |
| `OPERATORS` | 46 | The list of operators in the errors. |
| `Op::new(operator, target)` | 51 | Reads an operator by its sign or name. |
| `range(target)` | 85 | The two values of a "between". |
| `cmp`, `lower`, `upper` | 100, 105, 109 | The order of two values, and the two edges of a group. |
| `prefix(…)` | 116 | The first characters of a text, for `start`. |
| `comparable(value)` | 123 | Whether a value has a place in the order. |
| `test(item, op)` | 128 | Whether one item matches. |
| `matches(list, op)` | 150 | The indexes that match, one by one. |
| `whole(value)` | 209 | A whole number from 0, for `$count`, `$limit` and `$offset`. |
| `searched(…)` | 228 | The part of the list to search. |
| `operator(…)` | 246 | The operator argument, `===` when it isn't given. |
| `record(args)` | 258 | `array.binarysearch.record`. |
| `list(args)` | 274 | `array.binarysearch.list`. |
