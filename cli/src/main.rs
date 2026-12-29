use engine::Session;
use engine::functions::{CONSTANTS, FUNCTIONS};
use engine::units::UNITS;
use reedline::{
    EditCommand, Emacs, KeyCode, KeyModifiers, Prompt, PromptEditMode, PromptHistorySearch,
    Reedline, ReedlineEvent, Signal, default_emacs_keybindings,
};
use std::borrow::Cow;
use std::io::{BufRead, IsTerminal, stdin};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: calc [OPTIONS] [EXPRESSION]...

With no expression, opens a prompt, or reads one expression per line from a pipe.

  -a, --all         print every form, not just the simplest
  -d, --digits N    significant digits in decimals (default 12, at most 1000)
  -h, --help        show this help";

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
    let form = format!("{} {}/{}", view.label, session.form() + 1, session.views().len());
    let units = session.units().len();
    let unit = if units > 1 { format!(", unit {}/{units}", session.unit() + 1) } else { String::new() };
    Some(format!("= {}   [{form}{unit}]", view.text))
}

fn prompt(digits: usize) -> std::io::Result<()> {
    let mut keys = default_emacs_keybindings();
    let mut bind = |modifier, code, command: &str| {
        keys.add_binding(modifier, code, ReedlineEvent::ExecuteHostCommand(command.into()));
    };
    bind(KeyModifiers::NONE, KeyCode::Tab, "next");
    bind(KeyModifiers::SHIFT, KeyCode::BackTab, "previous");
    bind(KeyModifiers::ALT, KeyCode::Char('m'), "digits");
    bind(KeyModifiers::ALT, KeyCode::Char('u'), "next unit");
    // Terminals differ in how they report this one.
    bind(KeyModifiers::ALT, KeyCode::Char('U'), "previous unit");
    bind(KeyModifiers::ALT | KeyModifiers::SHIFT, KeyCode::Char('U'), "previous unit");
    bind(KeyModifiers::ALT | KeyModifiers::SHIFT, KeyCode::Char('u'), "previous unit");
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
            Signal::HostCommand(command) => match command.as_str() {
                "next" => session.next(),
                "previous" => session.previous(),
                "next unit" => session.next_unit(),
                "previous unit" => session.previous_unit(),
                _ => session.more_digits(),
            },
            Signal::CtrlC(_) => editor.run_edit_commands(&[EditCommand::Clear]),
            _ => return Ok(()),
        }
    }
}

/// Prints one result, returning whether it succeeded.
fn print(session: &mut Session, text: &str, all: bool) -> bool {
    match session.enter(text) {
        Ok(views) if all => {
            views.iter().for_each(|v| println!("{:<18} {}", v.label, v.text));
            session.other_units().iter().for_each(|text| println!("{:<18} {text}", "other unit"));
            true
        }
        Ok(views) => {
            println!("{}", views[0].text);
            true
        }
        Err(e) => {
            eprintln!("error: {e}");
            false
        }
    }
}

fn main() -> ExitCode {
    let (mut all, mut digits, mut inputs) = (false, engine::DEFAULT_DIGITS, vec![]);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-a" | "--all" => all = true,
            "-h" | "--help" => {
                println!("{USAGE}\n\n{}", help());
                return ExitCode::SUCCESS;
            }
            "-d" | "--digits" => match args.next().and_then(|n| n.parse().ok()) {
                Some(n) if (1..=1000).contains(&n) => digits = n,
                _ => {
                    eprintln!("error: --digits needs a number from 1 to 1000");
                    return ExitCode::from(2);
                }
            },
            _ if arg.starts_with("--") => {
                eprintln!("error: unknown option {arg}\n\n{USAGE}");
                return ExitCode::from(2);
            }
            _ => inputs.push(arg), // may start with '-', as in -2+3
        }
    }

    let mut session = Session::new(digits);
    let mut ok = true;
    if !inputs.is_empty() {
        for text in &inputs {
            ok &= print(&mut session, text, all);
        }
    } else if stdin().is_terminal() {
        if let Err(e) = prompt(digits) {
            eprintln!("error: {e}");
            ok = false;
        }
    } else {
        for line in stdin().lock().lines() {
            match line {
                Ok(line) if line.trim().is_empty() => {}
                Ok(line) => ok &= print(&mut session, &line, all),
                Err(e) => {
                    eprintln!("error: {e}");
                    ok = false;
                    break;
                }
            }
        }
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
