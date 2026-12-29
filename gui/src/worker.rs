//! Runs calculations away from the thread that draws the window, which some take long enough
//! to freeze.

use engine::Session;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

/// Brackets can be nested deeply enough to need more than the usual amount.
const STACK: usize = 64 << 20;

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

/// How things stand after a request.
pub struct Reply {
    /// Whether this is the result of `Request::Enter`.
    pub entered: bool,
    pub session: Session,
    /// The stored values, for `Request::Restore`.
    pub saved: String,
    pub error: Option<String>,
}

pub struct Preview {
    /// What was typed.
    pub text: String,
    /// Its simplest form, or nothing if it isn't a finished expression.
    pub result: Option<String>,
    /// The units it could be shown in, starting with the one it is in.
    pub units: Vec<String>,
}

pub struct Worker {
    requests: Sender<Request>,
    pub replies: Receiver<Reply>,
    /// On a thread of their own, so that a slow one doesn't hold up Enter.
    drafts: Sender<(Session, String)>,
    pub previews: Receiver<Preview>,
    /// The names and values asked for by `list`.
    pub values: Receiver<Vec<(String, String)>>,
    listed: Sender<Vec<(String, String)>>,
    wake: Box<dyn Fn() -> Box<dyn Fn() + Send>>,
}

fn spawn(name: &str, run: impl FnOnce() + Send + 'static) {
    let thread = thread::Builder::new().name(name.into()).stack_size(STACK);
    thread.spawn(run).expect("the system can start a thread");
}

impl Worker {
    /// `wake` is called whenever there is something new to receive.
    pub fn new(digits: usize, wake: impl Fn() + Clone + Send + 'static) -> Worker {
        let (requests, incoming) = channel();
        let (outgoing, replies) = channel();
        let done = wake.clone();
        let listing = wake.clone();
        spawn("calculator", move || {
            let mut session = Session::new(digits);
            for request in incoming {
                let entered = matches!(request, Request::Enter(_));
                let error = match request {
                    Request::Restore(saved) => {
                        session = Session::new(digits);
                        let lost = session.restore(&saved);
                        (!lost.is_empty()).then(|| format!("couldn't bring back {}", lost.join(", ")))
                    }
                    request => apply(&mut session, request).err().map(|e| e.to_string()),
                };
                let reply = Reply { entered, session: session.clone(), saved: session.save(), error };
                if outgoing.send(reply).is_err() {
                    return;
                }
                done();
            }
        });
        let (drafts, incoming) = channel::<(Session, String)>();
        let (outgoing, previews) = channel();
        spawn("preview", move || {
            while let Ok(mut draft) = incoming.recv() {
                // Only the latest is still wanted.
                while let Ok(newer) = incoming.try_recv() {
                    draft = newer;
                }
                let (mut session, text) = draft;
                let result = session.enter(&text).ok().map(|views| views[0].text.clone());
                let units = if result.is_some() { session.units() } else { vec![] };
                if outgoing.send(Preview { text, result, units }).is_err() {
                    return;
                }
                wake();
            }
        });
        let (listed, values) = channel();
        let wake = Box::new(move || Box::new(listing.clone()) as Box<dyn Fn() + Send>);
        Worker { requests, replies, drafts, previews, values, listed, wake }
    }

    /// Works out how to write each stored value.
    pub fn list(&self, session: Session) {
        let (listed, wake) = (self.listed.clone(), (self.wake)());
        spawn("values", move || {
            let value = |name: &str| Some((name.to_string(), session.value(name)?));
            // The window may have closed by now.
            let _ = listed.send(session.names().into_iter().filter_map(value).collect());
            wake();
        });
    }

    pub fn send(&self, request: Request) {
        self.requests.send(request).expect("the calculator thread is running");
    }

    /// Works out what `text` would give, without changing anything.
    pub fn preview(&self, session: Session, text: String) {
        self.drafts.send((session, text)).expect("the preview thread is running");
    }
}

fn apply(session: &mut Session, request: Request) -> Result<(), engine::Error> {
    match request {
        Request::Enter(text) => session.enter(&text).map(|_| ()),
        Request::Unit(i) => session.select_unit(i),
        Request::Restore(_) => Ok(()), // done by the caller
        Request::Form(i) => {
            session.select_form(i);
            Ok(())
        }
        Request::NextForm => {
            session.next();
            Ok(())
        }
        Request::PreviousForm => {
            session.previous();
            Ok(())
        }
        Request::NextUnit => {
            session.next_unit();
            Ok(())
        }
        Request::PreviousUnit => {
            session.previous_unit();
            Ok(())
        }
        Request::MoreDigits => {
            session.more_digits();
            Ok(())
        }
    }
}
