//! The keys for each mode. A mode is only a choice of what to show: anything can still be
//! typed, and means the same, in all of them.

use crate::items::EXPONENT;
use crate::{menu, theme, typeset};
use eframe::egui::{Color32, CursorIcon, Id, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2};
use engine::Math;
use engine::functions::{CONSTANTS, FUNCTIONS};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    /// Arithmetic, and nothing else on show.
    Simple,
    /// Laid out as a scientific calculator, with a key for every function.
    #[default]
    Advanced,
}

/// What a key does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    /// Each `□` is something to fill in.
    Type(&'static str),
    Delete,
    Clear,
    Enter,
    /// Offers something to choose from.
    Menu(menu::Kind),
    /// Changes the answer between a decimal and its simplest form.
    Decimal,
    MoreDigits,
}

#[derive(Clone, Copy)]
enum Kind {
    Function,
    Number,
    Command,
}

type Face = (&'static str, Press);

struct Key {
    face: Face,
    /// What it does when right-clicked, or clicked with Shift.
    second: Option<Face>,
    kind: Kind,
}

use Press::Type;

const fn f(label: &'static str, press: Press) -> Key {
    Key { face: (label, press), second: None, kind: Kind::Function }
}

const fn n(label: &'static str) -> Key {
    Key { face: (label, Type(label)), second: None, kind: Kind::Number }
}

const fn op(label: &'static str, text: &'static str) -> Key {
    Key { face: (label, Type(text)), second: None, kind: Kind::Number }
}

const fn c(label: &'static str, press: Press) -> Key {
    Key { face: (label, press), second: None, kind: Kind::Command }
}

const ENTER: Key = Key { face: ("=", Press::Enter), second: None, kind: Kind::Number };
const DECIMAL: &str = "decimal";

impl Key {
    const fn or(self, label: &'static str, press: Press) -> Key {
        Key { second: Some((label, press)), ..self }
    }
}

const SIMPLE: &[&[Key]] = &[
    &[c("AC", Press::Clear), c("Del", Press::Delete), op("%", "%"), op("÷", " / ")],
    &[n("7"), n("8"), n("9"), op("×", " * ")],
    &[n("4"), n("5"), n("6"), op("−", " - ")],
    &[n("1"), n("2"), n("3"), op("+", " + ")],
    &[f(DECIMAL, Press::Decimal), n("0"), n("."), ENTER],
];

#[rustfmt::skip]
const SCIENTIFIC: &[&[Key]] = &[
    &[
        f("x^(-1)", Type("⁻¹")).or("x!", Type("!")),
        f("nCr", Type("nCr(□, □)")).or("nPr", Type("nPr(□, □)")),
        f("°", Type("°")).or("rad", Type(" rad")),
        f("to", Press::Menu(menu::Kind::Convert)),
        f("unit", Press::Menu(menu::Kind::Unit)).or("per unit", Press::Menu(menu::Kind::Per)),
        f(DECIMAL, Press::Decimal).or("digits", Press::MoreDigits),
    ],
    &[
        f("√x", Type("sqrt(□)")).or("cbrt(x)", Type("cbrt(□)")),
        f("x^2", Type("²")).or("x^3", Type("³")),
        f("x^y", Type("^□")).or("root(x, y)", Type("root(□, □)")),
        f("log10", Type("log10(□)")).or("log2", Type("log2(□)")),
        f("ln", Type("ln(□)")).or("e^x", Type("exp(□)")),
        f("log", Type("log(□, □)")).or("10^x", Type("10^□")),
    ],
    &[
        f("sin", Type("sin(□)")).or("asin", Type("asin(□)")),
        f("cos", Type("cos(□)")).or("acos", Type("acos(□)")),
        f("tan", Type("tan(□)")).or("atan", Type("atan(□)")),
        f("sinh", Type("sinh(□)")).or("asinh", Type("asinh(□)")),
        f("cosh", Type("cosh(□)")).or("acosh", Type("acosh(□)")),
        f("tanh", Type("tanh(□)")).or("atanh", Type("atanh(□)")),
    ],
    &[
        f("|x|", Type("abs(□)")).or("sign", Type("sign(□)")),
        f("floor", Type("floor(□)")).or("ceil", Type("ceil(□)")),
        f("round", Type("round(□)")).or("trunc", Type("trunc(□)")),
        f("gcd", Type("gcd(□, □)")).or("lcm", Type("lcm(□, □)")),
        f("min", Type("min(□, □)")).or("max", Type("max(□, □)")),
        f("%", Type("%")).or("mod", Type(" mod ")),
    ],
    &[
        f("x", Press::Menu(menu::Kind::Recall)).or("x =", Press::Menu(menu::Kind::Store)),
        f("(", Type("(")),
        f(")", Type(")")),
        f(",", Type(", ")).or("mean", Type("mean(□, □)")),
        f("π", Type("π")).or("τ", Type("τ")),
        f("e", Type("e")).or("φ", Type("φ")),
    ],
];

const NUMBERS: &[&[Key]] = &[
    &[n("7"), n("8"), n("9"), c("Del", Press::Delete), c("AC", Press::Clear)],
    &[n("4"), n("5"), n("6"), op("×", " * "), op("÷", " / ")],
    &[n("1"), n("2"), n("3"), op("+", " + "), op("−", " - ")],
    &[n("0"), n("."), op("×10^n", EXPONENT), op("Ans", "ans"), ENTER],
];

const GAP: f32 = 5.0;
/// Room above a row for what is printed there.
const ABOVE: f32 = 13.0;
/// How much wider than tall the keys would ideally be. Those on a real calculator are about
/// this shape.
const FUNCTION_SHAPE: f32 = 1.9;
const NUMBER_SHAPE: f32 = 1.7;
/// The functions go beside the numbers in a window at least this wide for its height, as long
/// as there is room for keys that their labels fit on.
const LANDSCAPE: f32 = 0.75;
const LEAST_KEY: f32 = 44.0;
/// The number keys can be narrower than usual to make that room.
const NARROWER: f32 = 0.7;

/// Keys that go together.
struct Block {
    rows: &'static [&'static [Key]],
    columns: usize,
    shape: f32,
    /// The size of each key, once that has been decided.
    key: Vec2,
}

