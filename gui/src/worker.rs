//! Runs calculations away from whatever draws the window, which some take long enough to
//! freeze. They go back and forth as plain data, as on the web nothing can be shared.

use crate::lane::Lane;
use eframe::egui::Context;
use engine::{ANSWER, DEFAULT_DIGITS, Layout, Session};
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Clone, Serialize, Deserialize)]
pub enum Request {
    Enter(String),
    Form(usize),
    NextForm,
    PreviousForm,
    /// Changes between the decimal and the simplest form.
    ToggleDecimal,
    Unit(usize),
    NextUnit,
    PreviousUnit,
    MoreDigits,
    /// Starts again with these stored values, from `Session::save`.
    Restore(String),
}

#[derive(Clone, Serialize, Deserialize)]
pub enum Task {
    Do(Request),
    /// Works out some text with these stored values, without changing anything.
    Preview {
        values: String,
        text: String,
    },
    /// Writes out these stored values.
    List(String),
    /// Goes back to these stored values after something went wrong.
    Recover(String),
    /// Keeps these stored values without trying to use them.
    SetAside(String),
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
    pub result: Option<View>,
    /// The units it could be converted to, starting with the one it is in.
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
    /// The units that the last answer can be converted to.
    pub conversions: Vec<String>,
    /// Its digits, to type in, if there are any.
    pub decimal: Option<String>,
    /// Whether `ans` stands for anything.
    pub has_answer: bool,
    /// What there are stored values for.
    pub names: Vec<String>,
}

/// As in the engine.
#[derive(Clone, Serialize, Deserialize)]
pub struct View {
    pub label: String,
    pub text: String,
    pub layout: Layout,
    pub number: String,
    pub input: String,
    pub exact: bool,
}

impl View {
    fn of(view: &engine::View) -> View {
        View {
            label: view.label().into(),
            text: view.text.clone(),
            layout: view.layout.clone(),
            number: view.number.clone(),
            input: view.input.clone(),
            exact: view.is_exact(),
        }
    }
}

impl State {
    fn of(session: &Session) -> State {
        State {
            views: session.views().iter().map(View::of).collect(),
            form: session.form(),
            units: session.units(),
            unit: session.unit(),
            conversions: session.conversions(),
            decimal: session.decimal().map(String::from),
            has_answer: session.has_answer(),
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
                let result = session.enter(&text).ok().map(|views| View::of(&views[0]));
                let units = if result.is_some() { session.conversions() } else { vec![] };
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
            Task::SetAside(values) => {
                self.session.set_aside(&values);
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
            Request::ToggleDecimal => session.toggle_decimal(),
            Request::NextUnit => session.next_unit(),
            Request::PreviousUnit => session.previous_unit(),
            Request::MoreDigits => session.more_digits(),
        }
        Ok(())
    }
}

impl Task {
    /// What to say if it brought down whatever was doing it, which had these stored values.
    pub fn failed(&self, values: &str, problem: &str) -> Answer {
        match self {
            Task::Do(request) => {
                let names = || engine::saved_names(values);
                Answer::Reply(Reply {
                    entered: matches!(request, Request::Enter(_)),
                    state: State {
                        names: names().filter(|name| *name != ANSWER).map(String::from).collect(),
                        has_answer: names().any(|name| name == ANSWER),
                        ..State::default()
                    },
                    saved: values.into(),
                    error: Some(problem.into()),
                })
            }
            Task::Preview { text, .. } => Answer::Preview(Preview { text: text.clone(), result: None, units: vec![] }),
            Task::List(_) => Answer::Values(vec![]),
            Task::Recover(_) | Task::SetAside(_) => Answer::Recovered,
        }
    }
}

/// How long a preview can take before a newer one replaces it, in seconds.
const PATIENCE: f64 = 1.0;

pub struct Worker {
    ctx: Context,
    requests: Lane,
    /// Separate, so that a slow one doesn't hold up Enter.
    previews: Lane,
    /// Only started when it is wanted.
    lists: Option<Lane>,
    /// When the current preview was asked for.
    asked: f64,
    /// The latest preview wanted, if there was already one being worked out.
    next: Option<Task>,
}

impl Worker {
    pub fn new(ctx: &Context) -> Worker {
        Worker { ctx: ctx.clone(), requests: Lane::new(ctx), previews: Lane::new(ctx), lists: None, asked: 0.0, next: None }
    }

    pub fn send(&mut self, request: Request) {
        self.requests.send(Task::Do(request));
    }

    /// Gives up on the request that is being worked on.
    pub fn stop(&mut self) {
        self.requests.stop();
    }

    /// Forgets every request, so that there will be no more replies to them.
    pub fn reset(&mut self) {
        self.requests.reset();
    }

    /// Works out what `text` would give. Only the latest is still wanted.
    pub fn preview(&mut self, values: String, text: String) {
        self.next = Some(Task::Preview { values, text });
        self.next_preview();
    }

    fn next_preview(&mut self) {
        if self.next.is_none() {
            return;
        }
        let now = self.ctx.input(|i| i.time);
        if self.previews.is_busy() {
            let left = self.asked + PATIENCE - now;
            if left > 0.0 {
                self.ctx.request_repaint_after(Duration::from_secs_f64(left));
                return;
            }
            self.previews.reset();
        }
        if let Some(task) = self.next.take() {
            self.previews.send(task);
            self.asked = now;
        }
    }

    /// Works out how to write each stored value.
    pub fn list(&mut self, values: String) {
        let lists = self.lists.get_or_insert_with(|| Lane::new(&self.ctx));
        lists.reset();
        lists.send(Task::List(values));
    }

    pub fn receive(&mut self) -> Option<Answer> {
        let answer = self.requests.receive().or_else(|| self.lists.as_mut()?.receive()).or_else(|| self.previews.receive());
        self.next_preview();
        answer
    }
}
