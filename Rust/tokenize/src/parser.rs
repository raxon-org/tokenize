//! `.rax` source -> JSON structure (keyed by line number; each line holds tag and text nodes).
use crate::code::{self, Place};
use crate::expr::*;
use crate::value::Value;

pub fn compile_file(path: &str) -> Result<Value, String> {
    compile_file_with(path, &Options::default())
}

/// What `compile_file_with` can change.
#[derive(Debug, Clone)]
pub struct Options {
    /// Stack of the tokenizer thread, in bytes (see `parse_size`).
    pub stack_size: usize,
    /// Deepest nesting of calls and arrays in one tag.
    pub nesting: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            stack_size: crate::stack::STACK_SIZE,
            nesting: MAX_EXPR_DEPTH,
        }
    }
}

/// `compile_file` with other limits.
pub fn compile_file_with(path: &str, options: &Options) -> Result<Value, String> {
    let src = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let is_function = is_function_file(path.as_ref());
    crate::stack::with_stack(options.stack_size, || {
        set_expr_limit(options.nesting); // the limit is per thread: this is the thread that tokenizes
        if is_function {
            compile_function_here(&src)
        } else {
            compile_inner(&src)
        }
    })
}

/// Whether `path` is in a folder named `Function`: such a file holds a function, so it is code (see `compile_function_here`).
pub fn is_function_file(path: &std::path::Path) -> bool {
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => std::path::Path::new("."),
    };
    dir.canonicalize()
        .is_ok_and(|d| d.file_name().is_some_and(|n| n == "Function"))
}

/// Compiles on a thread with a large stack, so the nesting cap (1024 levels by default) is safe on any caller thread.
pub fn compile(source: &str) -> Result<Value, String> {
    crate::stack::with_big_stack(|| compile_inner(source))
}

/// Compiles on the current thread, with the limit of `expr::set_expr_limit` and the guard of `expr::guard_stack`. For a
/// program that runs the tokenizer on a thread of its own; `compile` is the safe choice on any other thread.
pub fn compile_here(source: &str) -> Result<Value, String> {
    compile_inner(source)
}

/// `compile_here` for a function file: all of it is code, as if it were between `{{code}}` and `{{/code}}`.
pub fn compile_function_here(source: &str) -> Result<Value, String> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let c: Vec<char> = source.chars().collect();
    let mut out = vec![];
    for (line, node) in code::file_nodes(&c)? {
        push(&mut out, line, node);
    }
    Ok(by_line(out))
}

