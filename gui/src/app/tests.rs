//! Uses the app without a window, by its keys and by typing.

use super::*;
use crate::typeset;
use eframe::egui::Id;
use eframe::egui::text_edit::TextEditState;
use eframe::egui::{self, PointerButton, Rect, pos2};
use engine::functions::{CONSTANTS, FUNCTIONS};
use engine::units::UNITS;
use std::time::Instant;

/// The app without a window.
struct Screen {
    ctx: Context,
    app: App,
    size: Vec2,
    maximized: bool,
}

impl Screen {
    fn new(start: &[&str]) -> Screen {
        Screen::reopened(Saved::default(), start)
    }

    fn reopened(saved: Saved, start: &[&str]) -> Screen {
        let ctx = Context::default();
        let app = App::new(&ctx, saved, start.iter().map(|s| s.to_string()).collect());
        let mut screen = Screen { ctx, app, size: Vec2::new(520.0, 720.0), maximized: false };
        screen.settle();
        screen
    }

    fn frame(&mut self, events: Vec<Event>) {
        let screen_rect = Some(Rect::from_min_size(pos2(0.0, 0.0), self.size));
        let mut input = RawInput { screen_rect, events, ..Default::default() };
        input.viewports.entry(input.viewport_id).or_default().maximized = Some(self.maximized);
        eframe::App::raw_input_hook(&mut self.app, &self.ctx, &mut input);
        let mut output = self.ctx.run_ui(input, |ui| self.app.draw(ui));
        // There is nothing to upload them to.
        output.textures_delta.clear();
        for command in output.viewport_output.values().flat_map(|v| &v.commands) {
            if let egui::ViewportCommand::InnerSize(size) = command {
                self.size = *size;
            }
        }
    }

    /// Draws until everything asked for has been worked out.
    fn settle(&mut self) {
        let start = Instant::now();
        self.frame(vec![]);
        self.frame(vec![]);
        while self.app.waiting > 0 {
            assert!(start.elapsed().as_secs() < 20, "no reply");
            std::thread::sleep(std::time::Duration::from_millis(2));
            self.frame(vec![]);
        }
    }

    fn write(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.into())]);
    }

    fn press(&mut self, modifiers: Modifiers, key: Key) {
        let event = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        self.frame(vec![Event::ModifiersChanged(modifiers), event(true)]);
        self.frame(vec![event(false), Event::ModifiersChanged(Modifiers::NONE)]);
        self.settle();
    }

    fn enter(&mut self, text: &str) {
        self.write(text);
        self.press(Modifiers::NONE, Key::Enter);
    }

    fn last(&self) -> &str {
        match &self.app.entries.last().unwrap().result {
            Some(Ok(text) | Err(text)) => text,
            None => panic!("not worked out"),
        }
    }
}

#[test]
fn typing_and_entering() {
    let mut s = Screen::new(&[]);
    s.enter("sqrt(8) + 1/2");
    assert_eq!((s.last(), s.app.editor.text.as_str()), ("1/2 + 2√2", ""));
    s.enter("ans * 2");
    assert_eq!(s.last(), "1 + 4√2");
    s.enter("1/0");
    assert_eq!(s.last(), "division by zero");
    // The earlier answers stay as they were.
    assert_eq!(s.app.entries[1].result, Some(Ok("1 + 4√2".into())));
}

#[test]
fn expressions_to_start_with() {
    let s = Screen::new(&["x = 3/4", "x + 1/4", "20 °C to °F"]);
    let results: Vec<_> = s.app.entries.iter().map(|e| e.result.clone().unwrap().unwrap()).collect();
    assert_eq!(results, ["0.75", "1", "68 °F"]);
}

/// The page says what each of its examples should give.
#[test]
fn examples_on_the_page() {
    let page = include_str!("../../index.html");
    let mut s = Screen::new(&[]);
    s.write("1 + ");
    let mut count = 0;
    for example in page.split("<button data-gives=\"").skip(1) {
        let (gives, rest) = example.split_once("\">").unwrap();
        let (text, _) = rest.split_once("</button>").unwrap();
        s.app.enter(text.into());
        s.settle();
        assert_eq!(s.last(), gives, "{text}");
        count += 1;
    }
    assert_eq!(count, page.matches("<button").count());
    // They leave what is being typed alone.
    assert_eq!(s.app.editor.text, "1 + ");
}

/// Somewhere to save that isn't a file.
#[derive(Default)]
struct Memory(std::collections::HashMap<String, String>);

impl eframe::Storage for Memory {
    fn get_string(&self, key: &str) -> Option<String> {
        self.0.get(key).cloned()
    }
    fn set_string(&mut self, key: &str, value: String) {
        self.0.insert(key.into(), value);
    }
    fn remove_string(&mut self, key: &str) {
        self.0.remove(key);
    }
    fn flush(&mut self) {}
}

#[test]
fn closing_and_opening_again() {
    let mut s = Screen::new(&["x = sqrt(2) km", "1/0", "2 W to dBm"]);
    s.app.keypad = false;
    s.app.mode = Mode::Simple;
    s.press(Modifiers::ALT, Key::U);
    let mut storage = Memory::default();
    s.app.save_over(&mut storage, None);

    let mut again = Screen::reopened(App::load(Some(&storage)), &[]);
    assert_eq!(again.app.problem, None);
    assert!(!again.app.keypad && again.app.mode == Mode::Simple);
    for (old, new) in s.app.entries.iter().zip(&again.app.entries) {
        assert_eq!((&old.input, &old.result), (&new.input, &new.result));
    }
    assert_eq!(again.app.entries.len(), 3);
    again.press(Modifiers::NONE, Key::ArrowUp);
    assert_eq!(again.app.editor.text, "2 W to dBm");
    again.press(Modifiers::NONE, Key::Escape);
    again.enter("ans");
    assert_eq!(again.last(), s.last());
    again.enter("x^2");
    assert_eq!(again.last(), "2 km^2");
}

