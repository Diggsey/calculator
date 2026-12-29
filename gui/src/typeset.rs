//! Draws a layout from the engine: fractions as one thing over another, and so on.

use eframe::egui::epaint::QuadraticBezierShape;
use eframe::egui::{
    Color32, FontFamily, FontId, Galley, Pos2, Rect, Response, Role, Sense, Stroke, TextStyle, Ui, Vec2, WidgetInfo,
    pos2, vec2,
};
use engine::Math;
use std::sync::Arc;

/// The smallest that anything raised gets.
const SMALLEST: f32 = 9.0;

enum Shape {
    Text(Arc<Galley>, Pos2),
    Line([Pos2; 2], f32),
    Curve([Pos2; 3], f32),
}

/// Something laid out. Its baseline is at a height of 0, and up is negative.
struct Piece {
    width: f32,
    above: f32,
    below: f32,
    shapes: Vec<Shape>,
}

impl Piece {
    fn empty() -> Piece {
        Piece { width: 0.0, above: 0.0, below: 0.0, shapes: vec![] }
    }

    fn height(&self) -> f32 {
        self.above + self.below
    }

    /// Puts another here, with its baseline `down` from this one's.
    fn add(&mut self, other: Piece, x: f32, down: f32) {
        self.width = self.width.max(x + other.width);
        self.above = self.above.max(other.above - down);
        self.below = self.below.max(other.below + down);
        let by = vec2(x, down);
        self.shapes.extend(other.shapes.into_iter().map(|shape| match shape {
            Shape::Text(galley, at) => Shape::Text(galley, at + by),
            Shape::Line(ends, width) => Shape::Line(ends.map(|p| p + by), width),
            Shape::Curve(points, width) => Shape::Curve(points.map(|p| p + by), width),
        }));
    }

    fn append(&mut self, other: Piece) {
        self.add(other, self.width, 0.0);
    }
}

fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

fn text(ui: &Ui, text: &str, size: f32) -> Piece {
    // The colour is chosen when it is drawn.
    let galley = ui.painter().layout_no_wrap(text.into(), font(size), Color32::PLACEHOLDER);
    let baseline = galley.rows.first().and_then(|r| r.glyphs.first()).map_or(size, |g| g.pos.y);
    let (width, height) = (galley.size().x, galley.size().y);
    // Fonts leave more room than their letters need, which would hold fractions apart.
    let (above, below) = (size * 0.80, size * 0.22);
    let shapes = vec![Shape::Text(galley, pos2(0.0, -baseline))];
    Piece { width, above: above.min(baseline), below: below.min(height - baseline), shapes }
}

fn row<'a>(ui: &Ui, parts: impl IntoIterator<Item = &'a Math>, size: f32) -> Piece {
    let mut out = Piece::empty();
    parts.into_iter().for_each(|x| out.append(piece(ui, x, size)));
    out
}

/// Brackets, or upright lines, as tall as what is inside.
fn enclose(ui: &Ui, inside: Piece, size: f32, bars: bool) -> Piece {
    let line = stroke(size);
    if !bars && inside.height() < size * 1.25 {
        let mut out = text(ui, "(", size);
        out.append(inside);
        out.append(text(ui, ")", size));
        return out;
    }
    let (top, bottom) = (-inside.above - size * 0.08, inside.below + size * 0.08);
    let (room, middle) = (size * if bars { 0.22 } else { 0.38 }, (top + bottom) / 2.0);
    let far = room * 2.0 + inside.width;
    let mut out = Piece { width: far, above: -top, below: bottom, shapes: vec![] };
    let side = |x: f32, bulge: f32| {
        if bars {
            Shape::Line([pos2(x, top), pos2(x, bottom)], line)
        } else {
            Shape::Curve([pos2(x, top), pos2(x + bulge, middle), pos2(x, bottom)], line)
        }
    };
    let edge = room * if bars { 0.5 } else { 0.75 };
    out.shapes.extend([side(edge, -room * 1.1), side(far - edge, room * 1.1)]);
    out.add(inside, room, 0.0);
    out
}