pub(crate) fn compile_inner(source: &str) -> Result<Value, String> {
    // a UTF-8 byte order mark (saved by some Windows editors) is not text: it would show up in the first text node
    // and shift every column on line 1
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let c: Vec<char> = source.chars().collect();
    let mut out: Vec<(usize, Vec<Value>)> = vec![];
    let (mut i, mut line, mut col) = (0usize, 1usize, 1usize);
    let mut text = String::new();
    let (mut tl, mut tc) = (1usize, 1usize);
    // inside `{{literal}} ... {{/literal}}`: where the closing tag starts; everything before it is text
    let mut literal_end: Option<usize> = None;
    while i < c.len() {
        if literal_end == Some(i) {
            literal_end = None;
        }
        if c[i] == '{' && c.get(i + 1) == Some(&'{') && literal_end.is_none() {
            flush_text(&mut out, &mut text, tl, tc, false);
            let end = find_tag_end(&c, i + 2).ok_or_else(|| unterminated_tag(&c, i, line, col))?;
            let tag: String = c[i..end + 2].iter().collect();
            let (sl, sc) = (line, col);
            for &ch in &c[i..end + 2] {
                if ch == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
            }
            let info = TagInfo {
                tag: tag.clone(),
                line: sl,
                length: end + 2 - i,
                start: sc,
                end: col,
            };
            let inner = without_comments(&c[i + 2..end]);
            // a tag that holds only a comment gives no node
            if inner.len() < end - i - 2 && inner.iter().all(|x| x.is_whitespace()) {
                i = end + 2;
                continue;
            }
            let kind = parse_tag(&inner, &info).map_err(|e| {
                let mut m = format!("{e} (line {sl}, column {sc})");
                // `{{'C:\'}} it's {{1}}`: the escaped quote kept the string open past `}}` until a later quote closed it
                let inner: String = inner.iter().collect();
                if let Some(q) = runaway_quote(&inner, &info) {
                    m.push_str(&format!("; this tag runs on past a }}}}, as a backslash before {q} escaped the quote that should have ended a string: to end a string with a backslash, write two, as in {q}C:\\\\{q}"));
                }
                m
            })?;
            let opens = |name: &str| {
                kind.iter().any(|(k, v)| {
                    *k == "marker"
                        && v.get_path(&["name"]).and_then(|n| n.as_str()) == Some(name)
                        && v.get_path(&["is_close"]).and_then(|b| b.as_bool()) == Some(false)
                })
            };
            let (opens_literal, opens_code) = (opens("literal"), opens("code"));
            push(&mut out, sl, tag_node(info, line, false, kind));
            i = end + 2;
            if opens_literal {
                literal_end = Some(find_close_tag(&c, i, "literal").ok_or_else(|| {
                    format!("{{{{literal}}}} without {{{{/literal}}}} (line {sl}, column {sc})")
                })?);
            }
            if opens_code {
                let place = |line, col| Place { pos: 0, line, col };
                let from = place(line, col);
                let clean = code::without_comments(&c[i..], Some(place(sl, sc)), from)?;
                for (l, node) in code::nodes(&c[i..], &clean, from)? {
                    push(&mut out, l, node);
                }
                // the `{{/code}}` itself is a tag like any other
                let end = from.forward(&c[i..], clean.len());
                (i, line, col) = (i + end.pos, end.line, end.col);
            }
            continue;
        }
        if text.is_empty() {
            tl = line;
            tc = col;
        }
        let ch = c[i];
        i += 1;
        if ch == '\n' {
            text.push('\n');
            flush_text(&mut out, &mut text, tl, tc, true);
            line += 1;
            col = 1;
        } else {
            text.push(ch);
            col += 1;
        }
    }
    flush_text(&mut out, &mut text, tl, tc, false);
    Ok(by_line(out))
}

fn by_line(nodes: Vec<(usize, Vec<Value>)>) -> Value {
    Value::Object(std::sync::Arc::new(
        nodes
            .into_iter()
            .map(|(l, v)| (l.to_string(), Value::Array(v.into())))
            .collect(),
    ))
}