impl Block {
    fn new(rows: &'static [&'static [Key]], columns: usize, shape: f32) -> Block {
        Block { rows, columns, shape, key: Vec2::ZERO }
    }

    fn above(row: &[Key]) -> f32 {
        if row.iter().any(|k| k.second.is_some()) { ABOVE } else { 0.0 }
    }

    /// Everything but the keys themselves.
    fn spacing(&self) -> Vec2 {
        let labels: f32 = self.rows.iter().map(|row| Block::above(row)).sum();
        vec2(GAP * (self.columns - 1) as f32, labels + GAP * (self.rows.len() - 1) as f32)
    }

    fn size(&self) -> Vec2 {
        self.spacing() + self.key * vec2(self.columns as f32, self.rows.len() as f32)
    }

    fn fit_width(&mut self, width: f32, flatter: f32) {
        let x = (width - self.spacing().x) / self.columns as f32;
        self.key = vec2(x, x / (self.shape * flatter));
    }

    fn fit_height(&mut self, height: f32) {
        let y = (height - self.spacing().y) / self.rows.len() as f32;
        self.key = vec2(y * self.shape, y);
    }
}

struct Pad {
    blocks: Vec<Block>,
    /// Whether they go side by side.
    beside: bool,
}

impl Pad {
    fn size(&self) -> Vec2 {
        let sizes = self.blocks.iter().map(Block::size);
        let gaps = (self.blocks.len() - 1) as f32;
        if self.beside {
            sizes.fold(vec2(gaps * GAP * 3.0, 0.0), |a, b| vec2(a.x + b.x, a.y.max(b.y)))
        } else {
            sizes.fold(vec2(0.0, gaps * GAP), |a, b| vec2(a.x.max(b.x), a.y + b.y))
        }
    }

    /// Widens the keys to use up a small gap at the sides.
    fn fill(&mut self, width: f32) {
        let spacing = self.size().x - self.blocks.iter().map(|b| b.key.x * b.columns as f32).sum::<f32>();
        let wider = (width - spacing) / (self.size().x - spacing);
        if wider < 1.15 {
            self.blocks.iter_mut().for_each(|b| b.key.x *= wider);
        }
    }