fn stroke(size: f32) -> f32 {
    (size / 14.0).max(1.0)
}

fn piece(ui: &Ui, math: &Math, size: f32) -> Piece {
    let line = stroke(size);
    match math {
        Math::Text(t) => text(ui, t, size),
        Math::Row(xs) => row(ui, xs, size),
        Math::Fraction(top, bottom) => {
            let smaller = (size * 0.85).max(SMALLEST.min(size));
            let (top, bottom) = (piece(ui, top, smaller), piece(ui, bottom, smaller));
            // Level with the middle of a minus sign.
            let (axis, gap, margin) = (-size * 0.28, size * 0.14 + line, size * 0.12);
            let width = top.width.max(bottom.width) + margin * 2.0;
            let mut out = Piece::empty();
            out.shapes.push(Shape::Line([pos2(margin * 0.5, axis), pos2(width + margin * 0.5, axis)], line));
            let (x, down) = (margin * 0.5 + (width - top.width) / 2.0, axis - gap - top.below);
            out.add(top, x, down);
            let (x, down) = (margin * 0.5 + (width - bottom.width) / 2.0, axis + gap + bottom.above);
            out.add(bottom, x, down);
            out.width = width + margin;
            out
        }
        Math::Power(base, exponent) => {
            let mut out = piece(ui, base, size);
            let exponent = piece(ui, exponent, (size * 0.7).max(SMALLEST.min(size)));
            // Raised to the top of the base, and no lower than usual for a tall exponent.
            let up = (out.above - size * 0.35).max(size * 0.35 + exponent.below);
            out.add(exponent, out.width + size * 0.04, -up);
            out
        }
        Math::Root(degree, inside) => {
            let inside = piece(ui, inside, size);
            let (top, bottom) = (-inside.above - size * 0.14 - line, inside.below);
            let mut out = Piece::empty();
            // The degree sits over the short arm of the sign.
            let arm = pos2(0.0, bottom - (bottom - top) * 0.45);
            if let Some(degree) = degree {
                let degree = piece(ui, degree, (size * 0.6).max(SMALLEST.min(size)));
                let down = arm.y - degree.below - size * 0.05;
                out.add(degree, 0.0, down);
            }
            let start = (out.width - size * 0.22).max(0.0);
            let (low, high) = (start + size * 0.28, start + size * 0.5);
            let end = high + inside.width + size * 0.12;
            let points = [
                pos2(start, arm.y + size * 0.05),
                pos2(start + size * 0.1, arm.y),
                pos2(low, bottom),
                pos2(high, top),
                pos2(end, top),
            ];
            out.shapes.extend(points.windows(2).map(|p| Shape::Line([p[0], p[1]], line)));
            out.add(inside, high + size * 0.06, 0.0);
            out.above = out.above.max(line - top);
            out.width = out.width.max(end) + size * 0.06;
            out
        }
        Math::Brackets(x) => enclose(ui, piece(ui, x, size), size, false),
        Math::Bars(x) => enclose(ui, piece(ui, x, size), size, true),
    }
}

/// Splits into lines no wider than `width`, or gives up if something can't be split.
fn lines(ui: &Ui, math: &Math, size: f32, width: f32) -> Option<Vec<Piece>> {
    let parts = match math {
        Math::Row(xs) => &xs[..],
        x => std::slice::from_ref(x),
    };
    let mut out = vec![Piece::empty()];
    for part in parts {
        let whole = piece(ui, part, size);
        let last = out.last_mut().expect("there is always a line");
        if last.width + whole.width <= width {
            last.append(whole);
        } else if let (Math::Text(t), true) = (part, whole.width > width) {
            // Long numbers can be split anywhere.
            for c in t.chars() {
                let c = text(ui, c.encode_utf8(&mut [0; 4]), size);
                if out[out.len() - 1].width + c.width > width {
                    out.push(Piece::empty());
                }
                out.last_mut()?.append(c);
            }
        } else if whole.width <= width {
            out.push(whole);
        } else {
            return None;
        }
    }
    Some(out)
}

