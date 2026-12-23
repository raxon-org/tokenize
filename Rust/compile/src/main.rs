#![forbid(unsafe_code)] // no unsafe Rust in this program; the compiler rejects any that is added

//! `compile`: compiles and runs `.rax` templates. The `-compile` mode of `raxon_rax`, on its own.

use raxon_compile::{interp, json, Interpreter, Value};

fn parse_scalar(s: &str) -> Value {
    match s {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        "null" => Value::Null,
        _ => interp::parse_number(s).unwrap_or_else(|| Value::from(s)), // `inf` and `nan` stay text
    }
}

fn die(msg: String) -> ! {
    eprintln!("error: {msg}");
    std::process::exit(1)
}

/// Writes `text` to stdout. When the reader has gone away (`compile ... | head -1`) it exits quietly with 141 (128 + SIGPIPE),
/// like other command line tools, instead of panicking the way `print!` does.
fn emit(text: &str) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|_| out.flush()) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => std::process::exit(141),
        Err(e) => die(format!("cannot write to stdout: {e}")),
    }
}

/// Writes the warnings to stderr. They don't change the output or the exit code, so a stderr that is closed is no error.
fn warn(warnings: &[String]) {
    use std::io::Write;
    let mut err = std::io::stderr().lock();
    for w in warnings {
        if writeln!(err, "warning: {w}").is_err() {
            return;
        }
    }
}

const USAGE: &str = "usage: compile <file.rax|file.json> [output] [-functions=dir] [-data=file.json] [-set=name=value]   (compile and run a template: output to the file, or stdout)
       the input and output can also be options: -input=a.rax -output=a.html, or several: -input[]=a.rax -input[]=b.rax -output[]=a.html -output[]=b.html
       -functions=, -data= and -set= can be given several times as -functions[]=, -data[]= and -set[]=; one data file is used for every input, several need one per input
       -limit.stack.size=<size> sets the stack size: bytes or with a K, M or G suffix, at least 1M (default 32M)
       -limit.string.size=<size> sets the largest string, array or output: at least 1K (default 256M)
       -limit.call.depth=<number> sets how deep functions may call each other: 1 to 100000 (default 4096)
       -limit.functions=<number> and -limit.set=<number> set how many -functions[]= and -set[]= are accepted: 1 to 1000000 (default 20000)";

/// Most values `-input`, `-output` and `-data` can take.
const MAX_FILES: usize = 1024;
/// Default most values `-functions` and `-set` can take; `-limit.functions=N` and `-limit.set=N` change it.
const MAX_MANY: usize = 20_000;
/// Highest number `-limit.functions=` and `-limit.set=` accept.
const MAX_MANY_LIMIT: usize = 1_000_000;

/// The values of an option given as `-name=a` (once) or `-name[]=a -name[]=b` (several): `-input`, `-output`, `-data`, `-functions`, `-set`.
struct Files {
    name: &'static str,
    needs: &'static str,
    example: &'static str,
    many: &'static str,
    max: usize,
    hint: &'static str,
    items: Vec<String>,
    single: bool,
    array: bool,
}

impl Files {
    /// `needs` is what the value is ("a file"), `example` what to write, `many` the plural for messages.
    fn new(
        name: &'static str,
        needs: &'static str,
        example: &'static str,
        many: &'static str,
        max: usize,
        hint: &'static str,
    ) -> Files {
        Files {
            name,
            needs,
            example,
            many,
            max,
            hint,
            items: vec![],
            single: false,
            array: false,
        }
    }
    fn file(name: &'static str) -> Files {
        Files::new(name, "a file", "file", "files", MAX_FILES, "")
    }

    /// Dies when more values were given than `max` allows. Checked after all arguments are read, so a `-max_...=` flag may come last.
    fn check_max(&self) {
        if self.items.len() > self.max {
            die(format!(
                "-{} accepts at most {} {}{}",
                self.name, self.max, self.many, self.hint
            ));
        }
    }

