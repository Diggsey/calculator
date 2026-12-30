//! Where calculations are typed. Keys change it an item at a time, as `items` has it.

use crate::items::{self, BLANK, Insert};
use crate::typeset::{self, Style};
use crate::worker::View;
use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{Align, Align2, Context, EventFilter, FontId, Frame, Id, Rect, Role, Sense, TextEdit, Ui, Vec2, WidgetInfo};
use engine::Layout;

/// The size of what the input comes to, and the least room between them.
const PREVIEW: f32 = 14.0;
const APART: f32 = 20.0;
const MARGIN: f32 = 8.0;

pub fn input_id() -> Id {
    Id::unique("input")
}

#[derive(Default)]
pub struct Editor {
    pub text: String,
    /// The text, if it has a 1 that was only added to divide by a unit.
    implied: Option<String>,
    /// Both ends of the selection, as of the last frame.
    cursor: Option<(usize, usize)>,
    /// The room above the input for what it comes to, if that didn't fit beside it.
    above: f32,
}

impl Editor {
    /// The state of the input, and the start and end of what is selected in it.
    fn selection(&self, ctx: &Context) -> (TextEditState, usize, usize) {
        let state = TextEditState::load(ctx, input_id()).unwrap_or_default();
        let length = self.text.chars().count();
        let (from, to) = state.cursor.char_range().map_or((length, length), |range| {
            let range = range.as_sorted_char_range();
            (range.start.0.min(length), range.end.0.min(length))
        });
        (state, from, to)
    }

    /// Types something in place of whatever is selected, or around it for a function.
    pub fn insert(&mut self, ctx: &Context, insert: Insert) {
        let (state, from, to) = self.selection(ctx);
        let chars: Vec<char> = self.text.chars().collect();
        let (before, after) = (chars[..from].iter().collect::<String>(), chars[to..].iter().collect::<String>());
        let selected: String = chars[from..to].iter().collect();
        if from < to
            && let Some((left, right)) = items::wrap(&before, &selected, insert, &after)
            // A blank is replaced, except by something that goes after it, as in □².
            && (selected.chars().ne([BLANK]) || left.trim().is_empty())
        {
            self.text = format!("{before}{left}{selected}{right}{after}");
            let start = from + left.chars().count();
            let mut inside = self.text.chars().skip(start).take(to - from + right.chars().count());
            let end = start + to - from + right.chars().count();
            let blank = inside.position(|c| c == BLANK).map(|i| start + i);
            self.put_cursor(ctx, state, blank.unwrap_or(end), blank.is_some());
            return;
        }
        // Whether there is a 1 only because something had to be divided.
        let implied = self.implied.take().is_some_and(|input| input == self.text);
        if from == to
            && let Some(before) = items::multiply(&before, insert, implied)
        {
            self.text = format!("{before}{after}");
            self.put_cursor(ctx, state, before.chars().count(), false);
            return;
        }
        let dividing = matches!(insert, Insert::Per(_));
        let text = items::typed(&before, insert, &after);
        let implied = dividing && (implied || text.trim_start().starts_with("1/"));
        self.text = format!("{before}{text}{after}");
        self.implied = implied.then(|| self.text.clone());
        let blank = text.chars().position(|c| c == BLANK);
        self.put_cursor(ctx, state, from + blank.unwrap_or(text.chars().count()), blank.is_some());
    }

