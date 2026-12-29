//! Tasks done one after another on a thread.

use crate::worker::{Answer, Calculator, Task};
use eframe::egui::Context;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Brackets can be nested deeply enough to need more than the usual amount.
const STACK: usize = 64 << 20;

pub struct Lane {
    tasks: Sender<Task>,
    answers: Receiver<Answer>,
}

impl Lane {
    /// Draws the window again whenever there is something new to receive.
    pub fn new(ctx: &Context) -> Lane {
        let (tasks, incoming) = channel();
        let (outgoing, answers) = channel();
        let ctx = ctx.clone();
        let run = move || {
            let mut calculator = Calculator::default();
            for task in incoming {
                // The window may have closed by now.
                if outgoing.send(calculator.run(task)).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        };
        let thread = std::thread::Builder::new().name("calculator".into()).stack_size(STACK);
        thread.spawn(run).expect("the system can start a thread");
        Lane { tasks, answers }
    }

    pub fn send(&self, task: Task) {
        self.tasks.send(task).expect("the thread is running");
    }

    pub fn receive(&self) -> Option<Answer> {
        self.answers.try_recv().ok()
    }
}
