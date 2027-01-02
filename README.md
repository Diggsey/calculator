# calc

An exact calculator. Numbers are kept as algebraic expressions and never rounded, and
Tab cycles through different ways of writing the same result.

Try it at https://diggsey.github.io/calculator/, which has some examples. To install it, with
[Rust](https://rustup.rs):

    cargo install --locked --git https://github.com/Diggsey/calculator calc-gui # window
    cargo install --locked --git https://github.com/Diggsey/calculator calc     # command line

On Windows, `calc` opens the calculator that comes with it. In PowerShell, use
`~\.cargo\bin\calc` instead.

From a copy of the source:

    cargo run --release                          # interactive prompt
    cargo run --release -- --all "sqrt(8) + 1/2" # every form, for scripts
    cargo run --release -p calc-gui              # window

The window is also what the web page runs. This serves your own copy at http://localhost:8080:

    cargo install trunk --version 0.22.3 --locked
    rustup target add wasm32-unknown-unknown
    cd gui && trunk serve --release

`trunk build --release` puts the page in `gui/dist`, which any web server can host as it is.

Numbers can have units, as in `60 mph * 30 min to km`, `20 °C to °F` or `30 dBm to W`.
Spaces show what a unit applies to: `1/2 m` is half a metre and `1 / 2m` is 1/(2 m).
Radians are plain numbers and Hz is exactly `/s`, so write `50 turn/s to rad/s` for something that
goes around 50 times a second.

Type `help` at the prompt for keys and functions. The window has the same keys, and lists
the functions and units under Reference. Its Simple and Advanced modes differ only in what
is on show: anything can be typed in either. Right-click a key, or hold Shift, for what is
written above it. Stop gives up on a calculation that is taking too long. It keeps its history
and stored values when closed, including those from more than one window.

## How it works

The engine, in `engine/src`, in the order that a calculation goes through it:

- `syntax.rs` is how a calculation or an answer is written, as a tree. Text and drawings both
  come from it.
- `text/` deals with what is typed. `lexer.rs` splits it up, and `parser.rs` turns it into that
  tree, which decides what divides what and what a unit applies to. `eval.rs` works that out
  exactly (`0.1` is 1/10), and `layout.rs` arranges it as fractions, powers and roots for a
  frontend to draw. `edit.rs` tells a frontend how some text splits up and what a unit added to
  it would go with, so that typing follows the same rules.
- `quantity/` adds dimensions and kinds to numbers, and decides which can be combined.
  Magnitudes are in base units, so nothing below it knows about units. In `units/`,
  `dimension.rs` builds what units measure from named base units, `table.rs` lists the units and
  prefixes, and `mod.rs` picks which to show. `functions.rs` lists every function and constant,
  for the parser and for frontends to build help or buttons from.
- `exact/` holds values. `expr.rs` is a value as it might be written, and `canon/` reduces that
  to a sum of products of irreducible parts. This decides most equalities outright.
  `egraph.rs` finds other ways to write a value with egglog, which applies the rules in
  `rules.egg` in every order. Some of those are written in Rust, and `search.rs` lists them.
  `decide.rs` asks the same search about anything that digits can't tell from zero, such as a
  divisor, and nothing cancels until it is known not to be zero.
  "Simplest" is the cost function in `egraph.rs`: few symbols, short integers, no roots in
  denominators.
  The other forms are picked from the same graph, each as the cheapest of its kind, such as
  the cheapest with everything multiplied out.
- `numeric/` computes decimals with a proven error bound, and double-checks every form before
  it is shown.
- `display/` is how an answer is shown. `forms.rs` chooses which ways of writing it are worth
  offering, and `views.rs` adds the unit and the decimals.
- `answer.rs` is what a calculation comes to, in each of its units and forms.
- `session.rs` is what a frontend remembers between calculations: stored values, and which
  form and unit of the answer is shown. `cli` and `gui` are both built on it.
- `stop.rs` lets a frontend give up on a calculation.

The structures it goes through on the way are drawn at the top of `lib.rs`.

The identities are in `engine/src/exact/rules`:

- `algebraic.rs` proves that combinations of roots and of cosines of fractions of π are zero,
  by how small they could be if they weren't.
- `trig.rs` proves trigonometric identities by turning products of sines and cosines into sums,
  which gives each value one standard form.
- `waves.rs` finds single functions equal to combinations of sines and cosines.
- `arctan.rs` handles asin, acos and atan, as angles of complex numbers.
- `hyperbolic.rs` writes powers of e as sinh, cosh and tanh where that is shorter.
- `logs.rs` proves relations between logarithms by undoing them a layer at a time.
- `steps.rs` works out one step at a time, such as a power or the sum of two values.
- `powers.rs` finds simpler ways to write roots, quotients and logarithms of sums.
- `roots.rs` proves relations between roots by raising both sides to a power.
- `factor.rs` factors sums as polynomials.
- `denest.rs` simplifies roots inside roots, by solving for the simpler form.
- `field.rs` finds roots of sums of roots, such as ∛(∛2 − 1), and perfect powers.
- `cyclotomic.rs` does exact arithmetic with cosines of fractions of π.

The window, in `gui/src`:

- `app/` is what is in it: the input (`editor.rs`), past calculations (`history.rs`), the
  reference panel, and what is saved.
- `items.rs` lets the input be edited an item at a time, such as `floor(`.
- `keypad.rs` lists the keys in each mode, and `menu.rs` is what pops up from those that need a
  unit or a name.
- `typeset.rs` draws the layouts from `layout.rs`.
- `worker.rs` runs calculations away from what draws the window, so that it never freezes.
  `lane.rs` does them in order, and starts again if one fails or is stopped.
- `platform/` has what differs between a window and the web page in `gui/index.html`, such as
  running calculations on a thread or in a web worker.

Some mixtures of roots, powers and the like are exactly zero but can't be recognised as such.
Dividing by one reports "can't determine" instead of guessing.

## Licence

Under either the [MIT licence](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE), as you
prefer. Anything you contribute is licensed in the same way, unless you say otherwise.
