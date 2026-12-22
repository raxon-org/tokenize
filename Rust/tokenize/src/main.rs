#![forbid(unsafe_code)] // no unsafe Rust in this program; the compiler rejects any that is added
//! `tokenize`: the tokenize mode of `raxon_rax`, on its own. Compiles `.rax` files to json.

use raxon_tokenize::{compile_file_with, parse_size, Options};

fn die(msg: String) -> ! {
    eprintln!("error: {msg}");
    std::process::exit(1)
}

/// Writes `text` to stdout. When the reader has gone away (`tokenize ... | head -1`) it exits quietly with 141
/// (128 + SIGPIPE), like other command line tools, instead of panicking the way `print!` does.
fn emit(text: &str) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|_| out.flush()) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => std::process::exit(141),
        Err(e) => die(format!("cannot write to stdout: {e}")),
    }
}

const USAGE: &str = "usage: tokenize <input.rax> [output.json] [-compact] [-limit.memory=64M] [-limit.nesting=1024]   (compile to json: to the output file, or stdout)
       the input and output can also be options: -input=a.rax -output=a.json, or several: -input[]=a.rax -input[]=b.rax -output[]=a.json -output[]=b.json
       -limit.memory=<size> sets the stack size: bytes or with a K, M, G or T suffix, at least 1M
       -limit.nesting=<number> sets how deep calls and arrays may nest: 1 to 100000 (default 1024)";

/// Most values `-input` and `-output` can take.
const MAX_FILES: usize = 4096;
/// Highest number `-limit.nesting=` accepts.
const MAX_NESTING: usize = 100_000;

/// The values of an option given as `-name=a` (once) or `-name[]=a -name[]=b` (several): `-input`, `-output`.
struct Files {
    name: &'static str,
    items: Vec<String>,
    single: bool,
    array: bool,
}

impl Files {
    fn file(name: &'static str) -> Files {
        Files {
            name,
            items: vec![],
            single: false,
            array: false,
        }
    }

    /// Dies when more values were given than `MAX_FILES` allows.
    fn check_max(&self) {
        if self.items.len() > MAX_FILES {
            die(format!("-{} accepts at most {MAX_FILES} files", self.name));
        }
    }

    /// Takes `a` if it is `-name=value` or `-name[]=value`.
    fn take(&mut self, a: &str) -> bool {
        let n = self.name;
        if a == format!("-{n}") || a == format!("-{n}[]") {
            die(format!("-{n} needs a file: -{n}=file or -{n}[]=file"));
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
                "-{n}{}= needs a file",
                if is_array { "[]" } else { "" }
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
                    "-{n}= was given twice; use -{n}[]= for several files"
                ));
            }
            self.single = true;
        }
        self.items.push(value.to_string());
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

/// An output file must not be an input file (it would be overwritten before it is read), and no two inputs may
/// write to the same file (the second would replace the first).
fn check_overwrites(outputs: &Files, inputs: &Files) {
    // each path is resolved once: per pair, 4096 files took over half a minute
    if outputs.items.is_empty() {
        return;
    }
    let mut seen = std::collections::HashSet::new();
    let read: std::collections::HashMap<_, _> = inputs
        .items
        .iter()
        .rev()
        .map(|r| (full_path(r), r))
        .collect();
    for out in &outputs.items {
        let o = full_path(out);
        if seen.contains(&o) {
            die(format!(
                "output file '{out}' is given twice; each input needs its own output"
            ));
        }
        if let Some(r) = read.get(&o) {
            die(format!(
                "output file '{out}' is also the input file '{r}'; it would be overwritten"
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

/// Compiles each input to json, into its output file or onto stdout. `-compact` prints one line,
/// `-limit.memory=` sets the stack size of the tokenizer thread, `-limit.nesting=` how deep calls and arrays may nest.
fn tokenize(args: &[String]) {
    let (mut inputs, mut outputs) = (Files::file("input"), Files::file("output"));
    let mut positional = vec![];
    let mut compact = false;
    let (mut memory, mut nesting): (Option<usize>, Option<usize>) = (None, None);
    for a in args {
        match a.as_str() {
            "-compact" => compact = true,
            "-limit.memory" | "-limit.memory=" => {
                die("-limit.memory needs a size, e.g. -limit.memory=64M".into())
            }
            a if a.starts_with("-limit.memory=") => {
                if memory.is_some() {
                    die("-limit.memory= was given twice".into());
                }
                memory = Some(parse_size(&a["-limit.memory=".len()..]).unwrap_or_else(|e| die(e)));
            }
            "-limit.nesting" | "-limit.nesting=" => {
                die("-limit.nesting needs a number, e.g. -limit.nesting=2048".into())
            }
            a if a.starts_with("-limit.nesting=") => {
                if nesting.is_some() {
                    die("-limit.nesting= was given twice".into());
                }
                nesting = match a["-limit.nesting=".len()..].parse::<usize>() {
                    Ok(n) if (1..=MAX_NESTING).contains(&n) => Some(n),
                    _ => die(format!("-limit.nesting= needs a whole number from 1 to {MAX_NESTING}, as in -limit.nesting=2048")),
                };
            }
            a if inputs.take(a) || outputs.take(a) => {}
            f if f.starts_with('-') && f.len() > 1 => die(format!("unknown option '{f}'")),
            f => positional.push(f.to_string()),
        }
    }
    for f in [&inputs, &outputs] {
        f.check_max();
    }
    assign(&mut inputs, &mut outputs, positional);
    if inputs.items.is_empty() {
        eprintln!("{USAGE}");
        std::process::exit(2);
    }
    check_counts(&inputs, &outputs);
    check_overwrites(&outputs, &inputs);
    let defaults = Options::default();
    let options = Options {
        stack_size: memory.unwrap_or(defaults.stack_size),
        nesting: nesting.unwrap_or(defaults.nesting),
    };
    // every input is compiled before anything is written: an error in a later file leaves no partial output behind
    let jsons: Vec<String> = inputs
        .items
        .iter()
        .map(|file| {
            compile_file_with(file, &options)
                .map(|v| v.to_json(!compact))
                .unwrap_or_else(|e| die(e))
        })
        .collect();
    for (n, json) in jsons.into_iter().enumerate() {
        match outputs.items.get(n) {
            Some(path) => {
                std::fs::write(path, json).unwrap_or_else(|e| die(format!("{path}: {e}")))
            }
            None => emit(&format!("{json}\n")),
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
    tokenize(&args);
}
