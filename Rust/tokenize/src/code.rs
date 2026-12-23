//! `{{code}} ... {{/code}}`: statements as in PHP, without `{{` and `}}`. Each statement becomes the node its tag would
//! give (`if($a) {` that of `{{if($a)}}`, and its `}` that of `{{/if}}`), marked with `is_code`. A function file is code from
//! start to end, without the two tags.
use crate::expr::*;
use crate::parser::{find_close_tag, is_close_tag, parse_tag, tag_node};
use crate::value::Value;

type Kind = Vec<(&'static str, Value)>;

/// A place in the source; line and column count from 1, and `pos` from the start of the code block.
#[derive(Clone, Copy)]
pub(crate) struct Place {
    pub pos: usize,
    pub line: usize,
    pub col: usize,
}

impl Place {
    fn error(&self, e: impl std::fmt::Display) -> String {
        format!("{e} (line {}, column {})", self.line, self.col)
    }

    /// The place `to`, at or after this one.
    pub(crate) fn forward(mut self, c: &[char], to: usize) -> Place {
        for &ch in &c[self.pos..to] {
            if ch == '\n' {
                self.line += 1;
                self.col = 1;
            } else {
                self.col += 1;
            }
        }
        self.pos = to;
        self
    }
}

/// The inside of a code block: `c`, which starts just after `{{code}}`, up to its `{{/code}}`, with a space for every
/// character of a comment, so that places stay the same. `tag` is the place of `{{code}}` and `from` that of `c`. In a
/// string or a `/* */` comment `{{/code}}` is text; it does end a `//` or `#` comment, as `?>` does in PHP. Without a
/// `tag` all of `c` is code, and `{{/code}}` means nothing.
pub(crate) fn without_comments(
    c: &[char],
    tag: Option<Place>,
    from: Place,
) -> Result<Vec<char>, String> {
    let ends = |j: usize| tag.is_some() && is_close_tag(c, j, "code");
    let mut out = vec![];
    let blank = |x: &char| if *x == '\n' { '\n' } else { ' ' };
    let mut quote: Option<(char, usize)> = None;
    let mut j = 0;
    while j < c.len() {
        if let Some((q, _)) = quote {
            if c[j] == '\\' && j + 1 < c.len() {
                out.push(c[j]);
                j += 1;
            } else if c[j] == q {
                quote = None;
            }
        } else if ends(j) {
            return Ok(out);
        } else if c[j] == '/' && c.get(j + 1) == Some(&'*') {
            let end = (j + 2..c.len().saturating_sub(1))
                .find(|&k| c[k] == '*' && c[k + 1] == '/')
                .ok_or_else(|| {
                    from.forward(c, j)
                        .error("unterminated comment: /* has no */")
                })?;
            out.extend(c[j..end + 2].iter().map(blank));
            j = end + 2;
            continue;
        } else if (c[j] == '/' && c.get(j + 1) == Some(&'/'))
            || (c[j] == '#' && c.get(j + 1) != Some(&'['))
        {
            while j < c.len() && !matches!(c[j], '\n' | '\r') && !ends(j) {
                out.push(' ');
                j += 1;
            }
            continue;
        } else if c[j] == '\'' || c[j] == '"' {
            quote = Some((c[j], j));
        }
        out.push(c[j]);
        j += 1;
    }
    match (quote, tag) {
        (Some((_, start)), _) if tag.is_none() || find_close_tag(c, start, "code").is_some() => {
            Err(from
                .forward(c, start)
                .error("unterminated string in a code block"))
        }
        (_, Some(tag)) => Err(tag.error("{{code}} without {{/code}}")),
        _ => Ok(out),
    }
}

/// The nodes of a function file: `c` is all of it.
pub(crate) fn file_nodes(c: &[char]) -> Result<Vec<(usize, Value)>, String> {
    let from = Place {
        pos: 0,
        line: 1,
        col: 1,
    };
    let clean = without_comments(c, None, from)?;
    if let Some(j) = clean.iter().position(|x| !x.is_whitespace()) {
        if clean[j..].starts_with(&['{', '{']) {
            return Err(from.forward(c, j).error(
                "unexpected '{{': a function file is code, without tags: function($a): string { ... }",
            ));
        }
    }
    nodes(c, &clean, from)
}

/// A statement with a `{` that is not closed yet.
struct Open {
    name: &'static str,
    /// In the `else` of an `if`: no other branch may follow.
    in_else: bool,
    /// In a `switch`: a `case` or `default` was read, and a `default`.
    in_case: bool,
    has_default: bool,
    at: Place,
}

struct Reader<'a> {
    /// The source, for the `tag` of a node.
    source: &'a [char],
    /// The source without comments, up to the end of the block.
    c: &'a [char],
    /// Everything before it is read.
    at: Place,
    open: Vec<Open>,
    out: Vec<(usize, Value)>,
}

