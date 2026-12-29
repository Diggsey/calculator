//! Where the reference panel is.

use super::MIN_WIDTH;
use crate::platform;
use eframe::egui::{Context, Vec2};

pub const DEFAULT_WIDTH: f32 = 236.0;
/// How many frames to wait for the window to change size, as it might not be allowed to.
const PATIENCE: u32 = 30;

/// The window changes size to make room for the panel, rather than everything else.
pub struct SidePanel {
    pub shown: bool,
    pub width: f32,
    /// Whether the window was made wider for it.
    pub widened: bool,
    /// Whether it is about to be shown, how wide the window will be, and how long that has
    /// left to happen.
    changing: Option<(bool, f32, u32)>,
}

impl SidePanel {
    /// `width` is how wide it was the last time, or 0.
    pub fn new(shown: bool, widened: bool, width: f32) -> SidePanel {
        if shown {
            platform::widen(width);
        }
        SidePanel { shown, width: if width > 0.0 { width } else { DEFAULT_WIDTH }, widened, changing: None }
    }

    /// Shows or hides it once the window is the right size, so that nothing jumps about.
    pub fn update(&mut self, ctx: &Context, wanted: bool) {
        let window = ctx.content_rect().size();
        if let Some((show, target, patience)) = self.changing {
            let done = if show { window.x >= target - 1.0 } else { window.x <= target + 1.0 };
            if done || patience == 0 {
                self.shown = show;
                self.widened = show && done;
                self.changing = None;
            } else {
                self.changing = Some((show, target, patience - 1));
                ctx.request_repaint();
            }
        } else if wanted != self.shown {
            platform::widen(if wanted { self.width } else { 0.0 });
            let fixed = ctx.input(|i| i.viewport().maximized == Some(true) || i.viewport().fullscreen == Some(true));
            if fixed || !(wanted || self.widened) {
                self.shown = wanted;
                self.widened = false;
                return;
            }
            let change = if wanted { self.width } else { -self.width };
            let target = (window.x + change).max(MIN_WIDTH);
            platform::resize(ctx, Vec2::new(target, window.y));
            self.changing = Some((wanted, target, PATIENCE));
            ctx.request_repaint();
        }
    }
}
