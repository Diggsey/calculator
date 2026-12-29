//! Colours after a pocket scientific calculator: a navy case with a grey-green display.

use eframe::egui::{Color32, Stroke, Visuals};

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub const CASE: Color32 = rgb(36, 43, 64);
/// Around the display and between the keys.
pub const EDGE: Color32 = rgb(19, 23, 36);
pub const GOLD: Color32 = rgb(205, 180, 120);
/// Printed on the case, for keys with nothing on them.
pub const PRINT: Color32 = rgb(165, 172, 186);
/// What keys do after Shift.
pub const SHIFTED: Color32 = rgb(214, 194, 72);
pub const FUNCTION_KEY: Color32 = rgb(27, 28, 32);
pub const NUMBER_KEY: Color32 = rgb(121, 127, 134);
pub const COMMAND_KEY: Color32 = rgb(186, 92, 122);
/// Behind the equals sign that stands for the program.
#[cfg(any(not(target_arch = "wasm32"), test))]
pub const ICON: Color32 = rgb(37, 99, 235);

/// The same colours for every state of a control, apart from its background.
fn controls(visuals: &mut Visuals, text: Color32, back: [Color32; 3], line: Color32) {
    let w = &mut visuals.widgets;
    let states = [(&mut w.inactive, back[0]), (&mut w.hovered, back[1]), (&mut w.active, back[2]), (&mut w.open, back[1])];
    for (state, fill) in states {
        state.fg_stroke = Stroke::new(1.0, text);
        state.bg_stroke = Stroke::new(1.0, line);
        (state.bg_fill, state.weak_bg_fill) = (fill, fill);
    }
    w.noninteractive.fg_stroke = Stroke::new(1.0, text);
    w.noninteractive.bg_stroke = Stroke::new(1.0, line);
}

/// For everything that isn't in the display.
pub fn case() -> Visuals {
    let mut v = Visuals::dark();
    controls(&mut v, rgb(222, 225, 232), [rgb(51, 59, 84), rgb(66, 75, 104), rgb(80, 90, 122)], Color32::TRANSPARENT);
    v.widgets.noninteractive.bg_stroke.color = rgb(66, 75, 104);
    (v.panel_fill, v.window_fill, v.extreme_bg_color) = (CASE, rgb(44, 52, 76), EDGE);
    v.window_stroke.color = EDGE;
    v.weak_text_color = Some(PRINT);
    (v.selection.bg_fill, v.selection.stroke.color) = (GOLD, EDGE);
    v
}

/// For the display, which is dark on light unless `night`.
pub fn display(night: bool) -> Visuals {
    let (back, ink, faint, error) = match night {
        false => (rgb(164, 181, 164), rgb(22, 30, 36), rgb(58, 71, 66), rgb(128, 16, 24)),
        true => (rgb(17, 25, 23), rgb(186, 220, 194), rgb(122, 152, 132), rgb(245, 140, 130)),
    };
    let mut v = if night { Visuals::dark() } else { Visuals::light() };
    let tint = |amount| back.lerp_to_gamma(ink, amount);
    controls(&mut v, ink, [tint(0.08), tint(0.18), tint(0.28)], tint(0.35));
    (v.panel_fill, v.window_fill, v.extreme_bg_color) = (back, back, tint(0.06));
    v.window_stroke.color = ink;
    v.weak_text_color = Some(faint);
    v.error_fg_color = error;
    (v.selection.bg_fill, v.selection.stroke) = (ink, Stroke::new(1.0, back));
    v.text_cursor.stroke.color = ink;
    v
}