    /// Takes `a` if it is `-name=value` or `-name[]=value`.
    fn take(&mut self, a: &str) -> bool {
        let n = self.name;
        if a == format!("-{n}") || a == format!("-{n}[]") {
            die(format!(
                "-{n} needs {}: -{n}={ex} or -{n}[]={ex}",
                self.needs,
                ex = self.example
            ));
        }
        let (value, is_array) = if let Some(v) = a.strip_prefix(&format!("-{n}[]=")) {
            (v, true)
        } else if let Some(v) = a.strip_prefix(&format!("-{n}=")) {
            (v, false)
        } else {
            return false;
        };
        if value.is_empty() {
            die(format!(
                "-{n}{}= needs {}",
                if is_array { "[]" } else { "" },
                self.needs
            ));
        }
        self.add(value, is_array);
        true
    }

    /// Adds one file. `-name=` may be given once, `-name[]=` any number of times, and the two cannot be mixed.
    fn add(&mut self, value: &str, is_array: bool) {
        let n = self.name;
        if is_array {
            if self.single {
                die(format!("-{n}= and -{n}[]= cannot be mixed"));
            }
            self.array = true;
        } else {
            if self.array {
                die(format!("-{n}= and -{n}[]= cannot be mixed"));
            }
            if self.single {
                die(format!(
                    "-{n}= was given twice; use -{n}[]= for several {}",
                    self.many
                ));
            }
            self.single = true;
        }
        self.items.push(value.to_string());
    }
}

/// The number of `-limit.functions=N` / `-limit.set=N` (1 to 1,000,000) or `-limit.call.depth=N` (1 to 100,000), given once.
fn max_arg(a: &str, prefix: &str, already: Option<usize>, max: usize) -> usize {
    let name = &prefix[..prefix.len() - 1];
    if already.is_some() {
        die(format!("{prefix} was given twice"));
    }
    match a[prefix.len()..].parse::<usize>() {
        Ok(n) if (1..=max).contains(&n) => n,
        _ => die(format!(
            "{prefix} needs a whole number from 1 to {max}, as in {name}=50000"
        )),
    }
}

/// Plain arguments fill what the options left open: first the input, then the output.
fn assign(inputs: &mut Files, outputs: &mut Files, positional: Vec<String>) {
    let mut it = positional.into_iter();
    if inputs.items.is_empty() {
        if let Some(p) = it.next() {
            inputs.items.push(p);
        }
    }
    if outputs.items.is_empty() {
        if let Some(p) = it.next() {
            outputs.items.push(p);
        }
    }
    if let Some(extra) = it.next() {
        die(format!("unexpected argument '{extra}'"));
    }
}

/// The absolute path of `p`, also for a file that does not exist yet (its directory does), so `a.json`, `./a.json`
/// and a link to it compare equal.
fn full_path(p: &str) -> std::path::PathBuf {
    let path = std::path::Path::new(p);
    if let Ok(c) = path.canonicalize() {
        return c;
    }
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => std::path::Path::new("."),
    };
    match (dir.canonicalize(), path.file_name()) {
        (Ok(d), Some(f)) => d.join(f),
        _ => path.to_path_buf(),
    }
}

/// An output file must not be an input or data file (it would be overwritten, before or after it is read), and no two
/// inputs may write to the same file (the second would replace the first).
fn check_overwrites(outputs: &Files, read: &[&Files]) {
    if outputs.items.is_empty() {
        return;
    }
    // each path is resolved once, not once per pair of files
    let mut by_path = std::collections::HashMap::new();
    for f in read {
        for r in &f.items {
            by_path.entry(full_path(r)).or_insert((f.name, r));
        }
    }
    let mut seen = std::collections::HashSet::new();
    for out in &outputs.items {
        let o = full_path(out);
        if seen.contains(&o) {
            die(format!(
                "output file '{out}' is given twice; each input needs its own output"
            ));
        }
        if let Some((name, r)) = by_path.get(&o) {
            die(format!(
                "output file '{out}' is also the {name} file '{r}'; it would be overwritten"
            ));
        }
        seen.insert(o);
    }
}