    /// Finds the size for the keys, in a window as tall as `window`.
    fn new(mode: Mode, width: f32, window: f32) -> Pad {
        let blocks = || match mode {
            Mode::Simple => vec![Block::new(SIMPLE, 4, NUMBER_SHAPE)],
            Mode::Advanced => vec![Block::new(SCIENTIFIC, 6, FUNCTION_SHAPE), Block::new(NUMBERS, 5, NUMBER_SHAPE)],
        };
        // Leave enough for the display, which matters most when there isn't much.
        let tallest = (window * 0.56).max((window - 240.0).min(400.0));
        let over = |width: f32, flatter: f32| {
            let mut pad = Pad { blocks: blocks(), beside: false };
            pad.blocks.iter_mut().for_each(|b| b.fit_width(width, flatter));
            pad
        };
        let beside = |height: f32, narrower: f32| {
            let mut pad = Pad { blocks: blocks(), beside: true };
            pad.blocks.iter_mut().skip(1).for_each(|b| b.shape *= narrower);
            pad.blocks.iter_mut().for_each(|b| b.fit_height(height));
            pad
        };
        let steps = |from: f32, to: f32| (0..=100).map(move |i| from + (to - from) * i as f32 / 100.0);
        let fits = |pad: &Pad| pad.size().y <= tallest && pad.size().x <= width + 0.1;
        if mode == Mode::Advanced && width >= window * LANDSCAPE {
            // The biggest function keys that there is room for, and then number keys to match.
            let height = steps(tallest, 150.0).find(|h| fits(&beside(*h, NARROWER)));
            let pad = height.and_then(|h| steps(1.0, NARROWER).map(|n| beside(h, n)).find(fits));
            if let Some(mut pad) = pad.filter(|p| p.blocks[0].key.x >= LEAST_KEY) {
                pad.fill(width);
                return pad;
            }
        }
        // Only as flat as they have to be, and no wider than the window is tall.
        let width = width.min(window);
        steps(1.0, 3.5).map(|f| over(width, f)).find(fits).unwrap_or_else(|| over(width, 3.5))
    }
}

/// Draws the keys, and returns what was pressed.
pub fn show(ui: &mut Ui, mode: Mode, window: f32) -> Option<Press> {
    let pad = Pad::new(mode, ui.available_width(), window);
    let room = vec2(ui.available_width(), pad.size().y);
    let (all, _) = ui.allocate_exact_size(room, Sense::hover());
    // Only with the pointer here, as Shift is also for typing.
    let shift = ui.rect_contains_pointer(all) && ui.input(|i| i.modifiers.shift);
    let mut pressed = None;
    let mut at = pos2(all.center().x - pad.size().x / 2.0, all.top());
    for block in &pad.blocks {
        let mut y = at.y;
        for row in block.rows {
            y += Block::above(row);
            for (i, key) in row.iter().enumerate() {
                let x = at.x + (block.key.x + GAP) * i as f32;
                pressed = pressed.or(show_key(ui, key, Rect::from_min_size(pos2(x, y), block.key), shift));
            }
            y += block.key.y + GAP;
        }
        let size = block.size();
        if pad.beside {
            at.x += size.x + GAP * 3.0;
        } else {
            at.y = y;
        }
    }
    pressed
}

/// The same key keeps its id whatever it is showing.
pub fn key_id(label: &str) -> Id {
    Id::unique(("key", label))
}

/// The colour of a key given how the pointer is on it.
fn lit(response: &Response, fill: Color32) -> Color32 {
    if response.is_pointer_button_down_on() {
        fill.lerp_to_gamma(Color32::BLACK, 0.3)
    } else if response.hovered() || response.has_focus() {
        fill.lerp_to_gamma(Color32::WHITE, 0.15)
    } else {
        fill
    }
}

fn show_key(ui: &mut Ui, key: &Key, rect: Rect, shift: bool) -> Option<Press> {
    let second = key.second.filter(|_| shift);
    let (label, press) = second.unwrap_or(key.face);
    let response = ui.interact(rect, key_id(key.face.0), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let fill = match key.kind {
        Kind::Function => theme::FUNCTION_KEY,
        Kind::Number => theme::NUMBER_KEY,
        Kind::Command => theme::COMMAND_KEY,
    };
    let fill = lit(&response, fill);
    // Raised out of the case, with the light from above.
    let down = response.is_pointer_button_down_on();
    ui.painter().rect_filled(rect.expand(1.0).translate(vec2(0.0, 1.0)), 6.0, theme::EDGE);
    ui.painter().rect_filled(rect, 5.0, fill.lerp_to_gamma(Color32::BLACK, 0.25));
    let top = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - if down { 0.0 } else { 2.0 }));
    let shine = Stroke::new(1.0, fill.lerp_to_gamma(Color32::WHITE, 0.12));
    ui.painter().rect(top, 5.0, fill, shine, StrokeKind::Inside);
    let size = match key.kind {
        Kind::Function => (rect.height() * 0.5).clamp(12.0, 19.0),
        _ => (rect.height() * 0.5).clamp(14.0, 28.0),
    };
    let text = if second.is_some() { theme::SHIFTED } else { Color32::WHITE };
    typeset::centred(ui, &face(label), size, top.shrink2(vec2(3.0, 1.0)), text);
    if let Some((second, _)) = key.second {
        let above = Rect::from_min_max(pos2(rect.left(), rect.top() - ABOVE), rect.right_top());
        typeset::centred(ui, &face(second), 10.5, above, theme::SHIFTED);
    }
    let other = key.second.map(|(label, press)| format!("Right-click: {}", about(press).unwrap_or(label.into())));
    let hint = [about(key.face.1), other].into_iter().flatten().collect::<Vec<_>>().join("\n");
    let response = if hint.is_empty() { response } else { response.on_hover_text(hint) };
    if response.clicked() {
        return Some(press);
    }
    // Holding a finger on it does the same.
    key.second.filter(|_| response.secondary_clicked() || response.long_touched()).map(|(_, press)| press)
}