/// The node of a tag, or of a statement in a code block (`is_code`): its position and then its kind. `last` is the line
/// where it ends.
pub(crate) fn tag_node(
    info: TagInfo,
    last: usize,
    is_code: bool,
    kind: Vec<(&'static str, Value)>,
) -> Value {
    let line = if last == info.line {
        Value::Int(last as i64)
    } else {
        obj(vec![
            ("start", (info.line as i64).into()),
            ("end", (last as i64).into()),
        ])
    };
    let mut items = vec![
        ("tag", Value::from(info.tag)),
        ("line", line),
        ("length", (info.length as i64).into()),
        (
            "column",
            obj(vec![
                ("start", (info.start as i64).into()),
                ("end", (info.end as i64).into()),
            ]),
        ),
    ];
    if is_code {
        items.push(("is_code", true.into()));
    }
    items.extend(kind);
    obj(items)
}

/// Where the first `{{/name}}` at or after `j` starts. Everything before it is text in a literal block, so that cannot
/// hold `{{/literal}}` itself (print it with `{{'{{/literal}}'}}`).
pub(crate) fn find_close_tag(c: &[char], j: usize, name: &str) -> Option<usize> {
    (j..c.len()).find(|&j| is_close_tag(c, j, name))
}

/// Whether `{{/name}}` is at `j`. Spaces and comments are allowed inside the braces, as in any tag, but a comment with
/// `{{` in it is not: that keeps the search linear in a block with many unfinished ones.
pub(crate) fn is_close_tag(c: &[char], j: usize, name: &str) -> bool {
    if c[j] != '{' || c.get(j + 1) != Some(&'{') {
        return false;
    }
    let skip_space = |mut k: usize| {
        while let Some(x) = c.get(k) {
            if x.is_whitespace() {
                k += 1;
                continue;
            }
            if !matches!(x, '/' | '#') || (*x == '/' && !matches!(c.get(k + 1), Some('/' | '*'))) {
                break;
            }
            let next = (k..c.len())
                .find(|&n| c[n] == '{' && c.get(n + 1) == Some(&'{'))
                .unwrap_or(c.len());
            match comment_end(&c[..next], k) {
                Some(Some(end)) => k = end,
                _ => break,
            }
        }
        k
    };
    let mut k = skip_space(j + 2);
    for x in "/".chars().chain(name.chars()) {
        if c.get(k) != Some(&x) {
            return false;
        }
        k += 1;
    }
    let k = skip_space(k);
    c.get(k) == Some(&'}') && c.get(k + 1) == Some(&'}')
}

/// Whether a comment starts at `j` (outside a string), and where it ends, as in PHP: `/* ... */`, or `//` and `#` up to
/// the end of the line or the `}}` of the tag. `#[` is not a comment. `Some(None)` is a `/*` without its `*/`.
fn comment_end(c: &[char], j: usize) -> Option<Option<usize>> {
    match (c[j], c.get(j + 1)) {
        ('/', Some('*')) => Some(
            (j + 2..c.len().saturating_sub(1))
                .find(|&k| c[k] == '*' && c[k + 1] == '/')
                .map(|k| k + 2),
        ),
        ('/', Some('/')) => Some(Some(line_comment_end(c, j))),
        ('#', next) if next != Some(&'[') => Some(Some(line_comment_end(c, j))),
        _ => None,
    }
}

fn line_comment_end(c: &[char], j: usize) -> usize {
    (j..c.len())
        .find(|&k| matches!(c[k], '\n' | '\r') || (c[k] == '}' && c.get(k + 1) == Some(&'}')))
        .unwrap_or(c.len())
}

/// The inside of a tag with every comment replaced by a space, so that nothing after this has to know about them.
fn without_comments(inner: &[char]) -> Vec<char> {
    let mut out = Vec::with_capacity(inner.len());
    let mut quote: Option<char> = None;
    let mut j = 0;
    while j < inner.len() {
        if quote.is_none() {
            if let Some(end) = comment_end(inner, j) {
                out.push(' ');
                j = end.unwrap_or(inner.len());
                continue;
            }
        }
        let ch = inner[j];
        out.push(ch);
        match quote {
            Some(_) if ch == '\\' => {
                j += 1;
                out.extend(inner.get(j));
            }
            Some(q) if ch == q => quote = None,
            None if ch == '\'' || ch == '"' => quote = Some(ch),
            _ => {}
        }
        j += 1;
    }
    out
}

fn push(out: &mut Vec<(usize, Vec<Value>)>, line: usize, node: Value) {
    match out.last_mut() {
        Some((l, v)) if *l == line => v.push(node),
        _ => out.push((line, vec![node])),
    }
}

fn flush_text(
    out: &mut Vec<(usize, Vec<Value>)>,
    text: &mut String,
    l: usize,
    c: usize,
    multi: bool,
) {
    if text.is_empty() {
        return;
    }
    let t = std::mem::take(text);
    // the line break is not counted: `\n`, or `\r\n` for Windows line endings (the text keeps it as written)
    let len = t.chars().count()
        - if !multi {
            0
        } else if t.ends_with("\r\n") {
            2
        } else {
            1
        };
    let (l, c, len) = (l as i64, c as i64, len as i64);
    let node = if multi {
        obj(vec![
            ("text", t.into()),
            ("is_multiline", true.into()),
            (
                "line",
                obj(vec![("start", l.into()), ("end", (l + 1).into())]),
            ),
            (
                "length",
                obj(vec![("start", len.into()), ("end", 0.into())]),
            ),
            (
                "column",
                Value::Object(
                    vec![
                        (
                            l.to_string(),
                            obj(vec![("start", c.into()), ("end", (c + len).into())]),
                        ),
                        (
                            (l + 1).to_string(),
                            obj(vec![("start", 1.into()), ("end", 1.into())]),
                        ),
                    ]
                    .into(),
                ),
            ),
        ])
    } else {
        obj(vec![
            ("text", t.into()),
            ("is_multiline", false.into()),
            ("line", l.into()),
            ("length", len.into()),
            (
                "column",
                obj(vec![("start", c.into()), ("end", (c + len).into())]),
            ),
        ])
    };
    push(out, l as usize, node);
}

/// The quote of a string in the tag text `inner` that holds a backslash, that quote and `}}` (`'C:\'}} it's `): the tag
/// ran on past a `}}` because the backslash escaped the quote meant to end the string. Strings are scanned as the tag
/// reader does, so a string that is fine (`"a\'}}b"`, where `\'` does not escape the double quote) is not named. Nor is
/// one where the tag could not have ended at that `}}`: in `foo("\"}}", ,1)` the part before it is not a whole tag.
pub(crate) fn runaway_quote(inner: &str, info: &TagInfo) -> Option<char> {
    let mut tries = 16; // each try reads the tag again: a limit keeps a tag with thousands of them fast
    let c: Vec<char> = inner.chars().collect();
    let mut quote: Option<char> = None;
    let mut j = 0;
    while j < c.len() {
        match quote {
            Some(q) => {
                if c[j] == '\\' {
                    if c.get(j + 1) == Some(&q)
                        && c.get(j + 2) == Some(&'}')
                        && c.get(j + 3) == Some(&'}')
                    {
                        // the tag as it was meant: up to here, with the backslash written twice
                        let mut meant = c[..=j].to_vec();
                        meant.extend(['\\', q]);
                        if parse_tag(&meant, info).is_ok() {
                            return Some(q);
                        }
                        tries -= 1;
                        if tries == 0 {
                            return None;
                        }
                    }
                    j += 1;
                } else if c[j] == q {
                    quote = None;
                }
            }
            None => {
                if c[j] == '\'' || c[j] == '"' {
                    quote = Some(c[j]);
                }
            }
        }
        j += 1;
    }
    None
}

/// `runaway_quote` for a whole tag, `{{` and `}}` included, as in the `tag` of a node: the quote to name in an error
/// about that tag.
pub fn runaway_quote_in(tag: &str) -> Option<char> {
    let inner = tag.strip_prefix("{{")?.strip_suffix("}}")?;
    let c: Vec<char> = inner.chars().collect();
    let info = TagInfo {
        tag: tag.to_string(),
        line: 0,
        length: 0,
        start: 0,
        end: 0,
    };
    runaway_quote(&without_comments(&c).iter().collect::<String>(), &info)
}

/// Why the tag starting at `c[i]` (`{{`, at `line`/`col`) never closes. When a `}}` follows but a string opened in the
/// tag runs past it (its closing quote escaped, as in `{{'C:\'}}`), the error names the string and, for a backslash
/// before a quote, says how to end a string with a backslash. A `/*` without its `*/` is named as well.
fn unterminated_tag(c: &[char], i: usize, line: usize, col: usize) -> String {
    let plain = format!("unterminated tag at line {line}, column {col}");
    let Some(close) = (i + 2..c.len().saturating_sub(1)).find(|&j| c[j] == '}' && c[j + 1] == '}')
    else {
        return plain;
    };
    // where is each character: line and column, counted from the tag
    let at = |k: usize| {
        let (mut l, mut cl) = (line, col);
        for &ch in &c[i..k] {
            if ch == '\n' {
                l += 1;
                cl = 1;
            } else {
                cl += 1;
            }
        }
        (l, cl)
    };
    let (mut quote, mut escaped_quote) = (None::<(char, usize)>, false);
    let mut j = i + 2;
    while j < close {
        match quote {
            Some((q, _)) => {
                if c[j] == '\\' {
                    if c.get(j + 1) == Some(&q) {
                        escaped_quote = true;
                    }
                    j += 1;
                } else if c[j] == q {
                    quote = None;
                    escaped_quote = false;
                }
            }
            None => match comment_end(c, j) {
                Some(Some(end)) => {
                    j = end;
                    continue;
                }
                Some(None) => {
                    let (sl, sc) = at(j);
                    return format!("unterminated comment in the tag at line {line}, column {col}: the /* at line {sl}, column {sc} has no */");
                }
                None => {
                    if c[j] == '\'' || c[j] == '"' {
                        quote = Some((c[j], j));
                    }
                }
            },
        }
        j += 1;
    }
    let Some((q, start)) = quote else {
        return plain;
    };
    let (sl, sc) = at(start);
    let mut msg = format!("unterminated string in the tag at line {line}, column {col}: the string at line {sl}, column {sc} runs past the }}}}");
    if escaped_quote {
        msg.push_str(&format!(" (a backslash before {q} escapes it: to end a string with a backslash, write two, as in {q}C:\\\\{q})"));
    }
    msg
}

/// Index of the `}}` that closes a tag, skipping quoted text and comments.
fn find_tag_end(c: &[char], mut j: usize) -> Option<usize> {
    let mut quote: Option<char> = None;
    while j < c.len() {
        match quote {
            Some(q) => {
                if c[j] == '\\' {
                    j += 1;
                } else if c[j] == q {
                    quote = None;
                }
            }
            None => {
                if let Some(end) = comment_end(c, j) {
                    j = end?;
                    continue;
                }
                if c[j] == '\'' || c[j] == '"' {
                    quote = Some(c[j]);
                } else if c[j] == '}' && c.get(j + 1) == Some(&'}') {
                    return Some(j);
                }
            }
        }
        j += 1;
    }
    None
}

pub(crate) fn parse_tag(
    inner: &[char],
    info: &TagInfo,
) -> Result<Vec<(&'static str, Value)>, String> {
    let s: String = inner.iter().collect();
    let t = s.trim();
    let tc: Vec<char> = t.chars().collect();
    if tc.is_empty() {
        return Err("empty tag".into());
    }

    // markers: {{RAX}}, {{/script}}
    let (close, name) = if tc[0] == '/' {
        (true, &tc[1..])
    } else {
        (false, &tc[..])
    };
    let word: String = name.iter().collect::<String>().to_lowercase();
    let is_literal = matches!(word.as_str(), "true" | "false" | "null");
    // a `-` joins words (`{{my-block}}`) but must be followed by a letter or `_`: `{{total-1}}` is a subtraction
    let dashes_join_words = name.iter().enumerate().all(|(k, x)| {
        *x != '-'
            || name
                .get(k + 1)
                .is_some_and(|n| n.is_alphabetic() || *n == '_')
    });
    if !name.is_empty() && !is_literal && (name[0].is_alphabetic() || name[0] == '_')
        && name.iter().all(|x| is_ident(*x) || *x == '-') && dashes_join_words
        // each part between dashes is a whole name: `{{a.}}` and `{{a\}}` are not markers
        && name.split(|x| *x == '-').all(is_name)
    {
        let name: String = name.iter().collect();
        let mut arr = vec![];
        if close {
            arr.push(obj(vec![("type", "symbol".into()), ("value", "/".into())]));
        }
        arr.push(obj(vec![
            ("type", "string".into()),
            ("value", name.clone().into()),
            ("execute", name.clone().into()),
            ("is_raw", true.into()),
        ]));
        return Ok(vec![(
            "marker",
            obj(vec![
                (
                    "value",
                    obj(vec![
                        ("string", info.tag.clone().into()),
                        ("array", Value::Array(arr.into())),
                    ]),
                ),
                ("is_close", close.into()),
                ("name", name.into()),
            ]),
        )]);
    }

    // method call: name(args)
    if let Some(p) = tc.iter().position(|x| *x == '(') {
        let raw: String = tc[..p].iter().collect();
        // spaces may come before the `(`, as in an expression (`{{foreach ($list as $x)}}`), but not after a keyword
        let name = raw.trim_end().to_string();
        let spaced = name.len() < raw.len();
        // a method name is a whole name: `{{1(2)}}` and `{{.(1)}}` are expressions, not method calls
        if is_name(&name.chars().collect::<Vec<_>>())
            && !(spaced && is_keyword(&name))
            && find_close(&tc, p) == Some(tc.len() - 1)
        {
            let mut argument = vec![];
            let args =
                split_args(&tc[p + 1..tc.len() - 1]).map_err(|e| format!("{e} in {name}(...)"))?;
            for a in args {
                argument.push(value_of(&a, info, true)?);
            }
            return Ok(vec![(
                "method",
                obj(vec![
                    ("name", name.into()),
                    ("argument", Value::Array(argument.into())),
                ]),
            )]);
        }
    }

    // variable: [!][(cast)]$name[index]... [op value]
    let mut p = 0;
    let mut nots = 0;
    while tc.get(p) == Some(&'!') {
        nots += 1;
        p += 1;
    }
    let mut cast: Option<String> = None;
    if tc.get(p) == Some(&'(') {
        if let Some(e) = find_close(&tc, p) {
            let name = tc[p + 1..e].iter().collect::<String>().trim().to_string();
            // spaces may follow the cast (`(int) $a = '7'`) when it is one word, as in an expression
            let mut q = e + 1;
            let is_type = !name.is_empty() && name.chars().all(char::is_alphabetic);
            if is_type {
                while tc.get(q).is_some_and(|c| c.is_whitespace()) {
                    q += 1;
                }
            }
            if tc.get(q) == Some(&'$') {
                // `(1)$a` is not a cast: a cast is a type name
                if !is_type {
                    return Err(format!(
                        "invalid cast '({name})': a cast is a type name, as in (int) $a"
                    ));
                }
                cast = Some(name);
                p = q;
            }
        }
    }
    if tc.get(p) == Some(&'$') {
        let s0 = p + 1;
        let mut q = var_name_end(&tc, s0);
        if q > s0 {
            let name: String = tc[s0..q].iter().collect();
            // `$r[$k] = value` and `$r['a'][0] = value` assign to an element; an empty `[]` is the append below
            let mut index: Vec<String> = vec![];
            loop {
                let mut open = q;
                while tc.get(open).is_some_and(|c| c.is_whitespace()) {
                    open += 1;
                }
                if tc.get(open) != Some(&'[') {
                    break;
                }
                let Some(e) = find_close(&tc, open) else {
                    break;
                };
                let key = tc[open + 1..e]
                    .iter()
                    .collect::<String>()
                    .trim()
                    .to_string();
                if key.is_empty() {
                    break;
                }
                index.push(key);
                q = e + 1;
            }
            let rest: String = tc[q..].iter().collect();
            let r = rest.trim_start();
            // `$r[] = value` appends, as in PHP (spaces may come before `[]`, as in PHP; not with a cast)
            let append = cast.is_none() && r.starts_with("[]") && {
                let after = r[2..].trim_start();
                after.starts_with('=') && !after.starts_with("==") && !after.starts_with("=>")
            };
            let r = if append { r[2..].trim_start() } else { r };
            let op = if append { Some("[]=") } else { None };
            let op = op
                .or_else(|| {
                    [
                        "++", "--", "??=", "+=", "-=", "**=", "*=", "/=", ".=", "%=", "<<=", ">>=",
                        "&=", "|=", "^=",
                    ]
                    .iter()
                    .find(|o| r.starts_with(**o))
                    .copied()
                })
                .or_else(|| {
                    if r.starts_with('=') && !r.starts_with("==") && !r.starts_with("=>") {
                        Some("=")
                    } else {
                        None
                    }
                });
            let tail = op
                .map(|o| r[if o == "[]=" { 1 } else { o.len() }..].trim())
                .unwrap_or(r.trim());
            // `{{$a = }}`: an assignment needs a value (it used to fall through and become an expression)
            if let Some(o) = op {
                if o != "++" && o != "--" && tail.is_empty() {
                    return Err(format!("missing value after '{o}'"));
                }
            }
            let ok = match op {
                Some("++") | Some("--") => tail.is_empty(),
                Some(_) => !tail.is_empty(),
                // reading an element (`{{$r[0]}}`) is an expression
                None => tail.is_empty() && index.is_empty(),
            };
            if ok {
                let mut items = vec![
                    ("is_assign", Value::Bool(op.is_some())),
                    (
                        "is_not",
                        if nots > 0 {
                            Value::Bool(nots % 2 == 1)
                        } else {
                            Value::Null
                        },
                    ),
                    ("operator", op.map_or(Value::Null, |o| o.into())),
                    ("name", name.into()),
                ];
                if !index.is_empty() {
                    let keys = index
                        .iter()
                        .map(|k| value_of(k, info, false))
                        .collect::<Result<Vec<_>, _>>()?;
                    items.push(("index", Value::Array(keys.into())));
                }
                if let Some(o) = op {
                    if o != "++" && o != "--" {
                        items.push(("value", value_of(tail, info, false)?));
                    }
                }
                items.push(("cast", cast.map_or(Value::Bool(false), |c| c.into())));
                return Ok(vec![("variable", obj(items))]);
            }
        }
    }

    // anything else: a bare expression
    Ok(vec![("expression", value_of(t, info, false)?)])
}