/// The nodes of the statements in `c` (see `without_comments`), each with its line. `from` is the place where it starts.
pub(crate) fn nodes(
    source: &[char],
    c: &[char],
    from: Place,
) -> Result<Vec<(usize, Value)>, String> {
    let mut r = Reader {
        source,
        c,
        at: from,
        open: vec![],
        out: vec![],
    };
    // a loop with a list of what is open, not recursion, so any depth of nesting is safe
    while r.statement()? {}
    Ok(r.out)
}

impl Reader<'_> {
    fn skip_space(&self, mut j: usize) -> usize {
        while self.c.get(j).is_some_and(|x| x.is_whitespace()) {
            j += 1;
        }
        j
    }

    /// The word at `j` and where it ends; empty when there is none.
    fn word(&self, j: usize) -> (String, usize) {
        let end = (j..self.c.len())
            .find(|&k| !is_ident(self.c[k]))
            .unwrap_or(self.c.len());
        (self.c[j..end].iter().collect(), end)
    }

    /// Adds the node of the source from here up to `end`. `kind` makes it from the position.
    fn add(
        &mut self,
        end: usize,
        kind: impl FnOnce(&TagInfo) -> Result<Kind, String>,
    ) -> Result<(), String> {
        let (start, stop) = (self.at, self.at.forward(self.c, end));
        let info = TagInfo {
            tag: self.source[start.pos..end].iter().collect(),
            line: start.line,
            length: end - start.pos,
            start: start.col,
            end: stop.col,
        };
        let kind = kind(&info).map_err(|e| start.error(e))?;
        self.out
            .push((start.line, tag_node(info, stop.line, true, kind)));
        self.at = stop;
        Ok(())
    }

    /// Reads one statement, or the start or end of one that holds others. `false` at the end of the block.
    fn statement(&mut self) -> Result<bool, String> {
        self.at = self.at.forward(self.c, self.skip_space(self.at.pos));
        let start = self.at.pos;
        let Some(&first) = self.c.get(start) else {
            return match self.open.last() {
                None => Ok(false),
                Some(o) => Err(o.at.error(format!(
                    "the {{ of '{}' has no }} in this code block",
                    o.name
                ))),
            };
        };
        match first {
            '}' => {
                let o = self
                    .open
                    .pop()
                    .ok_or_else(|| self.at.error("unexpected '}' in a code block"))?;
                self.close(o)?;
                return Ok(true);
            }
            ';' => {
                self.at = self.at.forward(self.c, start + 1);
                return Ok(true);
            }
            '{' if self.c.get(start + 1) == Some(&'{') => {
                return Err(self
                    .at
                    .error("unexpected '{{': a code block holds statements, not tags"));
            }
            '{' => return Err(self.at.error("unexpected '{' in a code block")),
            _ => {}
        }
        let (word, end) = self.word(start);
        if word == "case" || word == "default" {
            self.case(&word, end)?;
            return Ok(true);
        }
        if let Some(o) = self.open.last() {
            if o.name == "switch" && !o.in_case {
                return Err(self
                    .at
                    .error("a switch starts with 'case ...:' or 'default:'"));
            }
        }
        for name in ["if", "while", "for", "foreach", "switch", "function"] {
            if word == name {
                self.header(name, name, end)?;
                return Ok(true);
            }
        }
        if word == "else" || word == "elseif" {
            return Err(self.at.error(format!("'{word}' without 'if'")));
        }
        self.simple(&word, end)?;
        Ok(true)
    }

    /// A statement up to its `;`. The last one of the block may go without, as before `?>` in PHP.
    fn simple(&mut self, word: &str, word_end: usize) -> Result<(), String> {
        let c = self.c;
        let start = self.at.pos;
        let mut quote: Option<char> = None;
        let mut end = start;
        while end < c.len() {
            match quote {
                Some(_) if c[end] == '\\' => end += 1,
                Some(q) if c[end] == q => quote = None,
                Some(_) => {}
                None if matches!(c[end], '\'' | '"') => quote = Some(c[end]),
                None if matches!(c[end], ';' | '{' | '}') => break,
                None => {}
            }
            end += 1;
        }
        let text: Vec<char> = c[start..end].to_vec();
        match c.get(end) {
            Some('}') => {
                let last = text.iter().rposition(|x| !x.is_whitespace()).unwrap_or(0);
                return Err(self
                    .at
                    .forward(c, start + last + 1)
                    .error("missing ';' in a code block"));
            }
            Some('{') => {
                return Err(self
                    .at
                    .forward(c, end)
                    .error("unexpected '{' in a code block"));
            }
            _ => {}
        }
        let stop = (end + 1).min(c.len());
        if word == "echo" || word == "print" {
            let rest = &c[word_end..end];
            self.add(stop, |info| output(word, rest, info))
        } else {
            self.add(stop, |info| {
                let kind = parse_tag(&text, info)?;
                if let Some((_, marker)) = kind.iter().find(|(k, _)| *k == "marker") {
                    let name = marker.get_path(&["name"]).and_then(|n| n.as_str());
                    let closes = marker.get_path(&["is_close"]).and_then(|b| b.as_bool());
                    let known = matches!(name, Some("break" | "continue" | "return"));
                    if !known || closes == Some(true) {
                        let text: String = text.iter().collect();
                        return Err(format!("unknown statement '{}'", text.trim()));
                    }
                }
                Ok(kind)
            })
        }
    }

    /// `case value:` or `default:`, directly in a `switch`.
    fn case(&mut self, word: &str, word_end: usize) -> Result<(), String> {
        let is_default = word == "default";
        let at = self.at;
        let Some(o) = self.open.last_mut().filter(|o| o.name == "switch") else {
            return Err(at.error(format!("'{word}' without 'switch'")));
        };
        if is_default && o.has_default {
            return Err(at.error("a switch has one 'default'"));
        }
        o.in_case = true;
        o.has_default |= is_default;
        let colon = label_end(self.c, word_end)
            .ok_or_else(|| at.error(format!("missing ':' after '{word}'")))?;
        let value = &self.c[word_end..colon];
        let text: String = value.iter().collect();
        if is_default {
            if !text.trim().is_empty() {
                return Err(at.error(format!("unexpected '{}' after 'default'", text.trim())));
            }
            return self.add(colon + 1, |info| {
                parse_tag(&['d', 'e', 'f', 'a', 'u', 'l', 't'], info)
            });
        }
        if text.trim().is_empty() {
            return Err(at.error("missing value after 'case'"));
        }
        self.add(colon + 1, |info| {
            Ok(method("case", vec![value_of(&text, info, true)?]))
        })
    }

    /// `name(...)` and the `{` after it. `tag` is the name of its tag, and `paren` is where to look for the `(`.
    fn header(
        &mut self,
        name: &'static str,
        tag: &'static str,
        paren: usize,
    ) -> Result<(), String> {
        let c = self.c;
        let at = self.at;
        let paren = self.skip_space(paren);
        if c.get(paren) != Some(&'(') {
            return Err(at.error(if name == "function" {
                "a function in a code block has no name of its own, it is called by the name of its file: function($a): string { ... }".to_string()
            } else {
                format!("missing '(' after '{tag}'")
            }));
        }
        let close =
            find_close(c, paren).ok_or_else(|| at.error(format!("unclosed '(' after '{tag}'")))?;
        let mut end = close + 1;
        if name == "function" {
            // the return type
            while end < c.len() && !matches!(c[end], '{' | '}' | ';') {
                end += 1;
            }
        }
        let mut text: Vec<char> = tag.chars().collect();
        text.extend(&c[paren..end]);
        self.open_brace(name, &format!("{tag}(...)"), end, &text)
    }

    /// Adds the node of the tag `text` for a statement up to its `{`, which must follow at `end`. `what` names it in an
    /// error.
    fn open_brace(
        &mut self,
        name: &'static str,
        what: &str,
        end: usize,
        text: &[char],
    ) -> Result<(), String> {
        let at = self.at;
        let brace = self.skip_space(end);
        if self.c.get(brace) != Some(&'{') {
            return Err(at
                .forward(self.c, end)
                .error(format!("missing '{{' after '{what}'")));
        }
        self.add(brace + 1, |info| parse_tag(text, info))?;
        self.open.push(Open {
            name,
            in_else: what == "else",
            in_case: false,
            has_default: false,
            at,
        });
        Ok(())
    }

    /// The `}` of `o`, which is at `self.at`: reads the `else` or `else if` of an `if` after it, or closes `o`.
    fn close(&mut self, o: Open) -> Result<(), String> {
        let end = self.at.pos + 1;
        let next = self.skip_space(end);
        let (word, word_end) = self.word(next);
        if o.name == "if" && !o.in_else && (word == "else" || word == "elseif") {
            self.at = self.at.forward(self.c, next);
            if word == "elseif" {
                return self.header("if", "elseif", word_end);
            }
            let (after, after_end) = self.word(self.skip_space(word_end));
            if after == "if" {
                return self.header("if", "elseif", after_end);
            }
            return self.open_brace("if", "else", word_end, &['e', 'l', 's', 'e']);
        }
        let tag: Vec<char> = format!("/{}", o.name).chars().collect();
        self.add(end, |info| parse_tag(&tag, info))
    }
}

