//! Tasks done one after another by something that might fail, or have to be stopped. What does
//! them only ever has one at a time, so that it is clear which one it failed at.

use crate::platform::{self, Runner};
use crate::worker::{Answer, Request, Task};
use eframe::egui::Context;
use std::collections::VecDeque;

/// What something that does tasks has to say.
pub enum Event {
    /// It has started, and can be given something to do.
    Ready,
    Answer(Answer),
    /// It couldn't start, or it has broken down. It is of no more use.
    Failed,
}

/// Does tasks somewhere else. Dropping it abandons whatever it is doing.
pub trait Run: Sized {
    /// Draws again whenever there is something new to receive.
    fn start(ctx: &Context) -> Option<Self>;
    fn send(&self, task: Task);
    fn receive(&self) -> Option<Event>;
}

const STOPPED: &str = "stopped";
const UNAVAILABLE: &str = "calculations can't be started here";

pub struct Lane<R: Run = Runner> {
    ctx: Context,
    runner: Option<R>,
    ready: bool,
    doing: Option<Task>,
    waiting: VecDeque<Task>,
    answers: VecDeque<Answer>,
    /// The stored values, to give to another runner if this one fails.
    values: String,
}

impl<R: Run> Lane<R> {
    pub fn new(ctx: &Context) -> Lane<R> {
        let mut lane = Lane {
            ctx: ctx.clone(),
            runner: None,
            ready: false,
            doing: None,
            waiting: VecDeque::new(),
            answers: VecDeque::new(),
            values: String::new(),
        };
        lane.start(Task::Recover);
        lane
    }

    /// Starts another runner, which is told of the stored values first.
    fn start(&mut self, tell: fn(String) -> Task) {
        self.ready = false;
        self.runner = R::start(&self.ctx);
        if !self.values.is_empty() {
            self.waiting.push_front(tell(self.values.clone()));
        }
        if self.runner.is_none() {
            self.give_up_waiting();
        }
    }

    fn give_up(&mut self, task: Task, problem: &str) {
        if let Task::Do(Request::Restore(values)) = &task {
            self.values = values.clone();
        }
        self.answers.push_back(task.failed(&self.values, problem));
        self.ctx.request_repaint();
    }

    fn give_up_waiting(&mut self) {
        while let Some(task) = self.waiting.pop_front() {
            self.give_up(task, UNAVAILABLE);
        }
    }

    /// Gives up on what is being done, and carries on with the rest.
    fn restart(&mut self, problem: &str) {
        self.runner = None;
        let Some(task) = self.doing.take() else { return self.start(Task::Recover) };
        // Bringing back the stored values shouldn't be tried again if that was the trouble.
        let tell = match task {
            Task::Recover(_) | Task::Do(Request::Restore(_)) => Task::SetAside,
            _ => Task::Recover,
        };
        self.give_up(task, problem);
        self.start(tell);
    }

    pub fn send(&mut self, task: Task) {
        self.waiting.push_back(task);
        if self.runner.is_none() {
            // Whatever stopped it from starting before might not any more.
            self.start(Task::Recover);
        }
        self.next();
    }

    fn next(&mut self) {
        if !self.ready || self.doing.is_some() {
            return;
        }
        if let (Some(runner), Some(task)) = (&self.runner, self.waiting.pop_front()) {
            runner.send(task.clone());
            self.doing = Some(task);
        }
    }

    pub fn receive(&mut self) -> Option<Answer> {
        while let Some(event) = self.runner.as_ref().and_then(R::receive) {
            match event {
                Event::Ready => self.ready = true,
                Event::Answer(answer) => {
                    if let Answer::Reply(reply) = &answer {
                        self.values = reply.saved.clone();
                    }
                    self.doing = None;
                    self.answers.push_back(answer);
                }
                Event::Failed if self.ready => self.restart(platform::TOO_MUCH),
                // Another wouldn't do any better straight away.
                Event::Failed => {
                    self.runner = None;
                    self.give_up_waiting();
                }
            }
            self.next();
        }
        self.answers.pop_front()
    }

    pub fn is_busy(&self) -> bool {
        self.doing.is_some() || !self.waiting.is_empty()
    }

    /// Gives up on what is being done now.
    pub fn stop(&mut self) {
        if self.doing.is_some() {
            self.restart(STOPPED);
        }
    }

