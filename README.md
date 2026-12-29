# calc

An exact calculator. Numbers are kept as algebraic expressions and never rounded, and
Tab cycles through different ways of writing the same result.

    cargo run --release                          # interactive prompt
    cargo run --release -- --all "sqrt(8) + 1/2" # every form, for scripts
    cargo run --release -p calc-gui              # window

The window also works as a web page. This serves it at http://localhost:8080:

    cargo install trunk --locked
    rustup target add wasm32-unknown-unknown
    cd gui && trunk serve --release

`trunk build --release` puts the page in `gui/dist`, which any web server can host as it is.

Numbers can have units, as in `60 mph * 30 min to km`, `20 °C to °F` or `30 dBm to W`.
Spaces show what a unit applies to: `1/2 m` is half a metre and `1 / 2m` is 1/(2 m).

Type `help` at the prompt for keys and functions. The window has the same keys, and lists
the functions and units under Reference. Its Simple and Advanced modes differ only in what
is on show: anything can be typed in either. Right-click a key, or hold Shift, for what is
written above it. It keeps its history and stored values when closed.

## How it works

- `engine/src/parse.rs` reads text into an exact expression (`0.1` is 1/10).
- `engine/src/quantity.rs` adds dimensions and kinds to numbers, and decides which can be
  combined. Magnitudes are in base units, so nothing below it knows about units.
- `engine/src/units.rs` lists the units and prefixes, and picks which to show.
- `engine/src/session.rs` is what a frontend remembers between calculations: stored values
  and which form and unit of the answer is shown. `cli` and `gui` are both built on it.
- `engine/src/math.rs` reads a calculation or an answer as a layout of fractions, powers and
  roots, for a frontend to draw. `gui/src/typeset.rs` draws it.
- `gui/src/keypad.rs` lists the keys in each mode.
- `gui/src/items.rs` lets the input be edited an item at a time, such as `floor(`.
- `gui/src/menu.rs` is what pops up from keys that need a unit or a name.
- `gui/src/worker.rs` runs calculations away from what draws the window. `gui/src/lane` has the
  two ways of doing that: threads, and web workers for the page.
- `gui/src/web.rs` starts the page in `gui/index.html`.
- `engine/src/functions.rs` lists every function and constant, for the parser and for
  frontends to build help or buttons from.
- `engine/src/canon.rs` reduces it to a sum of products of irreducible parts. This decides
  most equalities outright, including whether a divisor is zero.
- `engine/src/forms.rs` and `rules.egg` use egglog to find other ways of writing the value.
  "Simplest" is the cost function in `forms.rs`: few symbols, short integers, no roots in
  denominators.
- `engine/src/numeric.rs` computes decimals with a proven error bound, and double-checks
  every form before it is shown.
- `engine/src/algebraic.rs` proves that combinations of roots and of cosines of fractions
  of π are zero, by how small they could be if they weren't.
- `engine/src/trig.rs` proves trigonometric identities by turning products of sines and
  cosines into sums, which gives each value one standard form.
- `engine/src/waves.rs` finds single functions equal to combinations of sines and cosines.
- `engine/src/arctan.rs` handles asin, acos and atan, as angles of complex numbers.
- `engine/src/hyperbolic.rs` writes powers of e as sinh, cosh and tanh where that is shorter.
- `engine/src/logs.rs` proves relations between logarithms by undoing them a layer at a time.
- `engine/src/congruence.rs` combines functions whose inputs are proved to be related, so
  equal inputs always give equal results.
- `engine/src/roots.rs` proves relations between roots by raising both sides to a power.
- `engine/src/factor.rs` factors sums as polynomials.
- `engine/src/denest.rs` simplifies roots inside roots, by solving for the simpler form.
- `engine/src/field.rs` finds roots of sums of roots, such as ∛(∛2 − 1), and perfect powers.
- `engine/src/cyclotomic.rs` does exact arithmetic with cosines of fractions of π.
- `engine/src/views.rs` applies every rewriting rule to every part of a value, hands the
  results to the egglog search together, and labels the forms that come out.

Some mixtures of roots, powers and the like are exactly zero but can't be recognised as such.
Dividing by one reports "can't determine" instead of guessing.
