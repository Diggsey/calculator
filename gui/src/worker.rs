//! Runs calculations away from whatever draws the window, which some take long enough to
//! freeze. They go back and forth as plain data, as on the web nothing can be shared.

use eframe::egui::Context;
use engine::{DEFAULT_DIGITS, Session};
use serde::{Deserialize, Serialize};
use std::cell::OnceCell;

#[cfg(not(target_arch = "wasm32"))]
#[path = "lane/thread.rs"]
mod lane;
#[cfg(target_arch = "wasm32")]
#[path = "lane/web.rs"]
pub mod lane;

use lane::Lane;

#[derive(Serialize, Deserialize)]
pub enum Request {
    Enter(String),
    Form(usize),
    NextForm,
    PreviousForm,
    Unit(usize),
    NextUnit,
    PreviousUnit,
    MoreDigits,
    /// Starts again with these stored values, from `Session::save`.
    Restore(String),
}

#[derive(Serialize, Deserialize)]
pub enum Task {
    Do(Request),
    /// Works out some text with these stored values, without changing anything.
    Preview { values: String, text: String },
    /// Writes out these stored values.
    List(String),
    /// Goes back to these stored values after something went wrong.
    Recover(String),
}

#[derive(Serialize, Deserialize)]
pub enum Answer {
    Reply(Reply),
    Preview(Preview),
    /// Names, and what they stand for.
    Values(Vec<(String, String)>),
    Recovered,
}

/// How things stand after a request.
#[derive(Serialize, Deserialize)]
pub struct Reply {
    /// Whether this is the result of `Request::Enter`.
    pub entered: bool,
    pub state: State,
    /// The stored values, for `Request::Restore`.
    pub saved: String,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct Preview {
    /// What was typed.
    pub text: String,
    /// Its simplest form, or nothing if it isn't a finished expression.
    pub result: Option<String>,
    /// The units it could be shown in, starting with the one it is in.
    pub units: Vec<String>,
}

/// What there is to show of a `Session`.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct State {
    /// The forms of the last answer, if there is one.
    pub views: Vec<View>,
    /// Which of them is shown.
    pub form: usize,
    /// The units that it can be shown in.
    pub units: Vec<String>,
    pub unit: usize,
    /// What there are stored values for.
    pub names: Vec<String>,
}

/// As in the engine.
#[derive(Clone, Serialize, Deserialize)]
pub struct View {
    pub label: String,
    pub text: String,
    pub number: String,
    pub input: String,
    pub exact: bool,
}

impl State {
    fn of(session: &Session) -> State {
        let view = |v: &engine::View| View {
            label: v.label.into(),
            text: v.text.clone(),
            number: v.number.clone(),
            input: v.input.clone(),
            exact: v.is_exact(),
        };
        State {
            views: session.views().iter().map(view).collect(),
            form: session.form(),
            units: session.units(),
            unit: session.unit(),
            names: session.names().into_iter().map(String::from).collect(),
        }
    }

    pub fn shown(&self) -> Option<&View> {
        self.views.get(self.form)
    }
}

/// Does the work, wherever that is.
pub struct Calculator {
    session: Session,
    /// The stored values that `session` was given for a preview.
    values: String,
}

impl Default for Calculator {
    fn default() -> Calculator {
        Calculator { session: Session::new(DEFAULT_DIGITS), values: String::new() }
    }
}

impl Calculator {
    pub fn run(&mut self, task: Task) -> Answer {
        match task {
            Task::Do(request) => {
                let entered = matches!(request, Request::Enter(_));
                let error = self.apply(request).err();
                Answer::Reply(Reply { entered, state: State::of(&self.session), saved: self.session.save(), error })
            }
            Task::Preview { values, text } => {
                self.recall(values);
                let mut session = self.session.clone();
                let result = session.enter(&text).ok().map(|views| views[0].text.clone());
                let units = if result.is_some() { session.units() } else { vec![] };
                Answer::Preview(Preview { text, result, units })
            }
            Task::List(values) => {
                self.recall(values);
                let value = |name: &str| Some((name.to_string(), self.session.value(name)?));
                Answer::Values(self.session.names().into_iter().filter_map(value).collect())
            }
            Task::Recover(values) => {
                self.recall(values);
                Answer::Recovered
            }
        }
    }

