//! Tasks done one after another in a web worker, which is another copy of this program. It
//! shares no memory with the page, so everything goes between them as text.

use crate::worker::{Answer, Calculator, Task};
use eframe::egui::Context;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use web_sys::{Blob, DedicatedWorkerGlobalScope, ErrorEvent, MessageEvent, Url, Worker, js_sys};

/// Starts the program in the worker, given where its script is and the compiled program.
/// `main` does the rest.
const START: &str = "onmessage = async ({ data: [script, program] }) => {
    onmessage = null;
    await (await import(script)).default({ module_or_path: program });
};";

const TOO_MUCH: &str = "this is too much for the browser to work out";
const UNAVAILABLE: &str = "this browser can't run the calculator";

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(thread_local_v2, js_namespace = ["import", "meta"], js_name = url)]
    static SCRIPT: String;
}

pub struct Lane(Rc<RefCell<Inner>>);

struct Inner {
    ctx: Context,
    worker: Option<Worker>,
    /// Whether the worker has started.
    ready: bool,
    doing: Option<Task>,
    waiting: VecDeque<Task>,
    answers: VecDeque<Answer>,
    /// The stored values, to give to another worker if this one fails.
    values: String,
}

impl Lane {
    /// Draws the page again whenever there is something new to receive.
    pub fn new(ctx: &Context) -> Lane {
        let inner = Inner {
            ctx: ctx.clone(),
            worker: None,
            ready: false,
            doing: None,
            waiting: VecDeque::new(),
            answers: VecDeque::new(),
            values: String::new(),
        };
        let lane = Lane(Rc::new(RefCell::new(inner)));
        lane.start();
        lane
    }

    fn start(&self) {
        match self.worker() {
            Ok(worker) => self.0.borrow_mut().worker = Some(worker),
            Err(e) => web_sys::console::error_1(&e),
        }
    }

    fn worker(&self) -> Result<Worker, JsValue> {
        let blob = Blob::new_with_str_sequence(&js_sys::Array::of1(&START.into()))?;
        let url = Url::create_object_url_with_blob(&blob)?;
        let worker = Worker::new(&url)?;
        let lane = Lane(self.0.clone());
        let message = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| lane.message(e.data().as_string()));
        worker.set_onmessage(Some(message.into_js_value().unchecked_ref()));
        let lane = Lane(self.0.clone());
        let error = Closure::<dyn FnMut(ErrorEvent)>::new(move |_| lane.failed());
        worker.set_onerror(Some(error.into_js_value().unchecked_ref()));
        worker.post_message(&js_sys::Array::of2(&SCRIPT.with(|s| s.into()), &wasm_bindgen::module()))?;
        Ok(worker)
    }

    /// An answer, or nothing once the worker has started.
    fn message(&self, text: Option<String>) {
        let mut inner = self.0.borrow_mut();
        inner.ready = true;
        if let Some(text) = text {
            let answer: Answer = serde_json::from_str(&text).expect("it is the same program");
            if let Answer::Reply(reply) = &answer {
                inner.values = reply.saved.clone();
            }
            inner.doing = None;
            inner.answers.push_back(answer);
            inner.ctx.request_repaint();
        }
        inner.next();
    }

    /// Most likely it needed more room than a browser gives it. There is no telling what
    /// state it is in, so start another.
    fn failed(&self) {
        {
            let mut inner = self.0.borrow_mut();
            if let Some(worker) = inner.worker.take() {
                worker.terminate();
            }
            // One that can't even start wouldn't do any better the next time.
            if !std::mem::take(&mut inner.ready) {
                while let Some(task) = inner.waiting.pop_front() {
                    inner.give_up(task, UNAVAILABLE);
                }
                return;
            }
            let task = inner.doing.take();
            // Unless it was those that were too much.
            if !matches!(task, Some(Task::Recover(_))) {
                let recover = Task::Recover(inner.values.clone());
                inner.waiting.push_front(recover);
            }
            if let Some(task) = task {
                inner.give_up(task, TOO_MUCH);
            }
        }
        self.start();
    }

    pub fn send(&self, task: Task) {
        let mut inner = self.0.borrow_mut();
        if inner.worker.is_none() {
            inner.give_up(task, UNAVAILABLE);
            return;
        }
        inner.waiting.push_back(task);
        inner.next();
    }

    pub fn receive(&self) -> Option<Answer> {
        self.0.borrow_mut().answers.pop_front()
    }
}

impl Inner {
    fn give_up(&mut self, task: Task, problem: &str) {
        self.answers.push_back(task.failed(&self.values, problem));
        self.ctx.request_repaint();
    }

    /// Gives the worker something to do if it is free. It only ever has one, so that it is
    /// clear which one it failed at.
    fn next(&mut self) {
        if !self.ready || self.doing.is_some() {
            return;
        }
        let (Some(worker), Some(task)) = (&self.worker, self.waiting.pop_front()) else { return };
        let text = serde_json::to_string(&task).expect("tasks can be written down");
        worker.post_message(&text.into()).expect("text can be sent");
        self.doing = Some(task);
    }
}

/// Does what the page asks, if this is a worker. Returns whether it is one.
pub fn serve() -> bool {
    let Ok(scope) = js_sys::global().dyn_into::<DedicatedWorkerGlobalScope>() else { return false };
    std::panic::set_hook(Box::new(|info| web_sys::console::error_1(&info.to_string().into())));
    let mut calculator = Calculator::default();
    let page = scope.clone();
    let message = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
        let text = e.data().as_string().expect("tasks are text");
        let answer = calculator.run(serde_json::from_str(&text).expect("it is the same program"));
        let text = serde_json::to_string(&answer).expect("answers can be written down");
        page.post_message(&text.into()).expect("text can be sent");
    });
    scope.set_onmessage(Some(message.into_js_value().unchecked_ref()));
    scope.post_message(&JsValue::NULL).expect("nothing can be sent");
    true
}
