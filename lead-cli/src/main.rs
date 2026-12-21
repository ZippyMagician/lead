#![allow(unused_doc_comments)]

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(feature = "readline")]
mod hl;

use std::borrow::Cow;
use std::cell::RefCell;
use std::env;
use std::ffi::{OsStr, OsString};
use std::io::{self, IsTerminal, Read};
#[cfg(feature = "readline")]
use std::path::PathBuf;
use std::process;
use std::rc::Rc;

use lead_core::exec::Exec;
use lead_core::lex::Lexer;
use lead_core::parse::Parser;
use lead_core::scope::{Scope, new_scope};
use lead_core::types::list::{Array, List};
use lead_core::utils::{Arena, error::Status, heap::Heap};

#[cfg(feature = "readline")]
use rustyline::{Cmd, Config, Editor, KeyCode, KeyEvent, Modifiers, error::ReadlineError};

#[derive(Debug, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    Cli,
    File(OsString),
}

#[derive(Debug, Default)]
struct Args {
    pub zero: bool,
    pub debug: bool,
    pub io: i64,
    pub eval: bool,
    #[cfg(feature = "readline")]
    pub history: OsString,

    pub mode: Mode,
    // ...
}

#[cfg(unix)]
fn os_str_to_bytes(s: &OsStr) -> Cow<'_, [u8]> {
    use std::os::unix::ffi::OsStrExt;
    Cow::Borrowed(s.as_bytes())
}

#[cfg(not(unix))]
fn os_str_to_bytes(s: &OsStr) -> Cow<'_, [u8]> {
    Cow::Owned(s.to_string_lossy().into_owned().into_bytes())
}

fn help(msg: &str) -> ! {
    println!("{msg}\n{HELP}");
    process::exit(1)
}

fn parse_args() -> Args {
    let mut args: Args = Default::default();
    // Default history file path
    #[cfg(feature = "readline")]
    {
        args.history = home_dir().unwrap_or("".into()).join("lead_history.txt").into();
    }

    let mut os_args = env::args_os().skip(1);
    while let Some(arg) = os_args.next() {
        let bytes = os_str_to_bytes(arg.as_os_str());
        match bytes.as_ref() {
            b"-h" | b"-help" | b"-?" => help(HEADER),
            b"-0" => args.zero = true,
            b"-debug" => args.debug = true,
            b"-io" => {
                let Some(Some(num)) = os_args.next().map(|s| s.to_str()?.parse::<i64>().ok())
                else {
                    help("Missing argument / invalid parameter (expected integer).")
                };
                args.io = num;
            }
            b"-e" => args.eval = true,
            #[cfg(feature = "readline")]
            b"-H" | b"-history" => {
                let Some(path) = os_args.next() else { help("Missing argument (expected file).") };
                args.history = path;
            }
            _ if bytes[0] != b'-' => args.mode = Mode::File(arg),
            _ => help("Invalid command."),
        }
    }

    if args.debug {
        println!("{args:?}");
    }

    args
}

// SAFETY: buffer initialized empty, cleared by `Parser::deconstruct`, thus casting the lifetime is
// fine
fn eval<'a>(
    code: &str, args: &Args, parse_buf: Vec<&str>, exec: &mut Exec, scope: &Scope, arena: &Arena,
) -> (Status, Vec<&'a str>) {
    use std::mem::transmute;

    let mut lexer = Lexer::new(code);
    let e = lexer.tokenize();
    if args.debug {
        println!("{:?}", lexer.tokens());
    }

    if let Err(e) = e {
        return unsafe { (Err(e), transmute(parse_buf)) };
    }

    let mut parser = Parser::new_with(arena.clone(), scope.clone(), parse_buf, lexer.tokens());
    let e = parser.parse();
    if args.debug {
        println!("{:?}", &parser.borrow_nodes());
    }

    if let Err(e) = e {
        let (_, parse_buf) = parser.deconstruct();
        return unsafe { (Err(e), transmute(parse_buf)) };
    }

    let (nodes, parse_buf) = parser.deconstruct();
    if let Err(e) = exec.exec(nodes) {
        exec.right = None;
        return unsafe { (Err(e), transmute(parse_buf)) };
    }

    unsafe { (Ok(()), transmute(parse_buf)) }
}

#[cfg(not(feature = "readline"))]
type Res = io::Result<()>;
#[cfg(feature = "readline")]
type Res = rustyline::Result<()>;

