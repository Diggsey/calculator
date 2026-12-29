//! The keys for each mode. A mode is only a choice of what to show: anything can still be
//! typed, and means the same, in all of them.

use crate::{theme, typeset};
use eframe::egui::epaint::EllipseShape;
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
    /// `|` is where the cursor goes, if not at the end.
    Type(&'static str),
    Delete,
    Clear,
    Left,
    Right,
    /// Goes through earlier calculations.
    Up,
    Down,
    Enter,
    /// Stores the input, or the last answer, as x.
    Store,
    /// Changes the answer between a decimal and its simplest form.
    Decimal,
    NextUnit,
    MoreDigits,
    /// Makes the next key do what is written above it.
    Shift,
}

#[derive(Clone, Copy)]
enum Kind {
    Function,
    Number,
    Command,
    /// With its name above it, as there is nothing on it.
    Pill,
}

type Face = (&'static str, Press);

struct Key {
    face: Face,
    /// What it does after Shift.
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
const fn pill(label: &'static str, press: Press) -> Key {
    Key { face: (label, press), second: None, kind: Kind::Pill }
}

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

/// The first two rows have the arrows in the middle.
#[rustfmt::skip]
const SCIENTIFIC: &[&[Key]] = &[
    &[
        pill("Shift", Press::Shift),
        pill("unit", Press::NextUnit),
        pill("digits", Press::MoreDigits),
        pill(DECIMAL, Press::Decimal),
    ],
    &[
        f("x^(-1)", Type("^-1")).or("x!", Type("!")),
        f("nCr", Type("nCr(|, )")).or("nPr", Type("nPr(|, )")),
        f("°", Type("°")).or("rad", Type(" rad")),
        f("to", Type(" to ")),
    ],
    &[
        f("√x", Type("sqrt(|)")).or("cbrt(x)", Type("cbrt(|)")),
        f("x^2", Type("^2")).or("x^3", Type("^3")),
        f("x^y", Type("^")).or("root(x, y)", Type("root(|, )")),
        f("log10", Type("log10(|)")).or("log2", Type("log2(|)")),
        f("ln", Type("ln(|)")).or("e^x", Type("exp(|)")),
        f("log", Type("log(|, )")).or("10^x", Type("10^")),
    ],
    &[
        f("sin", Type("sin(|)")).or("asin", Type("asin(|)")),
        f("cos", Type("cos(|)")).or("acos", Type("acos(|)")),
        f("tan", Type("tan(|)")).or("atan", Type("atan(|)")),
        f("sinh", Type("sinh(|)")).or("asinh", Type("asinh(|)")),
        f("cosh", Type("cosh(|)")).or("acosh", Type("acosh(|)")),
        f("tanh", Type("tanh(|)")).or("atanh", Type("atanh(|)")),
    ],
    &[
        f("|x|", Type("abs(|)")).or("sign", Type("sign(|)")),
        f("floor", Type("floor(|)")).or("ceil", Type("ceil(|)")),
        f("round", Type("round(|)")).or("trunc", Type("trunc(|)")),
        f("gcd", Type("gcd(|, )")).or("lcm", Type("lcm(|, )")),
        f("min", Type("min(|, )")).or("max", Type("max(|, )")),
        f("%", Type("%")).or("mod", Type(" mod ")),
    ],
    &[
        f("x", Type("x")).or("x =", Press::Store),
        f("(", Type("(")),
        f(")", Type(")")),
        f(",", Type(", ")).or("mean", Type("mean(|, )")),
        f("π", Type("π")).or("τ", Type("τ")),
        f("e", Type("e")).or("φ", Type("φ")),
    ],
];

/// Each arrow, and which way it is from the middle.
const ARROWS: [(Face, Vec2); 4] = [
    (("▲", Press::Up), vec2(0.0, -1.0)),
    (("▼", Press::Down), vec2(0.0, 1.0)),
    (("◀", Press::Left), vec2(-1.0, 0.0)),
    (("▶", Press::Right), vec2(1.0, 0.0)),
];

const NUMBERS: &[&[Key]] = &[
    &[n("7"), n("8"), n("9"), c("Del", Press::Delete), c("AC", Press::Clear)],
    &[n("4"), n("5"), n("6"), op("×", " * "), op("÷", " / ")],
    &[n("1"), n("2"), n("3"), op("+", " + "), op("−", " - ")],
    &[n("0"), n("."), op("×10^n", "e"), op("Ans", "ans"), ENTER],
];

const GAP: f32 = 5.0;
/// Room above a row for what is printed there.
const ABOVE: f32 = 13.0;
/// Wide enough for the functions to go beside the numbers.
const WIDE: f32 = 760.0;

/// Keys that go together, and how tall they are.
struct Block {
    rows: &'static [&'static [Key]],
    key: f32,
    /// Whether the first two rows are around the arrows.
    arrows: bool,
}

impl Block {
    fn above(row: &[Key]) -> f32 {
        if row.iter().any(|k| k.second.is_some() || matches!(k.kind, Kind::Pill)) { ABOVE } else { 0.0 }
    }

    fn height(&self) -> f32 {
        self.rows.iter().map(|row| Block::above(row) + self.key + GAP).sum::<f32>() - GAP
    }
}

fn blocks(mode: Mode, width: f32, window: f32) -> (Vec<Block>, bool) {
    // The keys grow and shrink with the window, within reason.
    let scale = (window / 820.0).clamp(0.8, 1.25);
    match mode {
        Mode::Simple => (vec![Block { rows: SIMPLE, key: 50.0 * scale, arrows: false }], false),
        Mode::Advanced => {
            let functions = Block { rows: SCIENTIFIC, key: 23.0 * scale, arrows: true };
            let mut numbers = Block { rows: NUMBERS, key: 31.0 * scale, arrows: false };
            if width >= WIDE {
                numbers.key += (functions.height() - numbers.height()) / NUMBERS.len() as f32;
            }
            (vec![functions, numbers], width >= WIDE)
        }
    }
}

/// How much room the keys need, in a window as tall as `window`.
pub fn height(mode: Mode, width: f32, window: f32) -> f32 {
    let (blocks, beside) = blocks(mode, width, window);
    let heights = blocks.iter().map(Block::height);
    if beside { heights.fold(0.0, f32::max) } else { heights.sum::<f32>() + GAP * (blocks.len() - 1) as f32 }
}

/// Draws the keys, and returns what was pressed.
pub fn show(ui: &mut Ui, mode: Mode, shift: bool, window: f32) -> Option<Press> {
    let width = ui.available_width();
    let (blocks, beside) = blocks(mode, width, window);
    let (all, _) = ui.allocate_exact_size(Vec2::new(width, height(mode, width, window)), Sense::hover());
    let mut pressed = None;
    let mut at = all.min;
    for block in &blocks {
        let wide = if beside { (width - GAP * 3.0) / 2.0 } else { width };
        let mut y = at.y;
        for row in block.rows {
            let above = Block::above(row);
            let beside_arrows = block.arrows && row.len() == ARROWS.len();
            let columns = row.len() + if beside_arrows { 2 } else { 0 };
            let each = (wide - GAP * (columns - 1) as f32) / columns as f32;
            for (i, key) in row.iter().enumerate() {
                let column = if beside_arrows && i >= 2 { i + 2 } else { i };
                let x = at.x + (each + GAP) * column as f32;
                let rect = Rect::from_min_size(pos2(x, y + above), vec2(each, block.key));
                pressed = pressed.or(show_key(ui, key, rect, shift));
            }
            y += above + block.key + GAP;
        }
        if block.arrows {
            let height = (ABOVE + block.key + GAP) * 2.0 - GAP;
            let rect = Rect::from_center_size(pos2(at.x + wide / 2.0, at.y + height / 2.0), vec2(wide / 3.0, height));
            pressed = pressed.or(show_arrows(ui, rect.shrink2(vec2(6.0, 1.0))));
        }
        if beside {
            at.x += wide + GAP * 3.0;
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

fn interact(ui: &Ui, label: &str, press: Press, rect: Rect, id: Id) -> Response {
    let response = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    match about(press) {
        Some(about) => response.on_hover_text(about),
        None => response,
    }
}

fn show_key(ui: &mut Ui, key: &Key, rect: Rect, shift: bool) -> Option<Press> {
    let second = key.second.filter(|_| shift);
    let (label, press) = second.unwrap_or(key.face);
    let response = interact(ui, label, press, rect, key_id(key.face.0));
    let active = press == Press::Shift && shift;
    let fill = match key.kind {
        Kind::Function => theme::FUNCTION_KEY,
        Kind::Number => theme::NUMBER_KEY,
        Kind::Command => theme::COMMAND_KEY,
        Kind::Pill if active => theme::SHIFTED,
        Kind::Pill => theme::NUMBER_KEY,
    };
    let fill = lit(&response, fill);
    let above = Rect::from_min_max(pos2(rect.left(), rect.top() - ABOVE), rect.right_top());
    let pill = matches!(key.kind, Kind::Pill);
    let (rect, radius) = match pill {
        true => (rect.shrink2(vec2(rect.width() * 0.1, 1.0)), rect.height() / 2.0),
        false => (rect, 5.0),
    };
    // Raised out of the case, with the light from above.
    let down = response.is_pointer_button_down_on();
    ui.painter().rect_filled(rect.expand(1.0).translate(vec2(0.0, 1.0)), radius + 1.0, theme::EDGE);
    ui.painter().rect_filled(rect, radius, fill.lerp_to_gamma(Color32::BLACK, 0.25));
    let top = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - if down { 0.0 } else { 2.0 }));
    let shine = Stroke::new(1.0, fill.lerp_to_gamma(Color32::WHITE, 0.12));
    ui.painter().rect(top, radius, fill, shine, StrokeKind::Inside);
    if pill {
        let color = if press == Press::Shift { theme::SHIFTED } else { theme::PRINT };
        typeset::centred(ui, &face(label), 10.5, above, color);
        return response.clicked().then_some(press);
    }
    let size = match key.kind {
        Kind::Function => (rect.height() * 0.58).clamp(12.0, 17.0),
        _ => (rect.height() * 0.55).clamp(14.0, 26.0),
    };
    let text = if second.is_some() { theme::SHIFTED } else { Color32::WHITE };
    typeset::centred(ui, &face(label), size, top.shrink2(vec2(3.0, 1.0)), text);
    if let Some((second, _)) = key.second {
        typeset::centred(ui, &face(second), 10.5, above, theme::SHIFTED);
    }
    response.clicked().then_some(press)
}

/// One oval key that does something different on each side.
fn show_arrows(ui: &mut Ui, rect: Rect) -> Option<Press> {
    let (centre, radius) = (rect.center(), rect.size() / 2.0);
    let oval = |centre, radius, fill| EllipseShape::filled(centre, radius, fill);
    ui.painter().add(oval(centre + vec2(0.0, 1.0), radius + Vec2::splat(1.5), theme::EDGE));
    ui.painter().add(oval(centre, radius, theme::NUMBER_KEY.lerp_to_gamma(Color32::BLACK, 0.25)));
    ui.painter().add(oval(centre - vec2(0.0, 1.0), radius - vec2(0.5, 1.0), theme::NUMBER_KEY));
    let mut pressed = None;
    for ((label, press), way) in ARROWS {
        // Left and right have the full height of their ends, and the others share the middle.
        let size = if way.x != 0.0 { vec2(rect.width() * 0.3, rect.height() * 0.8) } else { rect.size() * vec2(0.4, 0.5) };
        let area = Rect::from_center_size(centre + way * (radius - size / 2.0), size);
        let response = interact(ui, about(press).as_deref().unwrap_or(label), press, area, key_id(label));
        let lively = response.hovered() || response.has_focus();
        let color = if lively { theme::SHIFTED } else { Color32::WHITE };
        typeset::centred(ui, &face(label), 10.0, Rect::from_center_size(centre + way * radius * 0.74, Vec2::splat(14.0)), color);
        if response.clicked() {
            pressed = Some(press);
        }
    }
    pressed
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
        Type("e") => "e, or ×10 to a power straight after a number".into(),
        Type(" to ") => "convert to another unit, as in 60 mph to km/h".into(),
        Type("ans") => "the last answer".into(),
        Type("x") => "the value stored as x".into(),
        Type(text) => {
            let name = text.split('(').next().unwrap_or(text).trim();
            let function = FUNCTIONS.iter().find(|f| f.name == name).map(|f| format!("{}: {}", f.usage, f.about));
            let constant = || CONSTANTS.iter().find(|c| c.name == name || c.aliases.contains(&name));
            return function.or_else(|| constant().map(|c| c.about.to_string()));
        }
        Press::Clear => "clear the input (Escape)".into(),
        Press::Store => "store this as x".into(),
        Press::Decimal => "change the answer to or from a decimal".into(),
        Press::NextUnit => "show the answer in the next unit (Alt+U)".into(),
        Press::Shift => "use what is written above the next key".into(),
        Press::MoreDigits => "work out more digits (Alt+M)".into(),
        Press::Up => "the calculation before (Up)".into(),
        Press::Down => "the calculation after (Down)".into(),
        Press::Left => "move left (Left)".into(),
        Press::Right => "move right (Right)".into(),
        Press::Delete | Press::Enter => return None,
    })
}

#[cfg(test)]
pub fn faces(mode: Mode) -> Vec<Face> {
    let (blocks, _) = blocks(mode, 500.0, 800.0);
    let keys = blocks.iter().flat_map(|b| b.rows.iter().copied().flatten());
    let arrows = ARROWS.iter().map(|a| a.0).filter(|_| mode == Mode::Advanced);
    keys.flat_map(|k| [Some(k.face), k.second]).flatten().chain(arrows).collect()
}