/// No output files, or exactly one per input.
fn check_counts(inputs: &Files, outputs: &Files) {
    if !outputs.items.is_empty() && outputs.items.len() != inputs.items.len() {
        die(format!(
            "{} input file(s) but {} output file(s): give no output, or one per input (-output[]=)",
            inputs.items.len(),
            outputs.items.len()
        ));
    }
}

/// What `run` needs to build a fresh interpreter for every input.
#[derive(Default)]
struct RunOptions {
    function_dirs: Vec<String>,
    data: Vec<(String, Value)>,
    sets: Vec<(String, Value)>,
    stack: Option<usize>,
    call_depth: Option<usize>,
    string_size: Option<usize>,
}

impl RunOptions {
    /// The interpreter for input number `n`: one data file is used for every input, several are matched to the inputs.
    fn interpreter(&self, n: usize) -> Interpreter {
        let mut i = Interpreter::new();
        i.function_dirs = self.function_dirs.iter().map(Into::into).collect();
        match self.data.len() {
            0 => {}
            1 => i.config.merge(self.data[0].1.clone()),
            _ => i.config.merge(self.data[n].1.clone()),
        }
        for (k, v) in &self.sets {
            i.set(k, v.clone());
        }
        // the flags win over `limit.stack.size` and `limit.call.depth` in the -data file, whatever the order of the arguments; the rest of `limit` is still checked
        i.stack_size_override = self.stack;
        i.call_depth_override = self.call_depth;
        i.string_size_override = self.string_size;
        i
    }
}