/// Where the `:` is that ends the value of a `case` from `j`: not one in a string or brackets, or of a `? :`. `None` when the
/// statement ends first.
fn label_end(c: &[char], mut j: usize) -> Option<usize> {
    let mut choices = 0; // every `?` still without its `:`
    let mut depth = 0;
    let mut quote: Option<char> = None;
    while j < c.len() {
        match quote {
            Some(_) if c[j] == '\\' => j += 1,
            Some(q) if c[j] == q => quote = None,
            Some(_) => {}
            None => match c[j] {
                '\'' | '"' => quote = Some(c[j]),
                ';' | '{' | '}' => return None,
                '(' | '[' => depth += 1,
                ')' | ']' => depth -= 1,
                _ if depth > 0 => {}
                // `??`
                '?' if c.get(j + 1) == Some(&'?') => j += 1,
                '?' => choices += 1,
                ':' if choices > 0 => choices -= 1,
                ':' => return Some(j),
                _ => {}
            },
        }
        j += 1;
    }
    None
}

/// `echo a, b` or `print a`: a method node with the values as arguments.
fn output(word: &str, rest: &[char], info: &TagInfo) -> Result<Kind, String> {
    let text: String = rest.iter().collect();
    if text.trim().is_empty() {
        return Err(format!("missing value after '{word}'"));
    }
    let args = split_args(rest).map_err(|e| format!("{e} in {word}"))?;
    if text.trim_end().ends_with(',') {
        return Err(format!("missing value after ',' in {word}"));
    }
    if word == "print" && args.len() != 1 {
        return Err("print takes one value: use echo for more".into());
    }
    let args = args
        .iter()
        .map(|a| value_of(a, info, true))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(method(word, args))
}

fn method(name: &str, args: Vec<Value>) -> Kind {
    vec![(
        "method",
        obj(vec![
            ("name", name.into()),
            ("argument", Value::Array(args.into())),
        ]),
    )]
}