    /// Forgets everything that was asked for, and the stored values.
    pub fn reset(&mut self) {
        self.waiting.clear();
        self.answers.clear();
        self.values.clear();
        if self.doing.take().is_some() {
            self.start(Task::Recover);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::Calculator;
    use std::cell::{Cell, RefCell};

    thread_local! {
        /// How many more times one can be started.
        static STARTS: Cell<usize> = const { Cell::new(0) };
        /// Whether it is able to say that it is ready.
        static WORKS: Cell<bool> = const { Cell::new(true) };
    }

    /// Does its work as it is received. It breaks down at `break`, takes forever over `slow`,
    /// and can't bring back anything called `bad`.
    struct Fake {
        calculator: RefCell<Calculator>,
        events: RefCell<VecDeque<Event>>,
    }

    impl Run for Fake {
        fn start(_: &Context) -> Option<Fake> {
            STARTS.set(STARTS.get().checked_sub(1)?);
            let first = if WORKS.get() { Event::Ready } else { Event::Failed };
            Some(Fake { calculator: Default::default(), events: RefCell::new([first].into()) })
        }

        fn send(&self, task: Task) {
            let event = match &task {
                Task::Do(Request::Enter(text)) if text == "break" => Event::Failed,
                Task::Do(Request::Enter(text)) if text == "slow" => return,
                Task::Do(Request::Restore(values)) | Task::Recover(values) if values.contains("bad") => Event::Failed,
                _ => Event::Answer(self.calculator.borrow_mut().run(task)),
            };
            self.events.borrow_mut().push_back(event);
        }

        fn receive(&self) -> Option<Event> {
            self.events.borrow_mut().pop_front()
        }
    }

    fn lane(starts: usize, works: bool) -> Lane<Fake> {
        STARTS.set(starts);
        WORKS.set(works);
        Lane::new(&Context::default())
    }

    fn enter(lane: &mut Lane<Fake>, text: &str) {
        lane.send(Task::Do(Request::Enter(text.into())));
    }

    /// The answer or the problem from each reply, and the names of what is stored after it.
    fn replies(lane: &mut Lane<Fake>) -> Vec<(String, String)> {
        let mut out = vec![];
        while let Some(answer) = lane.receive() {
            if let Answer::Reply(r) = answer {
                let names: Vec<_> = engine::saved_names(&r.saved).collect();
                out.push((
                    r.error.unwrap_or_else(|| r.state.views.first().map_or(String::new(), |v| v.text.clone())),
                    names.join(" "),
                ));
            }
        }
        out
    }

    fn want(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    }

    #[test]
    fn stored_values_outlast_a_failure() {
        let mut lane = lane(2, true);
        ["x = 2", "break", "x + 1"].iter().for_each(|text| enter(&mut lane, text));
        assert_eq!(replies(&mut lane), want(&[("2", "ans x"), (platform::TOO_MUCH, "ans x"), ("3", "ans x")]));
    }

    #[test]
    fn stopping_goes_on_to_the_next() {
        let mut lane = lane(2, true);
        ["x = 2", "slow", "x + 1"].iter().for_each(|text| enter(&mut lane, text));
        assert_eq!(replies(&mut lane), want(&[("2", "ans x")]));
        assert!(lane.is_busy());
        lane.stop();
        assert_eq!(replies(&mut lane), want(&[(STOPPED, "ans x"), ("3", "ans x")]));
        // There is nothing to stop now.
        lane.stop();
        assert!(!lane.is_busy() && lane.runner.is_some());
    }

    #[test]
    fn starting_again_forgets_everything() {
        let mut lane = lane(2, true);
        ["x = 2", "slow", "3"].iter().for_each(|text| enter(&mut lane, text));
        replies(&mut lane);
        lane.reset();
        enter(&mut lane, "x");
        assert_eq!(replies(&mut lane), want(&[("unknown name 'x'", "")]));
    }

    #[test]
    fn values_that_cannot_be_brought_back_are_kept() {
        let mut lane = lane(4, true);
        lane.send(Task::Do(Request::Restore("bad\t1\t\t\n".into())));
        enter(&mut lane, "y = 1");
        assert_eq!(replies(&mut lane), want(&[(platform::TOO_MUCH, "bad"), ("1", "ans y bad")]));
        // Even if that isn't found out until later.
        enter(&mut lane, "break");
        enter(&mut lane, "z = 1");
        assert_eq!(replies(&mut lane), want(&[(platform::TOO_MUCH, "ans y bad"), ("1", "ans z bad y")]));
    }

    #[test]
    fn not_starting_is_reported() {
        for (starts, works) in [(0, true), (1, false)] {
            let mut lane = lane(starts, works);
            lane.send(Task::Do(Request::Restore("x\t2\t\t\n".into())));
            enter(&mut lane, "x");
            assert_eq!(replies(&mut lane), want(&[(UNAVAILABLE, "x"), (UNAVAILABLE, "x")]));
            // It is tried again when there is something else to do.
            STARTS.set(1);
            WORKS.set(true);
            enter(&mut lane, "x");
            assert_eq!(replies(&mut lane), want(&[("2", "ans x")]));
        }
    }
}