fn main() -> Res {
    let arena = Rc::new(RefCell::new(Heap::new()));
    let scope = new_scope();

    let mut exec = Exec::new(arena.clone(), scope.clone());
    let mut parse_buf = Vec::new();
    let mut result;

    let args = parse_args();

    // Pass argument values
    let s = scope.borrow();
    if args.zero {
        _ = s.write_internal("RANGEI", false.into());
    }
    if args.io != 0 {
        _ = s.write_internal("IO", args.io.into());
    }

    // stdin
    let mut stdin = io::stdin();
    let mut buf = String::new();
    if !stdin.is_terminal() {
        stdin.read_to_string(&mut buf)?;
    }
    if args.eval && buf != "" {
        exec.silent = true;
        (result, parse_buf) = eval(&buf, &args, parse_buf, &mut exec, &scope, &arena);
        if let Err(e) = result {
            println!("{e}");
            std::process::exit(1);
        }
        exec.silent = false;
        let val = exec.right.unwrap_or_else(|| List::Integers(Array::<i64>::empty()).into());
        exec.right = None;
        _ = s.write_internal("I", val);
    } else {
        s.pass_stdin(&buf);
    }
    drop(stdin);

    drop(s);

    if let Mode::File(f) = &args.mode {
        if let Ok(program) = std::fs::read_to_string(f) {
            (result, _) = eval(&program, &args, parse_buf, &mut exec, &scope, &arena);
            if let Err(e) = result {
                println!("{e}");
                process::exit(1);
            }

            process::exit(0);
        } else {
            help(&format!("File {f:?} not found."));
        }
    }

    println!("{}:", HEADER);

    #[cfg(not(feature = "readline"))]
    {
        use std::io::Write;

        let stdin = io::stdin();
        let mut stdout = io::stdout();
        let mut buf = String::with_capacity(100);
        loop {
            print!("    ");
            stdout.flush()?;

            buf.clear();
            if stdin.read_line(&mut buf)? == 0 {
                break;
            }

            let line = buf.trim_end_matches('\r');
            (result, parse_buf) = eval(&line, &args, parse_buf, &mut exec, &scope, &arena);
            if let Err(e) = result {
                println!("{e}");
            }
        }
        Ok(())
    }

    #[cfg(feature = "readline")]
    {
        // https://docs.rs/crate/rustyline/latest/source/examples/example.rs
        let config =
            Config::builder().history_ignore_space(true).check_cursor_position(true).build();
        let mut rl = Editor::<hl::LeadHighlighter, _>::with_default(config)?;
        rl.bind_sequence(KeyEvent::alt('n'), Cmd::HistorySearchForward);
        rl.bind_sequence(KeyEvent::alt('p'), Cmd::HistorySearchBackward);
        rl.bind_sequence(KeyEvent(KeyCode::Up, Modifiers::ALT), Cmd::PreviousHistory);
        rl.bind_sequence(KeyEvent(KeyCode::Down, Modifiers::ALT), Cmd::NextHistory);

        rl.bind_sequence(KeyEvent(KeyCode::Tab, Modifiers::NONE), Cmd::Insert(1, "\t".to_string()));
        rl.bind_sequence(KeyEvent::ctrl('n'), Cmd::Insert(1, "\n".to_string()));

        if rl.load_history(&args.history).is_err() {
            println!("No previous history.");
        }
        loop {
            match rl.readline("    ") {
                Ok(line) if line.as_str() == "[]help" => {
                    println!("CLI wraps standard readline keybinds, as well as:");
                    println!("  <Alt-N>       Search history -- fwd");
                    println!("  <Alt-P>       Search history -- back");
                    println!("  <Alt-Up>      Move back through history");
                    println!("  <Alt-Down>    Move forward through history");
                    println!("  <Ctrl-N>      Insert literal newline");
                    println!("See specs/README.md for language overview");
                    println!("History file location: {:?}", args.history);
                }
                Ok(line) => {
                    rl.add_history_entry(line.as_str())?;
                    (result, parse_buf) = eval(&line, &args, parse_buf, &mut exec, &scope, &arena);
                    if let Err(e) = result {
                        println!("\x1b[31;1m{e}\x1b[0m");
                    }
                }
                Err(ReadlineError::Interrupted | ReadlineError::Eof) => break,
                Err(e) => {
                    println!("{e}");
                    break;
                }
            }
        }
        rl.append_history(&args.history)
    }
}

#[cfg(feature = "readline")]
#[inline]
fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(p) = env::var_os("USERPROFILE").filter(|p| !p.is_empty()) {
            return Some(PathBuf::from(p));
        }
        match (env::var_os("HOMEDRIVE"), env::var_os("HOMEPATH")) {
            (Some(drive), Some(path)) => {
                let mut p = PathBuf::from(drive);
                p.push(path);
                Some(p)
            }
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        env::var_os("HOME").filter(|p| !p.is_empty()).map(PathBuf::from)
    }
}

macro_rules! concat_str {
    ($($s:expr),+ $(,)?) => {{
        const LEN: usize = 0 $(+ $s.len())+;
        const BYTES: [u8; LEN] = {
            let mut out = [0u8; LEN];
            let mut pos = 0;
            $(
                let b = $s.as_bytes();
                let mut i = 0;
                while i < b.len() {
                    out[pos] = b[i];
                    i += 1;
                    pos += 1;
                }
            )+
            assert!(pos == LEN);
            out
        };
        unsafe { ::std::str::from_utf8_unchecked(&BYTES) }
    }};
}

const HEADER: &str = concat_str!("lead (", lead_core::VERSION, ")");
const HELP: &str = r#"Usage:
    lead <file> [flags] - Runs file
    lead [flags]        - Runs CLI

Flags:
    -h | -help | -?     - Show this help message
    -H | -history       - Override history file loc for CLI
    -debug              - Debug information
    -0                  - Swaps 0 & 1 range symbols ([]RANGEI:0)
    -e                  - Eval STDIN
    -io <number>        - Sets []IO"#;