#[test]
fn a_damaged_file_is_not_fatal() {
    let mut storage = Memory::default();
    eframe::Storage::set_string(&mut storage, SAVED, "(entries: [oops".into());
    assert!(App::load(Some(&storage)).entries.is_empty());
    // As it was before the layout was kept.
    eframe::Storage::set_string(&mut storage, SAVED, r#"(entries: [(input: "1/2", result: Some(Ok("1/2")))])"#.into());
    let old = App::load(Some(&storage));
    assert!(old.entries.len() == 1 && old.entries[0].layout.is_none());
    Screen::reopened(old, &[]);
    let saved = Saved { values: "x\tnonsense(\t\t\ny\t2\t\t\n".into(), ..Saved::default() };
    let mut s = Screen::reopened(saved, &[]);
    assert_eq!(s.app.problem.as_deref(), Some("couldn't bring back x"));
    s.enter("y");
    assert_eq!((s.last(), &s.app.problem), ("2", &None));
}

#[test]
fn what_is_copied_can_be_typed_back() {
    let mut s = Screen::new(&["60 mph to km/h"]);
    let entry = |s: &Screen| s.app.entries[0].clone();
    assert_eq!(entry(&s).copy().as_deref(), Some("96 1752/3125 km/h"));
    assert_eq!(entry(&s).decimal, "96.56064 km/h");
    s.press(Modifiers::NONE, Key::Tab);
    assert_eq!((s.last(), entry(&s).copy().as_deref()), ("(301752/3125) km/h", Some("(301752/3125) km/h")));

    let mut s = Screen::new(&["1/3 + sqrt(2)"]);
    s.press(Modifiers::SHIFT, Key::Tab);
    assert_eq!(s.last(), "1.74754689570…");
    assert_eq!((entry(&s).copy().as_deref(), entry(&s).decimal.as_str()), (Some("1/3 + √2"), "1.74754689570"));

    // A repeating decimal is copied as something that can be read.
    let mut s = Screen::new(&["1/3"]);
    s.press(Modifiers::NONE, Key::Tab);
    assert_eq!((s.last(), entry(&s).copy().as_deref()), ("0.(3)", Some("1/3")));

    let s = Screen::new(&["2^10"]);
    assert_eq!((entry(&s).copy().as_deref(), entry(&s).decimal.as_str()), (Some("1024"), "1024"));
    let s = Screen::new(&["1/0"]);
    assert_eq!((entry(&s).copy(), entry(&s).decimal.as_str()), (None, ""));
}

#[test]
fn using_a_result_again() {
    let mut s = Screen::new(&["1/2 + sqrt(2)"]);
    let ctx = s.ctx.clone();
    let exact = s.app.entries[0].copy().unwrap();
    s.app.act(&ctx, Action::Insert(exact.clone()));
    s.settle();
    assert_eq!(s.app.editor.text, "1/2 + √2");
    s.press(Modifiers::NONE, Key::Escape);
    s.write("2 * ");
    s.app.act(&ctx, Action::Insert(exact));
    s.settle();
    assert_eq!(s.app.editor.text, "2 * (1/2 + √2)");
    s.press(Modifiers::NONE, Key::Enter);
    assert_eq!(s.last(), "1 + 2√2");
    s.app.act(&ctx, Action::Copy("7".into()));
    s.settle();
    assert_eq!(s.app.copied.as_ref().unwrap().0, "7");
}

#[test]
fn layouts_take_sensible_room() {
    let s = Screen::new(&[]);
    let measure = |text: &str| {
        let mut out = None;
        let input = RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), Vec2::splat(500.0))), ..Default::default() };
        let mut output = s.ctx.run_ui(input, |ui| out = Some(typeset::size(ui, &engine::Layout::read(text), 20.0)));
        output.textures_delta.clear();
        out.unwrap()
    };
    let one = measure("1");
    let (fraction, power, root) = (measure("1/2"), measure("1^2"), measure("√1"));
    assert!(fraction.top() < one.top() && fraction.bottom() > one.bottom() && fraction.width() < one.width() * 2.0);
    assert!(power.top() < one.top() && power.bottom() == one.bottom());
    assert!(root.top() < one.top() && root.width() > one.width());
    assert!(measure("(1/2)^2").height() > fraction.height());
    // Everything has a size, however odd.
    for text in ["", "≈ 0.5…", "root(1/2, 1/3)^(1/4)/|2/3|", "can't be worked out"] {
        assert!(measure(text).is_finite(), "{text}");
    }
}

#[test]
fn clearing() {
    let mut s = Screen::new(&["x = 2", "x + 1"]);
    s.app.clear(true);
    s.settle();
    assert!(s.app.entries.is_empty() && s.app.state.views.is_empty());
    s.enter("x");
    assert_eq!(s.last(), "2");
    s.app.clear(false);
    s.settle();
    s.enter("x");
    assert_eq!(s.last(), "unknown name 'x'");
}