pub struct Style {
    pub size: f32,
    pub color: Color32,
    /// Whether it has a background, as something chosen from a list.
    pub selected: bool,
    /// Whether to cut it short, rather than start new lines.
    pub one_line: bool,
}

/// Something that can be clicked. `plain` is what it says, for screen readers, and is drawn
/// instead if the layout doesn't fit.
pub fn show(ui: &mut Ui, math: &Math, plain: &str, style: Style) -> Response {
    let Style { size, color, selected, one_line } = style;
    let pad = if one_line { vec2(6.0, 3.0) } else { vec2(0.0, 2.0) };
    let width = (ui.available_width() - pad.x * 2.0).max(size);
    let fits = lines(ui, math, size, width).filter(|l| l.len() == 1 || !one_line);
    let lines = fits.unwrap_or_else(|| {
        let mut job = eframe::egui::text::LayoutJob::simple(plain.into(), font(size), Color32::PLACEHOLDER, width);
        job.wrap.break_anywhere = true;
        if one_line {
            job.wrap.max_rows = 1;
        }
        let galley = ui.painter().layout_job(job);
        let (width, height) = (galley.size().x, galley.size().y);
        vec![Piece { width, above: 0.0, below: height, shapes: vec![Shape::Text(galley, Pos2::ZERO)] }]
    });
    let gap = size * 0.35;
    let height = lines.iter().map(Piece::height).sum::<f32>() + gap * (lines.len() - 1) as f32;
    let wide = lines.iter().map(|l| l.width).fold(0.0, f32::max);
    // Short lines still leave room for tall letters.
    let desired = vec2(wide, height.max(ui.text_style_height(&TextStyle::Body))) + pad * 2.0;
    let (rect, response) = ui.allocate_exact_size(desired, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, plain));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let color = if selected {
        ui.visuals().selection.stroke.color
    } else if response.hovered() {
        ui.visuals().widgets.hovered.fg_stroke.color
    } else {
        color
    };
    let back = if selected { Some(ui.visuals().selection.bg_fill) } else { None };
    if let Some(back) = back.or((one_line && response.hovered()).then_some(ui.visuals().widgets.hovered.weak_bg_fill)) {
        ui.painter().rect_filled(rect, 4.0, back);
    }
    let mut at = rect.left_top() + pad + vec2(0.0, (rect.height() - pad.y * 2.0 - height) / 2.0);
    for line in lines {
        draw(ui, &line, at + vec2(0.0, line.above), color);
        at.y += line.height() + gap;
    }
    response
}

/// Draws in the middle of `rect`, smaller if it has to be.
pub fn centred(ui: &Ui, math: &Math, size: f32, rect: Rect, color: Color32) {
    let mut x = piece(ui, math, size);
    let fit = (rect.width() / x.width).min(rect.height() / x.height());
    if fit < 1.0 {
        x = piece(ui, math, size * fit);
    }
    let corner = rect.center() - vec2(x.width, x.height()) / 2.0;
    draw(ui, &x, corner + vec2(0.0, x.above), color);
}

fn draw(ui: &Ui, piece: &Piece, origin: Pos2, color: Color32) {
    let move_by: Vec2 = origin.to_vec2();
    for shape in &piece.shapes {
        match shape {
            Shape::Text(galley, at) => ui.painter().galley(*at + move_by, galley.clone(), color),
            Shape::Line(ends, width) => {
                ui.painter().line_segment(ends.map(|p| p + move_by), Stroke::new(*width, color));
            }
            Shape::Curve(points, width) => {
                let points = points.map(|p| p + move_by);
                let stroke = Stroke::new(*width, color);
                ui.painter().add(QuadraticBezierShape::from_points_stroke(
                    points,
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ));
            }
        }
    }
}

/// The room a layout takes on one line.
#[cfg(test)]
pub fn size(ui: &Ui, math: &Math, size: f32) -> Rect {
    let piece = piece(ui, math, size);
    Rect::from_min_max(pos2(0.0, -piece.above), pos2(piece.width, piece.below))
}