fn face(label: &str) -> Math {
    // It isn't a calculation without something to multiply.
    match label.strip_prefix('×').filter(|rest| !rest.is_empty()) {
        Some(rest) => Math::Row(vec![Math::Text("×".into()), Math::read(rest)]),
        None => Math::read(label),
    }
}

/// Explains a key that isn't obvious.
fn about(press: Press) -> Option<String> {
    Some(match press {
        Type(EXPONENT) => "×10 to a power".into(),
        Type("ans") => "the last answer".into(),
        Type(text) => {
            let name = text.split('(').next().unwrap_or(text).trim();
            let function = FUNCTIONS.iter().find(|f| f.name == name).map(|f| format!("{}: {}", f.usage, f.about));
            let constant = || CONSTANTS.iter().find(|c| c.name == name || c.aliases.contains(&name));
            return function.or_else(|| constant().map(|c| c.about.to_string()));
        }
        Press::Clear => "clear the input (Escape)".into(),
        Press::Menu(menu::Kind::Convert) => "convert to another unit, as in 60 mph to km/h".into(),
        Press::Menu(menu::Kind::Unit) => "add a unit, as in 5 km".into(),
        Press::Menu(menu::Kind::Per) => "divide by a unit, as in 5 km/h".into(),
        Press::Menu(menu::Kind::Recall) => "use a stored value".into(),
        Press::Menu(menu::Kind::Store) => "store this as a name".into(),
        Press::Decimal => "change the answer to or from a decimal".into(),
        Press::MoreDigits => "work out more digits (Alt+M)".into(),
        Press::Delete | Press::Enter => return None,
    })
}

#[cfg(test)]
pub fn faces(mode: Mode) -> Vec<Face> {
    let keys = Pad::new(mode, 500.0, 800.0).blocks;
    let keys = keys.iter().flat_map(|b| b.rows.iter().copied().flatten());
    keys.flat_map(|k| [Some(k.face), k.second]).flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_by_side_when_there_is_room() {
        for (width, window, beside) in [
            (464.0, 920.0, false),
            (600.0, 1000.0, false),
            (344.0, 620.0, false),
            (680.0, 900.0, true),
            (680.0, 620.0, true),
            (900.0, 640.0, true),
            (1600.0, 900.0, true),
        ] {
            let pad = Pad::new(Mode::Advanced, width, window);
            assert_eq!(pad.beside, beside, "{width} by {window}: {:?}", pad.size());
            assert!(!Pad::new(Mode::Simple, width, window).beside);
        }
    }

    #[test]
    fn keys_keep_their_shape() {
        for mode in [Mode::Simple, Mode::Advanced] {
            for width in (340..2000).step_by(20) {
                for window in (620..1500).step_by(20) {
                    let (width, window) = (width as f32, window as f32);
                    let pad = Pad::new(mode, width, window);
                    let size = pad.size();
                    let context = format!("{mode:?} in {width} by {window}: {size:?}");
                    assert!(size.x <= width + 0.2 && size.y <= window - 220.0, "{context}");
                    // They reach both sides, unless the window is much wider than it is tall.
                    assert!(pad.beside || size.x > width.min(window) - 1.0, "{context}");
                    for block in &pad.blocks {
                        let shape = block.key.x / block.key.y;
                        // Only short windows need them any flatter.
                        let flattest = if window < 800.0 { 3.7 } else { 3.0 };
                        assert!(mode == Mode::Simple || (1.15..flattest).contains(&shape), "{context}, {:?}", block.key);
                        assert!(block.key.y > 19.0, "{context}, {:?}", block.key);
                    }
                }
            }
        }
    }
}
