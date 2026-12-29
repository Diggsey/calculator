//! Lets a frontend give up on a calculation that is taking too long.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

thread_local! {
    static STOP: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// Ends this thread soon after `stop` is set, if it is calculating something. The thread
/// unwinds as if it had panicked, though without a message.
pub fn stop_when(stop: Arc<AtomicBool>) {
    STOP.set(Some(stop));
}

/// Called often enough that nothing goes on for long after being stopped.
pub(crate) fn check() {
    if STOP.with_borrow(|stop| stop.as_ref().is_some_and(|s| s.load(Ordering::Relaxed))) {
        std::panic::resume_unwind(Box::new("stopped"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calculation_can_be_stopped() {
        let stop = Arc::new(AtomicBool::new(true));
        let calculate = move || {
            stop_when(stop);
            crate::evaluate("sqrt(2) + sqrt(3)", &Default::default()).map(|x| x.simplest())
        };
        let ended = std::thread::spawn(calculate).join();
        assert_eq!(ended.unwrap_err().downcast_ref::<&str>(), Some(&"stopped"));
    }
}