/// Compiles and runs each input, into its output file or onto stdout.
fn run(args: &[String]) {
    let mut it = args.iter();
    let (mut inputs, mut outputs, mut data) = (
        Files::file("input"),
        Files::file("output"),
        Files::file("data"),
    );
    let mut functions = Files::new(
        "functions",
        "a directory",
        "dir",
        "directories",
        MAX_MANY,
        " (raise it with -limit.functions=N)",
    );
    let mut sets = Files::new(
        "set",
        "name=value",
        "name=value",
        "values",
        MAX_MANY,
        " (raise it with -limit.set=N)",
    );
    let (mut max_functions, mut max_set): (Option<usize>, Option<usize>) = (None, None);
    let mut positional = vec![];
    let mut o = RunOptions::default();
    // `-set=name=` with nothing after the `=`, just before: a value such as ` 5` the shell split off (`-set=a= 5`)
    let mut empty_set: Option<&str> = None;
    while let Some(a) = it.next() {
        let after_empty_set = empty_set.take();
        let set_value = a
            .strip_prefix("-set=")
            .or_else(|| a.strip_prefix("-set[]="))
            .and_then(|kv| kv.split_once('='))
            .map(|(_, v)| v);
        if set_value == Some("") {
            empty_set = Some(a);
        }
        match a.as_str() {
            "--functions" => die("'--functions' is now '-functions=dir'".into()),
            "--set" => die("'--set' is now '-set=name=value'".into()),
            "-limit.stack.size" => {
                die("-limit.stack.size needs a size, e.g. -limit.stack.size=32M".into())
            }
            a if a.starts_with("-limit.stack.size=") => {
                o.stack = Some(
                    interp::parse_size(&a["-limit.stack.size=".len()..]).unwrap_or_else(|e| die(e)),
                );
            }
            "-limit.string.size" => {
                die("-limit.string.size needs a size, e.g. -limit.string.size=256M".into())
            }
            a if a.starts_with("-limit.string.size=") => {
                if o.string_size.is_some() {
                    die("-limit.string.size= was given twice".into());
                }
                o.string_size = Some(
                    interp::parse_string_size(&a["-limit.string.size=".len()..])
                        .unwrap_or_else(|e| die(e)),
                );
            }
            a if a.starts_with("-limit.call.depth=") => {
                o.call_depth = Some(max_arg(
                    a,
                    "-limit.call.depth=",
                    o.call_depth,
                    interp::MAX_LIMIT as usize,
                ));
            }
            "-limit.functions" | "-limit.set" | "-limit.call.depth" => {
                die(format!("{a} needs a number: {a}=N"))
            }
            a if a.starts_with("-limit.functions=") => {
                max_functions = Some(max_arg(
                    a,
                    "-limit.functions=",
                    max_functions,
                    MAX_MANY_LIMIT,
                ))
            }
            a if a.starts_with("-limit.set=") => {
                max_set = Some(max_arg(a, "-limit.set=", max_set, MAX_MANY_LIMIT))
            }
            a if inputs.take(a)
                || outputs.take(a)
                || data.take(a)
                || functions.take(a)
                || sets.take(a) => {}
            f if f.starts_with('-') && f.len() > 1 => die(format!("unknown option '{f}'")),
            f => {
                if let Some(set) = after_empty_set {
                    die(format!("{set} has an empty value and is followed by '{f}', which would be the output file: for the value ' {f}' quote the whole option (\"{set} {f}\"); for an empty value and an output file, give the output first or as -output={f}"));
                }
                positional.push(f.to_string())
            }
        }
    }
    functions.max = max_functions.unwrap_or(MAX_MANY);
    sets.max = max_set.unwrap_or(MAX_MANY);
    for f in [&inputs, &outputs, &data, &functions, &sets] {
        f.check_max();
    }
    assign(&mut inputs, &mut outputs, positional);
    if inputs.items.is_empty() {
        eprintln!("{USAGE}");
        std::process::exit(2);
    }
    o.function_dirs = functions.items;
    for kv in &sets.items {
        let (k, v) = kv
            .split_once('=')
            .unwrap_or_else(|| die("-set= needs name=value, as in -set=name=value".into()));
        if k.split('.').any(str::is_empty) {
            die(format!(
                "-set= needs a name before the =, without empty parts between dots: '{kv}'"
            ));
        }
        // each part is one level of nesting, so the same cap as a data file: deeper values overflow the stack when copied
        if k.split('.').count() > json::MAX_JSON_DEPTH {
            die(format!(
                "-set= name has more than {} parts",
                json::MAX_JSON_DEPTH
            ));
        }
        o.sets.push((k.to_string(), parse_scalar(v)));
    }
    check_counts(&inputs, &outputs);
    check_overwrites(&outputs, &[&inputs, &data]);
    if data.items.len() > 1 && data.items.len() != inputs.items.len() {
        die(format!("{} data file(s) but {} input file(s): give one data file for all inputs, or one per input", data.items.len(), inputs.items.len()));
    }
    for p in &data.items {
        let s = std::fs::read_to_string(p).unwrap_or_else(|e| die(format!("{p}: {e}")));
        let v = json::parse(&s).unwrap_or_else(|e| die(format!("{p}: {e}")));
        if !matches!(v, Value::Object(_)) {
            die(format!("{p}: a data file must be a json object ({{...}})"));
        }
        o.data.push((p.clone(), v));
    }
    // every input runs on its own interpreter; the first failure stops the rest
    for (n, file) in inputs.items.iter().enumerate() {
        let mut i = o.interpreter(n);
        let r = i.run_file(file);
        warn(&i.warnings);
        match r {
            Ok(out) => match outputs.items.get(n) {
                Some(path) => {
                    std::fs::write(path, out).unwrap_or_else(|e| die(format!("{path}: {e}")))
                }
                None => emit(&out),
            },
            Err(e) => die(e),
        }
    }
}

fn main() {
    // args() would panic on an argument that is not UTF-8 (a file name from another system): say which one instead
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| {
            a.into_string().unwrap_or_else(|a| {
                die(format!(
                    "argument is not valid UTF-8: {}",
                    a.to_string_lossy()
                ))
            })
        })
        .collect();
    run(&args);
}
