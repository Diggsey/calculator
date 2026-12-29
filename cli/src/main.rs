use engine::functions::{CONSTANTS, FUNCTIONS};
use engine::units::UNITS;
use engine::{MAX_DIGITS, Session};
use reedline::{
    EditCommand, Emacs, KeyCode, KeyModifiers, Prompt, PromptEditMode, PromptHistorySearch, Reedline, ReedlineEvent, Signal,
    default_emacs_keybindings,
};
use std::borrow::Cow;
use std::io::{self, BufRead, IsTerminal, Write, stdin, stdout};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: calc [OPTIONS] [--] [EXPRESSION]...

With no expression, opens a prompt, or reads one expression per line from a pipe.

  -a, --all         print every form, not just the simplest
  -d, --digits N    significant digits in decimals (default 12, at most 1000)
  -h, --help        show this help
  --                treat everything after this as expressions";

const KEYS: &str = "\
Tab / Shift+Tab  next / previous form      Alt+M   more digits
Alt+U / Alt+Shift+U  next / previous unit  Ctrl+D  quit";
const SYNTAX: &str = "\
Operators  + - * / ^ ! % mod |x| and implied products such as 2pi
Angles     plain numbers are radians; or sin(30°), sin(30 deg), asin(1/2) to deg
Units      5 km, 3 m/s^2, 60 mph to km/h, 20 °C to °F, 30 dBm to W; any SI prefix works
Names      x = 3/4 stores a value; ans is the last answer";

/// A heading, then as many names as fit on each line.
fn listing(heading: &str, names: impl Iterator<Item = &'static str>) -> String {
    let mut lines = vec![format!("{heading:<10}")];
    for name in names {
        if lines[lines.len() - 1].chars().count() + 1 + name.len() > 80 {
            lines.push(" ".repeat(10));
        }
        let last = lines.len() - 1;
        lines[last] += &format!(" {name}");
    }
    lines.join("\n")
}

fn help() -> String {
    // Those with a single argument are clear enough from their names.
    let functions = FUNCTIONS.iter().map(|f| if f.arguments == (1, 1) { f.name } else { f.usage });
    let functions = listing("Functions", functions);
    let constants = listing("Constants", CONSTANTS.iter().map(|c| c.name));
    let units = listing("Symbols", UNITS.iter().map(|u| u.symbol));
    format!("{KEYS}\n{functions}\n{constants}\n{SYNTAX}\n{units}")
}

struct Line(Option<String>);

impl Prompt for Line {
    fn render_prompt_left(&self) -> Cow<'_, str> {
        self.0.as_ref().map_or("".into(), |s| format!("{s}\n").into())
    }
    fn render_prompt_right(&self) -> Cow<'_, str> {
        "".into()
    }
    fn render_prompt_indicator(&self, _: PromptEditMode) -> Cow<'_, str> {
        "> ".into()
    }
    fn render_prompt_multiline_indicator(&self) -> Cow<'_, str> {
        "  ".into()
    }
    fn render_prompt_history_search_indicator(&self, search: PromptHistorySearch) -> Cow<'_, str> {
        format!("(search: {}) ", search.term).into()
    }
}

/// The text above the input line.
fn status(session: &Session) -> Option<String> {
    let view = session.shown()?;
    let form = format!("{} {}/{}", view.label(), session.form() + 1, session.views().len());
    let units = session.units().len();
    let unit = if units > 1 { format!(", unit {}/{units}", session.unit() + 1) } else { String::new() };
    Some(format!("= {}   [{form}{unit}]", view.text))
}

/// What the keys do that aren't for typing.
#[derive(Clone, Copy)]
enum Command {
    Next,
    Previous,
    NextUnit,
    PreviousUnit,
    MoreDigits,
}

impl Command {
    const ALL: [Command; 5] = [Command::Next, Command::Previous, Command::NextUnit, Command::PreviousUnit, Command::MoreDigits];

    /// The editor can only pass on some text.
    fn name(self) -> &'static str {
        match self {
            Command::Next => "next",
            Command::Previous => "previous",
            Command::NextUnit => "next unit",
            Command::PreviousUnit => "previous unit",
            Command::MoreDigits => "more digits",
        }
    }

    fn run(self, session: &mut Session) {
        match self {
            Command::Next => session.next(),
            Command::Previous => session.previous(),
            Command::NextUnit => session.next_unit(),
            Command::PreviousUnit => session.previous_unit(),
            Command::MoreDigits => session.more_digits(),
        }
    }
}