#[test]
fn only_so_much_history_is_kept() {
    let entry = |i: usize| Entry { result: Some(Ok(i.to_string())), ..Entry::new(i.to_string()) };
    let saved = Saved { entries: (0..MAX_ENTRIES).map(entry).collect(), ..Saved::default() };
    let s = Screen::reopened(saved, &["1 + 1"]);
    assert_eq!((s.app.entries.len(), s.app.entries[0].input.as_str(), s.last()), (MAX_ENTRIES, "1", "2"));
}

#[test]
fn keys_change_the_answer() {
    let mut s = Screen::new(&["(1/3) km"]);
    s.press(Modifiers::SHIFT, Key::Tab);
    assert_eq!(s.last(), "0.333333333333… km");
    s.press(Modifiers::ALT, Key::U);
    assert_eq!(s.last(), "333.333333333… m");
    s.press(Modifiers::ALT | Modifiers::SHIFT, Key::U);
    assert_eq!(s.last(), "0.333333333333… km");
    s.press(Modifiers::NONE, Key::Tab);
    assert_eq!(s.last(), "(1/3) km");
    s.press(Modifiers::ALT, Key::M);
    assert_eq!(s.last(), "0.333333333333333333333333… km");
    assert_eq!(s.app.editor.text, "");
}

#[test]
fn earlier_calculations_come_back() {
    let mut s = Screen::new(&["1 + 1", "2 + 2"]);
    s.write("5");
    s.press(Modifiers::NONE, Key::ArrowUp);
    assert_eq!(s.app.editor.text, "2 + 2");
    s.press(Modifiers::NONE, Key::ArrowUp);
    s.press(Modifiers::NONE, Key::ArrowUp);
    assert_eq!(s.app.editor.text, "1 + 1");
    s.press(Modifiers::NONE, Key::ArrowDown);
    s.press(Modifiers::NONE, Key::ArrowDown);
    assert_eq!(s.app.editor.text, "5");
    s.write("0");
    assert_eq!(s.app.editor.text, "50");
}

#[test]
fn buttons_type_at_the_cursor() {
    let mut s = Screen::new(&[]);
    let ctx = s.ctx.clone();
    for text in ["sqrt(□)", "1", "6"] {
        s.app.editor.insert(&ctx, Insert::Text(text));
        s.settle();
    }
    assert_eq!(s.app.editor.text, "sqrt(16)");
    s.app.editor.delete(&ctx);
    s.settle();
    s.write("8");
    s.press(Modifiers::NONE, Key::Enter);
    assert_eq!((s.app.entries[0].input.as_str(), s.last()), ("sqrt(18)", "3√2"));
}

/// Clicks a key by what is written on it.
fn click(s: &mut Screen, label: &str) {
    click_with(s, label, PointerButton::Primary, Modifiers::NONE);
}