    /// Puts the cursor somewhere, and selects the blank there if there is one.
    fn put_cursor(&mut self, ctx: &Context, mut state: TextEditState, at: usize, blank: bool) {
        let end = at + blank as usize;
        self.cursor = Some((end, at));
        state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(at), CCursor::new(end))));
        state.store(ctx, input_id());
        ctx.memory_mut(|m| m.request_focus(input_id()));
    }

    /// Types a value, in brackets if it would otherwise mix with what is around it.
    pub fn insert_value(&mut self, ctx: &Context, value: &str) {
        let whole = self.text.trim().is_empty() || value.len() > 1 && value.chars().all(|c| c.is_ascii_digit() || c == '.');
        self.insert(ctx, Insert::Text(&if whole { value.to_string() } else { format!("({value})") }));
    }

    /// Deletes what is selected, or the item before the cursor.
    pub fn delete(&mut self, ctx: &Context) {
        if self.delete_item(ctx, false) {
            return;
        }
        let mut state = TextEditState::load(ctx, input_id()).unwrap_or_default();
        if let Some(range) = state.cursor.char_range().filter(CCursorRange::is_empty) {
            let at = range.primary.index.0;
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(at.saturating_sub(1)), CCursor::new(at))));
            state.store(ctx, input_id());
        }
        self.insert(ctx, Insert::Text(""));
    }

    /// Selects the next blank to fill in, or the one before. Returns whether there is one.
    pub fn go_to_blank(&mut self, ctx: &Context, forwards: bool) -> bool {
        let state = TextEditState::load(ctx, input_id()).unwrap_or_default();
        let at = state.cursor.char_range().map_or(0, |r| r.as_sorted_char_range().start.0);
        // The one that the cursor is just before counts as the next, unless it is selected.
        let selected = state.cursor.char_range().is_some_and(|r| !r.is_empty());
        let next = match at.checked_sub(1) {
            _ if selected || !forwards => items::next_blank(&self.text, at, forwards),
            Some(before) => items::next_blank(&self.text, before, true),
            None if self.text.starts_with(BLANK) => Some(0),
            None => items::next_blank(&self.text, 0, true),
        };
        if let Some(next) = next {
            self.put_cursor(ctx, state, next, true);
        }
        next.is_some()
    }

    /// Deletes all of something like `floor(` that is beside the cursor. Does nothing if there
    /// isn't one, or if anything is selected.
    pub fn delete_item(&mut self, ctx: &Context, forwards: bool) -> bool {
        let (state, start, end) = self.selection(ctx);
        // The one character that would go, if that is all.
        let single = match end - start {
            0 if forwards => Some(start),
            0 => start.checked_sub(1),
            1 => Some(start),
            _ => None,
        };
        if let Some(single) = single.filter(|i| self.text.chars().nth(*i) == Some(BLANK))
            && let Some((text, at)) = items::remove_blank(&self.text, single)
        {
            self.text = text;
            self.put_cursor(ctx, state, at, false);
            return true;
        }
        if start != end {
            return false;
        }
        let Some(item) = items::beside(&self.text, start, forwards) else { return false };
        let at = item.start;
        self.text = items::remove(&self.text, item);
        self.put_cursor(ctx, state, at, false);
        true
    }

    /// Without the focus, the input forgets what was selected.
    fn keep_selection(&self, ctx: &Context) {
        let Some((primary, secondary)) = self.cursor.filter(|(a, b)| a != b) else { return };
        let Some(mut state) = TextEditState::load(ctx, input_id()) else { return };
        if state.cursor.char_range().is_some_and(|r| r.is_empty() && r.primary.index.0 == primary) {
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(secondary), CCursor::new(primary))));
            state.store(ctx, input_id());
        }
    }

    /// Keeps the cursor out of the middle of things like `floor(`.
    fn snap_cursor(&mut self, ctx: &Context, changed: bool) {
        let Some(mut state) = TextEditState::load(ctx, input_id()) else { return };
        let Some(range) = state.cursor.char_range() else { return };
        let ends = (range.primary.index.0, range.secondary.index.0);
        let before = self.cursor.replace(ends);
        // While something is being typed it might not be what it looks like yet.
        if changed || before == Some(ends) {
            return;
        }
        // Going next to a blank selects it, but it can be left again.
        let blank = |at: usize| self.text.chars().nth(at) == Some(BLANK);
        let near = [Some(ends.0), ends.0.checked_sub(1)].into_iter().flatten().find(|at| blank(*at));
        if let Some(at) = near.filter(|_| range.is_empty())
            && !before.is_some_and(|(a, b)| a.min(b) == at && a.max(b) == at + 1)
        {
            self.put_cursor(ctx, state, at, true);
            ctx.request_repaint();
            return;
        }
        let pointing = ctx.input(|i| i.pointer.any_down() || i.pointer.any_released());
        let from = before.filter(|_| !pointing).map(|b| b.0);
        let primary = items::snap(&self.text, ends.0, from);
        let secondary = if range.is_empty() { primary } else { items::snap(&self.text, ends.1, None) };
        if (primary, secondary) != ends {
            state.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(secondary), CCursor::new(primary))));
            state.store(ctx, input_id());
            self.cursor = Some((primary, secondary));
            ctx.request_repaint();
        }
    }

    /// Starts again with this text.
    pub fn replace(&mut self, ctx: &Context, text: String) {
        let state = TextEditState::load(ctx, input_id()).unwrap_or_default();
        let at = text.chars().count();
        self.text = text;
        self.put_cursor(ctx, state, at, false);
    }

    /// Shows what it comes to in the same box, on the right.
    pub fn show(&mut self, ui: &mut Ui, size: f32, preview: Option<&View>) {
        let font = FontId::monospace(size);
        let typed = ui.painter().layout_no_wrap(self.text.clone(), font.clone(), ui.visuals().text_color()).size();
        let preview = preview.map(|p| (Layout::Row(vec![Layout::Text("= ".into()), p.layout.clone()]), format!("= {}", p.text)));
        let needs = preview.as_ref().map(|(layout, _)| typeset::size(ui, layout, PREVIEW).size());
        let room = ui.available_width() - MARGIN * 2.0 - typed.x - APART;
        // A tall one can be shrunk a little.
        let beside = needs.is_some_and(|n| n.x <= room && n.y <= (typed.y + MARGIN) * 1.3);
        if beside || self.text.is_empty() {
            self.above = 0.0;
        }
        let color = ui.visuals().weak_text_color();
        Frame::NONE.fill(ui.visuals().extreme_bg_color).corner_radius(4.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let over = preview.as_ref().filter(|_| !beside);
            if over.is_some() || self.above > 0.0 {
                // It keeps its room between previews, so that nothing moves with every key.
                let across = eframe::egui::Layout::right_to_left(Align::Center);
                let shown = ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), self.above), across, |ui| {
                    ui.set_min_height(self.above);
                    if let Some((layout, text)) = over {
                        typeset::show(ui, layout, text, Style { size: PREVIEW, color, selected: false, one_line: true });
                    }
                });
                self.above = shown.response.rect.height();
            }
            let input = self.input(ui, font);
            if let (true, Some((layout, text)), Some(needs)) = (beside, &preview, needs) {
                let within = input.shrink2(Vec2::new(MARGIN, 3.0));
                let rect = Align2::RIGHT_CENTER.align_size_within_rect(Vec2::new(needs.x, within.height()), within);
                typeset::centred(ui, layout, PREVIEW, rect, color);
                let response = ui.interact(rect, Id::unique("preview"), Sense::hover());
                response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
            }
        });
    }

    fn input(&mut self, ui: &mut Ui, font: FontId) -> Rect {
        let edit = TextEdit::singleline(&mut self.text)
            .id(input_id())
            .font(font)
            .frame(Frame::NONE.inner_margin(MARGIN))
            .hint_text("Type a calculation")
            .desired_width(f32::INFINITY)
            // Tab and Escape have other uses here than leaving the input.
            .event_filter(EventFilter { tab: true, escape: true, horizontal_arrows: true, vertical_arrows: true });
        let response = ui.add(edit);
        let changed = response.changed();
        // A click on a key takes the focus away while the input is being drawn.
        if !changed && !ui.memory(|m| m.has_focus(input_id())) {
            self.keep_selection(ui.ctx());
        }
        self.snap_cursor(&ui.ctx().clone(), changed);
        response.rect
    }
}
