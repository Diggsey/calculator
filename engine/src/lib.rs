//! An exact calculator. Numbers are kept as expressions and never rounded;
//! decimals are produced only for display.
//!
//! `evaluate` works out one calculation. A `Session` is for a frontend, and remembers stored
//! values, the last answer, and how it is shown:
//!
//! ```
//! let mut session = engine::Session::new(engine::DEFAULT_DIGITS);
//! session.enter("x = sqrt(8)")?;
//! assert_eq!(session.enter("x / 2")?[0].text, "√2");
//! # Ok::<(), engine::Error>(())
//! ```
//!
//! # How it works
//!
//! A calculation goes through several structures, each in the module that it is named beside:
//!
//! ```text
//! what was typed
//!   └► Syntax              syntax         how it is written, with its brackets
//!        └► Quantity       quantity       an Expr, which is the exact value, and its unit
//!             └► Canon     exact::canon   the one standard form, once exact::decide has
//!                  │                      settled what is zero
//!                  ├► Exprs    exact::search   equal ways to write it ─► Syntax
//!                  └► decimal  numeric         with proven bounds     ─► Syntax
//!
//! Syntax, of what was typed or of an answer
//!   ├► text                                to copy, save or type again
//!   └► Layout              text::layout   what goes over what, for a frontend to draw
//! ```
//!
//! For `sin(1) + sin(2)`, the equal `Expr`s are that, `sin(1)·(1 + 2cos(1))` and
//! `2cos(1/2)·sin(3/2)`. The simplest is whichever costs least in `exact::egraph`.
//!
//! `text` uses `quantity`, which uses `exact`, and never the other way round. `numeric` works
//! out what an `Expr` comes to, for any of them.

#![warn(missing_docs)]
// So that whatever says `pub` really is there for others to use.
#![warn(unreachable_pub)]

mod answer;
mod display;
mod error;
mod exact;
mod numeric;
mod quantity;
mod session;
mod stop;
mod syntax;
mod text;

pub use answer::{Answer, evaluate};
pub use display::views::{Digits, Form, View};
pub use error::Error;
pub use quantity::{Quantity, functions, units};
pub use session::{ANSWER, MAX_DIGITS, Session, merge_saved, saved_names};
pub use stop::stop_when;
pub use text::edit;
pub use text::eval::{Vars, check_name};
pub use text::layout::Layout;

/// How many significant digits to show in a decimal unless asked for others.
pub const DEFAULT_DIGITS: usize = 12;