fn click_with(s: &mut Screen, label: &str, button: PointerButton, modifiers: Modifiers) {
    // Positions are as of the frame before, and an answer may have moved the keys since.
    s.frame(vec![]);
    let pos = s.ctx.read_response(keypad::key_id(label)).unwrap_or_else(|| panic!("no key {label}")).rect.center();
    let event = |pressed| Event::PointerButton { pos, button, pressed, modifiers };
    s.frame(vec![Event::ModifiersChanged(modifiers), Event::PointerMoved(pos), event(true)]);
    // It is held down for a few frames.
    s.frame(vec![]);
    s.frame(vec![]);
    s.frame(vec![event(false)]);
    s.frame(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    s.settle();
}

/// Clicks something in the menu that is open.
fn choose(s: &mut Screen, text: &str) {
    s.settle();
    let menu = s.app.menu.take().expect("a menu is open");
    let choices: Vec<_> = s.app.offer(&menu).unwrap().choices.into_iter().map(|c| c.text).collect();
    s.app.menu = Some(menu);
    assert!(choices.iter().any(|c| c == text), "{text} isn't one of {choices:?}");
    let area = s.ctx.memory(|m| m.area_rect(Id::unique("menu"))).expect("it is drawn");
    // The rows are all the same height, so try each until it is the right one.
    let row = choices.iter().position(|c| c == text).unwrap() as f32;
    let heading = 6.0 + 16.0 + 6.0;
    let pos = pos2(area.left() + 30.0, area.top() + heading + row * 28.0 + 11.0);
    let event = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    s.frame(vec![Event::PointerMoved(pos), event(true)]);
    s.frame(vec![event(false)]);
    s.settle();
    assert!(s.app.menu.is_none(), "{text} wasn't chosen");
}

fn wait_for_preview(s: &mut Screen) {
    let start = Instant::now();
    while s.app.preview().is_none() {
        assert!(start.elapsed().as_secs() < 20, "no preview");
        s.frame(vec![]);
    }
}

#[test]
fn choosing_from_menus() {
    let mut s = Screen::new(&["60 mph"]);
    // With nothing typed it is the answer that is converted.
    click(&mut s, "to");
    choose(&mut s, "m/s");
    assert_eq!(s.app.editor.text, "ans to m/s");
    s.press(Modifiers::NONE, Key::Escape);
    s.write("5 km + 1 mi");
    wait_for_preview(&mut s);
    click(&mut s, "to");
    choose(&mut s, "m");
    assert_eq!(s.app.editor.text, "5 km + 1 mi to m");
    wait_for_preview(&mut s);
    click(&mut s, "to");
    choose(&mut s, "ft");
    assert_eq!(s.app.editor.text, "5 km + 1 mi to ft");
    // Storing it, and using that.
    click_with(&mut s, "x", PointerButton::Secondary, Modifiers::NONE);
    choose(&mut s, "y");
    assert_eq!(s.app.entries[1].input, "y = 5 km + 1 mi to ft");
    ["2", "×", "x"].iter().for_each(|key| click(&mut s, key));
    choose(&mut s, "y");
    assert_eq!(s.app.editor.text, "2 * y");
    // Escape closes the menu and leaves the input, and so does the key it came from.
    click(&mut s, "x");
    assert!(s.app.menu.is_some());
    s.press(Modifiers::NONE, Key::Escape);
    assert!(s.app.menu.is_none());
    ["x", "x"].iter().for_each(|key| click(&mut s, key));
    assert!(s.app.menu.is_none());
    assert_eq!(s.app.editor.text, "2 * y");
    // A click elsewhere closes it too.
    ["x", "AC"].iter().for_each(|key| click(&mut s, key));
    assert!(s.app.menu.is_none());
}

#[test]
fn entering_units() {
    let mut s = Screen::new(&[]);
    // Finds the first one like what is typed.
    let unit = |s: &mut Screen, search: &str| {
        click(s, "unit");
        s.frame(vec![]);
        s.write(search);
        s.press(Modifiers::NONE, Key::Enter);
        s.settle();
        assert!(s.app.menu.is_none());
    };
    ["6", "0"].iter().for_each(|key| click(&mut s, key));
    unit(&mut s, "km");
    click(&mut s, "÷");
    unit(&mut s, "hour");
    assert_eq!(s.app.editor.text, "60 km/h");
    click(&mut s, "=");
    assert_eq!(s.last(), "60 km/h");
    ["1", "2"].iter().for_each(|key| click(&mut s, key));
    unit(&mut s, "ft");
    assert_eq!(s.app.editor.text, "12 ft");
    click(&mut s, "Del");
    assert_eq!(s.app.editor.text, "12");
    unit(&mut s, "pH");
    assert_eq!(s.app.editor.text, "12pH ");
    s.press(Modifiers::NONE, Key::Escape);
    // Clicking one that is listed.
    click(&mut s, "3");
    click(&mut s, "unit");
    s.settle();
    let area = s.ctx.memory(|m| m.area_rect(Id::unique("menu"))).expect("it is drawn");
    let pos = area.left_top() + Vec2::new(16.0, 66.0);
    let event = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    s.frame(vec![Event::PointerMoved(pos), event(true)]);
    s.frame(vec![event(false)]);
    s.settle();
    assert_eq!(s.app.editor.text, "3 m");
    let first = |search: &str| menu::find_units(search, false)[0].units[0].clone();
    for (search, want) in
        [("m", "m"), ("", "m"), ("inch", "in"), ("speed", "m/s"), ("KG", "kg"), ("celsius", "°C"), ("min", "min")]
    {
        assert_eq!(first(search), want, "{search}");
    }
    assert!(menu::find_units("nothing", false).is_empty());
    // Every one that is offered to divide by works, and only readings are left out.
    let all = |dividing| -> Vec<String> { menu::find_units("", dividing).into_iter().flat_map(|g| g.units).collect() };
    let divisors = all(true);
    let missing: Vec<_> = all(false).into_iter().filter(|u| !divisors.contains(u)).collect();
    assert_eq!(missing, ["°C", "°F", "dBm", "dBW", "dBV", "pH", "%"]);
    s.press(Modifiers::NONE, Key::Escape);
    for (button, modifiers, search, want) in [
        (PointerButton::Primary, Modifiers::NONE, "km", "90 km"),
        (PointerButton::Secondary, Modifiers::NONE, "h", "90 km/h"),
        (PointerButton::Primary, Modifiers::SHIFT, "m/s", "90 km/h/(m/s)"),
    ] {
        if s.app.editor.text.is_empty() {
            s.write("90");
        }
        click_with(&mut s, "unit", button, modifiers);
        s.frame(vec![]);
        s.write(search);
        s.press(Modifiers::NONE, Key::Enter);
        s.settle();
        assert_eq!(s.app.editor.text, want);
    }
    click(&mut s, "=");
    assert_eq!(s.last(), "90 km·s/(h·m)");
    // In either order.
    let per = (PointerButton::Secondary, "s");
    let times = (PointerButton::Primary, "m");
    for (typed, order, want) in
        [("", [per, times], "m/s"), ("", [times, per], "m/s"), ("1", [per, times], "1 m/s"), ("60", [per, times], "60 m/s")]
    {
        s.press(Modifiers::NONE, Key::Escape);
        typed.chars().for_each(|c| click(&mut s, &c.to_string()));
        for (button, search) in order {
            click_with(&mut s, "unit", button, Modifiers::NONE);
            s.frame(vec![]);
            s.write(search);
            s.press(Modifiers::NONE, Key::Enter);
            s.settle();
        }
        assert_eq!(s.app.editor.text, want);
        s.write(" + 1 m/s");
        s.press(Modifiers::NONE, Key::Enter);
        s.settle();
        assert_eq!(s.last(), if typed == "60" { "61 m/s" } else { "2 m/s" });
    }
}

#[test]
fn clicking_away_closes_menus() {
    let mut s = Screen::new(&["5 km"]);
    s.app.editor.text = "2 + 3".into();
    for kind in [menu::Kind::Unit, menu::Kind::Convert, menu::Kind::Recall] {
        s.app.menu = Some(Menu::new(&s.ctx, kind));
        s.settle();
        assert!(s.app.menu.is_some());
        s.frame(click_away());
        s.settle();
        assert!(s.app.menu.is_none(), "{kind:?}");
    }
    assert_eq!(s.app.editor.text, "2 + 3");
}

#[test]
fn menus_with_nothing_to_offer() {
    let mut s = Screen::new(&[]);
    let offer = |s: &Screen, kind| s.app.offer(&Menu::new(&s.ctx, kind)).unwrap();
    for kind in [menu::Kind::Convert, menu::Kind::Recall, menu::Kind::Store] {
        let offer = offer(&s, kind);
        assert!(offer.choices.is_empty() && !offer.otherwise.is_empty() && !offer.new_name, "{kind:?}");
    }
    s.write("5 km +");
    wait_for_preview(&mut s);
    assert!(offer(&s, menu::Kind::Convert).choices.is_empty());
    assert_eq!(offer(&s, menu::Kind::Store).title, "Store 5 km + as");
    s.press(Modifiers::NONE, Key::Escape);
    s.enter("x = 3");
    s.write("z = x^2");
    let store = offer(&s, menu::Kind::Store);
    assert_eq!(store.title, "Store x^2 as");
    assert_eq!(store.choices.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["x", "y", "z"]);
}

#[test]
fn filling_in_blanks() {
    let mut s = Screen::new(&["1/3"]);
    click(&mut s, "nCr");
    assert_eq!(s.app.editor.text, "nCr(□, □)");
    s.write("5");
    s.press(Modifiers::NONE, Key::Tab);
    s.write("2");
    assert_eq!(s.app.editor.text, "nCr(5, 2)");
    // With none left, Tab is for the answer again.
    s.press(Modifiers::NONE, Key::Tab);
    assert_eq!(s.last(), "0.(3)");
    s.press(Modifiers::NONE, Key::Escape);
    // One function in another, going around in both directions.
    ["gcd", "floor"].iter().for_each(|key| click(&mut s, key));
    assert_eq!(s.app.editor.text, "gcd(floor(□), □)");
    s.press(Modifiers::NONE, Key::Tab);
    s.press(Modifiers::NONE, Key::Tab);
    s.write("7.5");
    s.press(Modifiers::SHIFT, Key::Tab);
    s.write("1");
    assert_eq!(s.app.editor.text, "gcd(floor(7.5), 1)");
    s.press(Modifiers::NONE, Key::Backspace);
    assert_eq!(s.app.editor.text, "gcd(floor(7.5), )");
    s.press(Modifiers::NONE, Key::Escape);
    // Enter goes to what is missing.
    click(&mut s, "gcd");
    s.write("4");
    s.press(Modifiers::NONE, Key::Enter);
    assert_eq!((s.app.editor.text.as_str(), s.app.entries.len()), ("gcd(4, □)", 1));
    ["6", "="].iter().for_each(|key| click(&mut s, key));
    assert_eq!((s.app.entries[1].input.as_str(), s.last()), ("gcd(4, 6)", "2"));
    // Something that goes after it leaves it to be filled in.
    ["√x", "x^2"].iter().for_each(|key| click(&mut s, key));
    s.write("3");
    assert_eq!(s.app.editor.text, "sqrt(3²)");
    s.press(Modifiers::NONE, Key::Escape);
    ["2", "x^y", "3"].iter().for_each(|key| click(&mut s, key));
    assert_eq!(s.app.editor.text, "2^3");
    s.press(Modifiers::NONE, Key::Escape);
    // The arrow keys stop at them, and Backspace takes away all of an empty function.
    ["1", "+", "gcd"].iter().for_each(|key| click(&mut s, key));
    for _ in 0..6 {
        s.press(Modifiers::NONE, Key::ArrowRight);
    }
    for _ in 0..3 {
        s.press(Modifiers::NONE, Key::ArrowLeft);
    }
    s.press(Modifiers::SHIFT, Key::Tab);
    s.press(Modifiers::SHIFT, Key::Tab);
    click(&mut s, "Del");
    assert!(["1 + ", "1 + gcd(□, □)"].contains(&s.app.editor.text.as_str()), "{}", s.app.editor.text);
}

#[test]
fn typing_faster_than_it_draws() {
    let mut s = Screen::new(&[]);
    let press = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let text = |t: &str| Event::Text(t.into());
    s.frame(vec![
        text("x = "),
        text("78"),
        press(Key::Backspace),
        press(Key::Enter),
        text("x + 1"),
        press(Key::Enter),
        text("2"),
        text("3"),
    ]);
    (0..8).for_each(|_| s.frame(vec![]));
    s.settle();
    let entries: Vec<_> = s.app.entries.iter().map(|e| e.input.as_str()).collect();
    assert_eq!((entries, s.last(), s.app.editor.text.as_str()), (vec!["x = 7", "x + 1"], "8", "23"));
}

#[test]
fn functions_go_around_what_is_selected() {
    let mut s = Screen::new(&[]);
    s.write("1 + 2 / 3");
    for _ in 0..3 {
        s.press(Modifiers::SHIFT, Key::ArrowLeft);
    }
    click(&mut s, "floor");
    assert_eq!(s.app.editor.text, "1 + floor(2 / 3)");
    s.write(" + 1");
    assert_eq!(s.app.editor.text, "1 + floor(2 / 3) + 1");
    s.press(Modifiers::COMMAND, Key::A);
    click(&mut s, "x^2");
    assert_eq!(s.app.editor.text, "(1 + floor(2 / 3) + 1)²");
    s.press(Modifiers::COMMAND, Key::A);
    click(&mut s, "7");
    assert_eq!(s.app.editor.text, "7");
}

#[test]
fn clicking_keys() {
    for mode in [Mode::Simple, Mode::Advanced] {
        let mut s = Screen::reopened(Saved { mode, ..Saved::default() }, &[]);
        ["1", "2", "Del", "÷", "3", "="].iter().for_each(|key| click(&mut s, key));
        assert_eq!((s.app.entries[0].input.as_str(), s.last()), ("1/3", "1/3"));
        click(&mut s, "decimal");
        assert_eq!(s.last(), "0.333333333333…");
        click(&mut s, "decimal");
        assert_eq!(s.last(), "1/3");
        ["5", "÷", "2", "=", "decimal"].iter().for_each(|key| click(&mut s, key));
        assert_eq!(s.last(), "2 1/2");
        click(&mut s, "decimal");
        assert_eq!(s.last(), "2.5");
        ["7", "=", "decimal", "4", "AC"].iter().for_each(|key| click(&mut s, key));
        assert_eq!((s.last(), s.app.editor.text.as_str()), ("7", ""));
    }
    let mut s = Screen::new(&[]);
    let right = |s: &mut Screen, key| click_with(s, key, PointerButton::Secondary, Modifiers::NONE);
    let shift = |s: &mut Screen, key| click_with(s, key, PointerButton::Primary, Modifiers::SHIFT);
    right(&mut s, "sin");
    click(&mut s, "1");
    s.press(Modifiers::NONE, Key::ArrowRight);
    ["+", "sin", "0", "="].iter().for_each(|key| click(&mut s, key));
    assert_eq!((s.app.entries[0].input.as_str(), s.last()), ("asin(1) + sin(0)", "(π/2) rad"));
    shift(&mut s, "x");
    choose(&mut s, "x");
    ["2", "×", "x"].iter().for_each(|key| click(&mut s, key));
    choose(&mut s, "x");
    click(&mut s, "=");
    assert_eq!((s.app.entries[1].input.as_str(), s.last()), ("x = ans", "π rad"));
    shift(&mut s, "cos");
    assert_eq!(s.app.editor.text, "acos(□)");
    // Those with nothing above them do what they always do, or nothing.
    shift(&mut s, "7");
    right(&mut s, "8");
    assert_eq!(s.app.editor.text, "acos(7)");
}

#[test]
fn functions_are_one_item() {
    let mut s = Screen::new(&[]);
    for key in ["2", "×", "floor", "7", ".", "5"] {
        click(&mut s, key);
    }
    assert_eq!(s.app.editor.text, "2 * floor(7.5)");
    let cursor = |s: &Screen| {
        let range = TextEditState::load(&s.ctx, input_id()).unwrap().cursor.char_range().unwrap();
        (range.primary.index.0, range.secondary.index.0)
    };
    for at in [12, 11, 10, 4, 1, 0, 0] {
        s.press(Modifiers::NONE, Key::ArrowLeft);
        assert_eq!(cursor(&s), (at, at));
    }
    for at in [1, 4, 10, 11] {
        s.press(Modifiers::NONE, Key::ArrowRight);
        assert_eq!(cursor(&s), (at, at));
    }
    s.press(Modifiers::NONE, Key::ArrowLeft);
    s.press(Modifiers::SHIFT, Key::ArrowLeft);
    assert_eq!(cursor(&s), (4, 10));
    s.press(Modifiers::NONE, Key::ArrowRight);
    // The bracket at the other end goes as well.
    s.press(Modifiers::NONE, Key::Backspace);
    assert_eq!((s.app.editor.text.as_str(), cursor(&s)), ("2 * 7.5", (4, 4)));
    s.press(Modifiers::NONE, Key::Backspace);
    assert_eq!((s.app.editor.text.as_str(), cursor(&s)), ("27.5", (1, 1)));
    s.press(Modifiers::NONE, Key::Backspace);
    assert_eq!(s.app.editor.text, "7.5");
    // One that is only typed is the same, once it is finished.
    s.press(Modifiers::NONE, Key::Escape);
    s.write("flood");
    s.press(Modifiers::NONE, Key::Backspace);
    s.write("r(");
    assert_eq!(s.app.editor.text, "floor(");
    s.press(Modifiers::NONE, Key::Backspace);
    assert_eq!(s.app.editor.text, "");
    ["gcd", "Del"].iter().for_each(|key| click(&mut s, key));
    assert_eq!(s.app.editor.text, "");
    s.app.editor.insert(&s.ctx.clone(), Insert::Text("sin(□)"));
    s.press(Modifiers::NONE, Key::ArrowLeft);
    s.press(Modifiers::NONE, Key::Delete);
    assert_eq!(s.app.editor.text, "");
    ["π", "e", "2", "="].iter().for_each(|key| click(&mut s, key));
    assert_eq!((s.app.entries[0].input.as_str(), s.last()), ("π e 2", "2·e·π"));
}

#[test]
fn the_window_makes_room_for_the_reference_panel() {
    let mut s = Screen::new(&["1/3"]);
    let wait = |s: &mut Screen| (0..5).for_each(|_| s.frame(vec![]));
    let keys = |s: &Screen| ["sin", "="].map(|k| s.ctx.read_response(keypad::key_id(k)).unwrap().rect);
    wait(&mut s);
    let before = keys(&s);
    s.app.reference = true;
    // Nothing else moves at any point.
    for _ in 0..5 {
        s.frame(vec![]);
        assert_eq!(keys(&s), before);
    }
    assert!(s.app.panel.shown && s.size.x > 700.0, "{:?}", s.size);
    // It goes away in the simple mode, and comes back.
    s.app.mode = Mode::Simple;
    wait(&mut s);
    assert_eq!((s.app.panel.shown, s.size.x), (false, 520.0));
    s.app.mode = Mode::Advanced;
    wait(&mut s);
    assert_eq!((s.app.panel.shown, keys(&s)), (true, before));
    s.app.reference = false;
    wait(&mut s);
    assert_eq!((s.app.panel.shown, s.size.x, keys(&s)), (false, 520.0, before));
    // A window that fills the screen stays as it is, even if it doesn't when it is closed.
    s.maximized = true;
    s.app.reference = true;
    wait(&mut s);
    assert_eq!((s.app.panel.shown, s.size.x), (true, 520.0));
    s.maximized = false;
    s.app.reference = false;
    wait(&mut s);
    assert_eq!((s.app.panel.shown, s.size.x), (false, 520.0));
}

#[test]
fn every_function_has_a_key() {
    let typed = |mode| -> Vec<&str> {
        let text = |press| match press {
            Press::Type(Insert::Text(x) | Insert::After(x) | Insert::Raise(x) | Insert::Unit(x)) => Some(x),
            _ => None,
        };
        keypad::faces(mode).into_iter().filter_map(|(_, press)| text(press)).collect()
    };
    let keys = typed(Mode::Advanced);
    let has = |name: &str| keys.iter().any(|k| k.split('(').next().unwrap().trim() == name);
    for f in FUNCTIONS {
        assert!(has(f.name), "no key for {}", f.name);
    }
    for c in CONSTANTS {
        assert!(has(c.name) || c.aliases.iter().any(|a| has(a)), "no key for {}", c.name);
    }
    assert!(typed(Mode::Simple).iter().all(|k| !k.contains(char::is_alphabetic)));
    // Everything in the simple mode is in the other one too.
    assert!(typed(Mode::Simple).iter().all(|k| keys.contains(k)));
}

#[test]
fn modes_change_only_what_is_shown() {
    let texts = ["x = 60 mph", "x * 30 min to km", "sin(pi/7)^2", "1/0", "20% * 5"];
    let run = |mode| {
        let mut s = Screen::reopened(Saved { mode, ..Saved::default() }, &texts);
        s.press(Modifiers::ALT, Key::U);
        s.press(Modifiers::NONE, Key::Tab);
        s.enter("ans + 1");
        let results: Vec<_> = s.app.entries.iter().map(|e| (e.result.clone(), e.exact.clone(), e.decimal.clone())).collect();
        (results, s.app.values.clone())
    };
    assert_eq!(run(Mode::Simple), run(Mode::Advanced));
    // Changing it keeps everything, including what is half typed.
    let mut s = Screen::new(&["1/3"]);
    s.app.reference = true;
    s.write("2 +");
    for mode in [Mode::Simple, Mode::Advanced] {
        s.app.mode = mode;
        // Right from the first frame, which is the one that the second can tell us about.
        s.frame(vec![]);
        s.frame(vec![]);
        assert_eq!((s.app.editor.text.as_str(), s.last(), s.app.reference), ("2 +", "1/3", true));
        // The keys are at the bottom, whichever were there before.
        let enter = s.ctx.read_response(keypad::key_id("=")).unwrap().rect;
        assert!((700.0..720.0).contains(&enter.bottom()), "{mode:?}: {enter:?}");
        assert!(s.ctx.read_response(keypad::key_id("AC")).unwrap().rect.top() > 200.0);
    }
}

#[test]
fn a_preview_changes_nothing() {
    let mut s = Screen::new(&["x = 2"]);
    s.write("x = 5");
    let start = Instant::now();
    while s.app.preview().is_none() {
        assert!(start.elapsed().as_secs() < 20, "no preview");
        s.frame(vec![]);
    }
    assert_eq!(s.app.preview().unwrap().result.as_ref().unwrap().text, "5");
    s.press(Modifiers::NONE, Key::Escape);
    s.enter("x");
    assert_eq!(s.last(), "2");
}

#[test]
fn a_unit_that_does_not_fit_is_explained() {
    let mut s = Screen::new(&["0 W"]);
    let unit = s.app.state.units.iter().position(|u| u == "dBm").unwrap();
    s.app.send(Request::Unit(unit));
    s.settle();
    assert_eq!(s.last(), "0 W");
    assert_eq!(s.app.problem.as_deref(), Some("only something above zero can be converted to dBm"));
}

#[test]
fn the_reference_panel_can_be_searched() {
    let mut s = Screen::new(&["pi"]);
    s.app.reference = true;
    for search in ["", "root", "celsius", "nothing like this"] {
        s.app.search = search.into();
        s.settle();
    }
}

/// Anything missing would be drawn as an empty box.
#[test]
fn the_fonts_have_every_symbol() {
    let s = Screen::new(&[]);
    let mut text = "□√∛∜πφτ·×÷−≈…⁰¹²³⁴⁵⁶⁷⁸⁹⁻".to_string();
    UNITS.iter().for_each(|u| text += u.symbol);
    engine::units::PREFIXES.iter().for_each(|p| text += p.symbol);
    keypad::faces(Mode::Advanced).iter().for_each(|k| text += k.0);
    for font in [FontId::monospace(14.0), FontId::proportional(14.0)] {
        let missing: String = text.chars().filter(|c| !s.ctx.fonts_mut(|f| f.has_glyph(&font, *c))).collect();
        assert_eq!(missing, "", "{font:?}");
    }
}

#[test]
fn stopping_a_slow_calculation() {
    let mut s = Screen::new(&["x = 2"]);
    // Without drawing in between, so that even a quick answer can't be received first.
    s.app.enter("sqrt(2)".into());
    s.app.worker.stop();
    s.settle();
    assert_eq!((s.last(), s.app.values.lines().count()), ("stopped", 2));
    s.enter("x + 1");
    assert_eq!(s.last(), "3");
    // Everything that is waiting goes as well when it is cleared.
    s.app.enter("sqrt(2)".into());
    s.app.enter("sqrt(3)".into());
    s.app.clear(true);
    s.settle();
    assert!(s.app.entries.is_empty());
    s.enter("x");
    assert_eq!(s.last(), "2");
}

#[test]
fn going_back_starts_from_the_latest() {
    let mut s = Screen::new(&["1", "2", "3"]);
    s.press(Modifiers::NONE, Key::ArrowUp);
    s.press(Modifiers::NONE, Key::ArrowUp);
    assert_eq!(s.app.editor.text, "2");
    for key in [Key::Escape, Key::ArrowUp] {
        s.press(Modifiers::NONE, key);
    }
    assert_eq!(s.app.editor.text, "3");
    let ctx = s.ctx.clone();
    s.app.act(&ctx, Action::Edit("1".into()));
    s.settle();
    s.press(Modifiers::NONE, Key::ArrowUp);
    assert_eq!(s.app.editor.text, "3");
    s.press(Modifiers::NONE, Key::ArrowDown);
    assert_eq!(s.app.editor.text, "1");
}

#[test]
fn a_whole_number_is_its_own_decimal() {
    let mut s = Screen::new(&["12"]);
    click(&mut s, "decimal");
    assert_eq!(s.last(), "12");
}

#[test]
fn nothing_is_said_twice() {
    let same = |typed: &str, result: &str| history::is_same(typed, result, Some(&engine::Layout::read(result)));
    for (typed, result) in [("5", "5"), (" 60mph", "60 mph"), ("sqrt(2)", "√2"), ("1/3", "1/3"), ("pi", "π")] {
        assert!(same(typed, result), "{typed}");
    }
    for (typed, result) in [("2 + 3", "5"), ("sqrt(8)", "2√2"), ("0.50", "0.5")] {
        assert!(!same(typed, result), "{typed}");
    }
}

#[test]
fn the_history_does_not_move_while_typing() {
    let mut s = Screen::new(&["1/3"]);
    let mut tops = vec![];
    for text in ["2", " + 3", "/7", " * 9"] {
        s.write(text);
        wait_for_preview(&mut s);
        s.settle();
        tops.push(s.app.heights.y);
    }
    assert!(tops.iter().all(|h| *h == tops[0]), "{tops:?}");
    // Something too long to go beside what it comes to makes room for it, and keeps that.
    s.write(" + 123456789 * 987654321 + 12345");
    wait_for_preview(&mut s);
    s.settle();
    let more = s.app.heights.y;
    assert!(more > tops[0] && more < tops[0] + 40.0, "{more} {tops:?}");
    s.write(" + ");
    wait_for_preview(&mut s);
    s.settle();
    assert_eq!(s.app.heights.y, more);
    s.press(Modifiers::NONE, Key::Enter);
    s.press(Modifiers::NONE, Key::Escape);
    assert_eq!(s.app.heights.y, tops[0]);
}

#[test]
fn an_old_preview_is_not_shown() {
    let mut s = Screen::new(&[]);
    s.write("1 + 1");
    wait_for_preview(&mut s);
    s.frame(vec![Event::Text("0".into())]);
    assert!(s.app.preview().is_none_or(|p| p.text == "1 + 10"));
}

#[test]
fn menus_know_of_the_answer_from_before() {
    let mut s = Screen::new(&["60 mph"]);
    let mut storage = Memory::default();
    s.app.save_over(&mut storage, None);
    let mut again = Screen::reopened(App::load(Some(&storage)), &[]);
    click(&mut again, "to");
    choose(&mut again, "km/h");
    assert_eq!(again.app.editor.text, "ans to km/h");
    again.press(Modifiers::NONE, Key::Escape);
    click_with(&mut again, "x", PointerButton::Secondary, Modifiers::NONE);
    choose(&mut again, "x");
    assert_eq!((again.app.entries[1].input.as_str(), again.last()), ("x = ans", "60 mph"));
}

#[test]
fn storing_what_was_given_a_taken_name() {
    let mut s = Screen::new(&[]);
    s.write("m = 3");
    click_with(&mut s, "x", PointerButton::Secondary, Modifiers::NONE);
    choose(&mut s, "x");
    assert_eq!((s.app.entries[0].input.as_str(), s.last()), ("x = 3", "3"));
}

#[test]
fn escape_closes_other_menus_first() {
    let mut s = Screen::new(&[]);
    s.write("2 + 3");
    Popup::open_id(&s.ctx, Id::unique("another"));
    s.press(Modifiers::NONE, Key::Escape);
    assert_eq!((s.app.editor.text.as_str(), Popup::is_any_open(&s.ctx)), ("2 + 3", false));
    s.press(Modifiers::NONE, Key::Escape);
    assert_eq!(s.app.editor.text, "");
}

/// It can't use the constants, so it has to be kept the same by hand.
#[test]
fn the_page_looks_like_the_window() {
    let page = include_str!("../../index.html");
    let hex = |c: egui::Color32| format!("{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
    for color in [theme::CASE, theme::EDGE, theme::GOLD, theme::ICON] {
        assert!(page.contains(&hex(color)), "no {}", hex(color));
    }
    assert!(page.contains(&format!("--width: {}px;", WINDOW[0])));
}