    /// Has these stored values and no others.
    fn recall(&mut self, values: String) {
        if self.values != values {
            self.session = Session::new(DEFAULT_DIGITS);
            self.session.restore(&values);
            self.values = values;
        }
    }

    fn apply(&mut self, request: Request) -> Result<(), String> {
        let session = &mut self.session;
        match request {
            Request::Enter(text) => return session.enter(&text).map(|_| ()).map_err(|e| e.to_string()),
            Request::Unit(i) => return session.select_unit(i).map_err(|e| e.to_string()),
            Request::Restore(saved) => {
                *session = Session::new(DEFAULT_DIGITS);
                let lost = session.restore(&saved);
                if !lost.is_empty() {
                    return Err(format!("couldn't bring back {}", lost.join(", ")));
                }
            }
            Request::Form(i) => session.select_form(i),
            Request::NextForm => session.next(),
            Request::PreviousForm => session.previous(),
            Request::NextUnit => session.next_unit(),
            Request::PreviousUnit => session.previous_unit(),
            Request::MoreDigits => session.more_digits(),
        }
        Ok(())
    }
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
impl Task {
    /// What to say if it brought down whatever was doing it, which had these stored values.
    pub fn failed(&self, values: &str, problem: &str) -> Answer {
        match self {
            Task::Do(request) => {
                let names = values.lines().filter_map(|line| line.split('\t').next()).filter(|name| *name != "ans");
                Answer::Reply(Reply {
                    entered: matches!(request, Request::Enter(_)),
                    state: State { names: names.map(String::from).collect(), ..State::default() },
                    saved: values.into(),
                    error: Some(problem.into()),
                })
            }
            Task::Preview { text, .. } => {
                Answer::Preview(Preview { text: text.clone(), result: None, units: vec![] })
            }
            Task::List(_) => Answer::Values(vec![]),
            Task::Recover(_) => Answer::Recovered,
        }
    }
}

pub struct Worker {
    ctx: Context,
    requests: Lane,
    /// Separate, so that a slow one doesn't hold up Enter.
    previews: Lane,
    /// Only started when it is wanted.
    lists: OnceCell<Lane>,
    previewing: bool,
    /// The latest preview wanted, if there was already one being worked out.
    next: Option<Task>,
}

impl Worker {
    pub fn new(ctx: &Context) -> Worker {
        Worker {
            ctx: ctx.clone(),
            requests: Lane::new(ctx),
            previews: Lane::new(ctx),
            lists: OnceCell::new(),
            previewing: false,
            next: None,
        }
    }

    pub fn send(&self, request: Request) {
        self.requests.send(Task::Do(request));
    }

    /// Works out what `text` would give.
    pub fn preview(&mut self, values: String, text: String) {
        let task = Task::Preview { values, text };
        if self.previewing {
            // Only the latest is still wanted.
            self.next = Some(task);
        } else {
            self.previews.send(task);
            self.previewing = true;
        }
    }

    /// Works out how to write each stored value.
    pub fn list(&self, values: String) {
        self.lists.get_or_init(|| Lane::new(&self.ctx)).send(Task::List(values));
    }

    pub fn receive(&mut self) -> Option<Answer> {
        if let Some(answer) = self.requests.receive().or_else(|| self.lists.get()?.receive()) {
            return Some(answer);
        }
        let answer = self.previews.receive()?;
        if matches!(answer, Answer::Preview(_)) {
            self.previewing = false;
            if let Some(task) = self.next.take() {
                self.previews.send(task);
                self.previewing = true;
            }
        }
        Some(answer)
    }
}