fn prompt(digits: usize) -> io::Result<()> {
    let mut keys = default_emacs_keybindings();
    let mut bind = |modifier, code, command: Command| {
        keys.add_binding(modifier, code, ReedlineEvent::ExecuteHostCommand(command.name().into()));
    };
    bind(KeyModifiers::NONE, KeyCode::Tab, Command::Next);
    bind(KeyModifiers::SHIFT, KeyCode::BackTab, Command::Previous);
    bind(KeyModifiers::ALT, KeyCode::Char('m'), Command::MoreDigits);
    bind(KeyModifiers::ALT, KeyCode::Char('u'), Command::NextUnit);
    // Terminals differ in how they report this one.
    bind(KeyModifiers::ALT, KeyCode::Char('U'), Command::PreviousUnit);
    bind(KeyModifiers::ALT | KeyModifiers::SHIFT, KeyCode::Char('U'), Command::PreviousUnit);
    bind(KeyModifiers::ALT | KeyModifiers::SHIFT, KeyCode::Char('u'), Command::PreviousUnit);
    let mut editor = Reedline::create().with_edit_mode(Box::new(Emacs::new(keys)));
    let mut session = Session::new(digits);
    let mut message = Some("Exact calculator. Type help for keys and functions.".to_string());
    loop {
        let above = message.clone().or_else(|| status(&session));
        match editor.read_line(&Line(above))? {
            Signal::Success(line) => match line.trim() {
                "" => {}
                "help" | "?" => message = Some(help()),
                "quit" | "exit" => return Ok(()),
                line => message = session.enter(line).err().map(|e| format!("error: {e}")),
            },
            Signal::HostCommand(name) => {
                Command::ALL.into_iter().filter(|c| c.name() == name).for_each(|c| c.run(&mut session));
                // The answer has changed, so show that rather than any help.
                message = None;
            }
            Signal::CtrlC(_) => editor.run_edit_commands(&[EditCommand::Clear]),
            _ => return Ok(()),
        }
    }
}

/// Works out one line and writes the result, returning whether it succeeded.
fn show(session: &mut Session, text: &str, all: bool) -> io::Result<bool> {
    let mut out = stdout().lock();
    match session.enter(text) {
        Ok(views) if all => {
            views.iter().try_for_each(|v| writeln!(out, "{:<18} {}", v.label(), v.text))?;
            session.other_units().iter().try_for_each(|text| writeln!(out, "{:<18} {text}", "other unit"))?;
        }
        Ok(views) => writeln!(out, "{}", views[0].text)?,
        Err(e) => {
            eprintln!("error: {e}");
            return Ok(false);
        }
    }
    Ok(true)
}

/// Works out each line piped in.
fn read_lines(session: &mut Session, all: bool) -> io::Result<bool> {
    let mut ok = true;
    for (i, line) in stdin().lock().split(b'\n').enumerate() {
        let line = line?;
        // Some programs mark the start of a file as being UTF-8.
        let line = if i == 0 { line.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&line) } else { &line };
        match std::str::from_utf8(line) {
            Ok(text) if text.trim().is_empty() => {}
            Ok(text) => ok &= show(session, text.trim_end_matches('\r'), all)?,
            Err(_) => {
                eprintln!("error: line {} isn't UTF-8 text", i + 1);
                ok = false;
            }
        }
    }
    Ok(ok)
}

/// Deeply nested input takes more stack than a program gets by default.
const STACK: usize = 64 << 20;

fn main() -> ExitCode {
    let work = std::thread::Builder::new().stack_size(STACK).spawn(run).expect("a thread can be started");
    match work.join().expect("errors are reported rather than panicking") {
        Ok(code) => code,
        // Whatever was reading the output has seen enough, as with `| head`.
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> io::Result<ExitCode> {
    let (mut all, mut digits, mut inputs) = (false, engine::DEFAULT_DIGITS, vec![]);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-a" | "--all" => all = true,
            "-h" | "--help" => {
                writeln!(stdout(), "{USAGE}\n\n{}", help())?;
                return Ok(ExitCode::SUCCESS);
            }
            "-d" | "--digits" => match args.next().and_then(|n| n.parse().ok()) {
                Some(n) if (1..=MAX_DIGITS).contains(&n) => digits = n,
                _ => {
                    eprintln!("error: --digits needs a number from 1 to {MAX_DIGITS}");
                    return Ok(ExitCode::from(2));
                }
            },
            "--" => inputs.extend(args.by_ref()),
            // --5+3 is a calculation, though.
            _ if arg.strip_prefix("--").is_some_and(|rest| rest.starts_with(char::is_alphabetic)) => {
                eprintln!("error: unknown option {arg}\n\n{USAGE}");
                return Ok(ExitCode::from(2));
            }
            _ => inputs.push(arg), // may start with '-', as in -2+3
        }
    }

    let mut session = Session::new(digits);
    let mut ok = true;
    if !inputs.is_empty() {
        for text in &inputs {
            ok &= show(&mut session, text, all)?;
        }
    } else if stdin().is_terminal() {
        prompt(digits)?;
    } else {
        ok = read_lines(&mut session, all)?;
    }
    Ok(if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE })
}
