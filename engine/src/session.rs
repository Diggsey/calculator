//! What a frontend remembers between calculations: stored values, the last answer, and which
//! of its forms and units is shown.

use crate::{Answer, Error, Quantity, Vars, View};

const MAX_DIGITS: usize = 1000;
const ANSWER: &str = "ans";
const SIMPLEST: &str = "simplest";
const DECIMAL: &str = "decimal";

#[derive(Clone, Debug)]
pub struct Session {
    vars: Vars,
    digits: usize,
    /// Digits shown for the current answer, which `more_digits` can raise.
    shown: usize,
    answer: Option<Answer>,
    views: Vec<View>,
    current: usize,
    /// The label of the form last chosen. Not every unit has every form, so this can differ
    /// from the one shown.
    wanted: &'static str,
    /// Which of the answer's units is shown.
    unit: usize,
}

impl Session {
    pub fn new(digits: usize) -> Session {
        Session {
            vars: Vars::new(),
            digits: digits.clamp(1, MAX_DIGITS),
            shown: digits,
            answer: None,
            views: vec![],
            current: 0,
            wanted: SIMPLEST,
            unit: 0,
        }
    }

    /// The stored values, including `ans`, as text for `restore`.
    pub fn save(&self) -> String {
        let line = |(name, value): (&String, &Quantity)| {
            // One that can't be written down is left out rather than saved wrongly.
            Some(format!("{name}\t{}\n", value.saved().ok()?.join("\t")))
        };
        self.vars.iter().filter_map(line).collect()
    }

    /// The names of the stored values, apart from `ans`.
    pub fn names(&self) -> Vec<&str> {
        self.vars.keys().map(String::as_str).filter(|name| *name != ANSWER).collect()
    }

    /// The simplest form of a stored value.
    pub fn value(&self, name: &str) -> Option<String> {
        self.vars.contains_key(name).then(|| crate::evaluate(name, &self.vars).ok())?.map(|a| a.simplest())
    }

    /// Brings back values that were saved. Returns the names of any that couldn't be.
    pub fn restore(&mut self, saved: &str) -> Vec<String> {
        let mut lost = vec![];
        for line in saved.lines() {
            let mut parts = line.split('\t');
            let name = parts.next().unwrap_or_default();
            let rest: Vec<&str> = parts.collect();
            // A later version may have taken the name for something else.
            let free = name == ANSWER || crate::reserved(name).is_none();
            let value = <[&str; 3]>::try_from(rest).ok().filter(|_| free).and_then(|x| Quantity::restored(x).ok());
            match value {
                Some(value) => drop(self.vars.insert(name.into(), value)),
                None => lost.push(name.into()),
            }
        }
        lost
    }

    /// Works out a line, which may store the result as in `x = 3/4`.
    pub fn enter(&mut self, line: &str) -> Result<&[View], Error> {
        let result = self.calculate(line);
        if result.is_err() {
            // Clear the old result, so this can't show an answer to a different question.
            self.answer = None;
            self.views.clear();
        }
        result.map(|()| self.views.as_slice())
    }

    fn calculate(&mut self, line: &str) -> Result<(), Error> {
        let (name, text) = match crate::assignment(line) {
            Some(split) => split.map(|(name, text)| (Some(name), text))?,
            None => (None, line),
        };
        let answer = crate::evaluate(text, &self.vars)?;
        if let Some(name) = name {
            self.vars.insert(name.into(), answer.quantity(0)?);
        }
        self.vars.insert(ANSWER.into(), answer.quantity(0)?);
        self.shown = self.digits;
        self.views = answer.views(self.shown);
        self.answer = Some(answer);
        self.current = 0;
        self.wanted = SIMPLEST;
        self.unit = 0;
        Ok(())
    }

    /// Every form of the answer in the unit shown. Empty if there is no answer.
    pub fn views(&self) -> &[View] {
        &self.views
    }

    /// The position in `views` of the form shown.
    pub fn form(&self) -> usize {
        self.current
    }

    pub fn shown(&self) -> Option<&View> {
        self.views.get(self.current)
    }

    /// The units the answer might be shown in.
    pub fn units(&self) -> Vec<String> {
        self.answer.iter().flat_map(|a| a.units().map(ToString::to_string)).collect()
    }

    /// The position in `units` of the one shown.
    pub fn unit(&self) -> usize {
        self.unit
    }

    /// The answer in each unit other than the one shown: its simplest form, and its decimal
    /// if that is different.
    pub fn other_units(&self) -> Vec<String> {
        let Some(answer) = &self.answer else { return vec![] };
        let others = (0..answer.units().len()).filter(|i| *i != self.unit);
        let line = |i| {
            let views = answer.views_in(i, self.shown).ok()?;
            let decimal = views.iter().find(|v| v.label == DECIMAL);
            Some(decimal.map_or(views[0].text.clone(), |d| format!("{} = {}", views[0].text, d.text)))
        };
        others.filter_map(line).collect()
    }

    pub fn next_unit(&mut self) {
        self.step_unit(1);
    }

    pub fn previous_unit(&mut self) {
        let count = self.answer.as_ref().map_or(1, |a| a.units().len());
        self.step_unit(count - 1);
    }

    fn step_unit(&mut self, by: usize) {
        let Some(answer) = &self.answer else { return };
        let count = answer.units().len();
        // Skip any unit that this can't be shown in.
        let start = self.unit;
        let _ = (1..=count).find(|k| self.select_unit((start + k * by) % count).is_ok());
    }

    /// Shows a unit by its position in `units`, keeping to the same kind of form. Fails if
    /// the answer can't be shown in it, as 0 W can't be in dBm.
    pub fn select_unit(&mut self, unit: usize) -> Result<(), Error> {
        let Some(answer) = self.answer.as_ref().filter(|a| unit < a.units().len()) else { return Ok(()) };
        let (views, value) = (answer.views_in(unit, self.shown)?, answer.quantity(unit)?);
        // With no decimal of its own, the simplest form is a whole number or a short decimal.
        self.current = views.iter().position(|v| v.label == self.wanted).unwrap_or(0);
        (self.unit, self.views) = (unit, views);
        // Carry on from what is on screen.
        self.vars.insert(ANSWER.into(), value);
        Ok(())
    }

    /// Shows a form by its position in `views`.
    pub fn select_form(&mut self, form: usize) {
        if let Some(view) = self.views.get(form) {
            (self.current, self.wanted) = (form, view.label);
        }
    }

    pub fn next(&mut self) {
        self.step(1);
    }

    pub fn previous(&mut self) {
        self.step(self.views.len().saturating_sub(1));
    }

    fn step(&mut self, by: usize) {
        if !self.views.is_empty() {
            self.select_form((self.current + by) % self.views.len());
        }
    }

    /// Doubles the decimal digits of the current answer and shows them.
    pub fn more_digits(&mut self) {
        let Some(answer) = &self.answer else { return };
        self.shown = (self.shown * 2).min(MAX_DIGITS);
        let Ok(views) = answer.views_in(self.unit, self.shown) else { return };
        self.views = views;
        self.current = self.views.iter().position(|v| v.label == DECIMAL).unwrap_or(0);
        self.wanted = DECIMAL;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is shown, its label, and its position.
    fn status(s: &Session) -> Option<String> {
        let view = s.shown()?;
        Some(format!("{} [{} {}/{}]", view.text, view.label, s.form() + 1, s.views().len()))
    }

    fn labels(s: &mut Session, n: usize) -> Vec<String> {
        (0..n)
            .map(|_| {
                let shown = status(s).unwrap();
                s.next();
                shown
            })
            .collect()
    }

    #[test]
    fn tab_cycles_and_wraps() {
        let mut s = Session::new(12);
        let n = s.enter("sqrt(8) + 1/2").unwrap().len();
        let first_round = labels(&mut s, n);
        assert!(first_round[0].starts_with("1/2 + 2√2 "));
        assert!(first_round[n - 1].starts_with("3.32842712474… "));
        assert_eq!(first_round, labels(&mut s, n));
        s.previous();
        assert_eq!(status(&s).unwrap(), first_round[n - 1]);
    }

    #[test]
    fn variables_and_ans_stay_exact() {
        let mut s = Session::new(12);
        s.enter("x = sqrt(2)").unwrap();
        assert_eq!(s.enter("x^2").unwrap()[0].text, "2");
        assert_eq!(s.enter("ans / 3").unwrap()[0].text, "2/3");
        assert_eq!(s.enter("ans * 3").unwrap()[0].text, "2");
        assert!(s.enter("pi = 3").is_err());
    }

    #[test]
    fn an_error_replaces_the_old_answer() {
        let mut s = Session::new(12);
        s.enter("1/3").unwrap();
        assert!(s.enter("1/0").is_err());
        s.next();
        s.more_digits();
        assert_eq!(status(&s), None);
        assert_eq!(s.enter("ans * 3").unwrap()[0].text, "1");
    }

    #[test]
    fn more_digits_keeps_growing() {
        let mut s = Session::new(12);
        s.enter("pi").unwrap();
        s.more_digits();
        assert!(status(&s).unwrap().starts_with("3.14159265358979323846264… "));
        s.more_digits();
        assert!(status(&s).unwrap().starts_with("3.14159265358979323846264338327950288419716939937… "));
    }
    #[test]
    fn units_and_forms_cycle_separately() {
        let mut s = Session::new(12);

        s.enter("(1/3) km").unwrap();
        assert!(status(&s).unwrap().starts_with("(1/3) km [simplest 1/"));
        s.previous();
        assert!(status(&s).unwrap().starts_with("0.333333333333… km [decimal "));
        s.next_unit();
        assert!(status(&s).unwrap().starts_with("333.333333333… m [decimal "), "{:?}", status(&s));
        s.previous_unit();
        assert!(status(&s).unwrap().starts_with("0.333333333333… km "));
        let first = status(&s);
        let count = s.answer.as_ref().unwrap().units().len();
        for _ in 0..count {
            s.next_unit();
        }
        assert_eq!(status(&s), first);
    }

    #[test]
    fn ans_is_what_is_shown() {
        let mut s = Session::new(12);
        s.enter("2 km").unwrap();
        s.next_unit();
        assert_eq!(s.views[0].text, "2000 m");
        assert_eq!(s.enter("ans * 2").unwrap()[0].text, "4000 m");
        s.enter("5").unwrap();
        s.next_unit();
        assert_eq!(status(&s).unwrap(), "5 [simplest 1/1]");
        assert!(s.enter("m = 3").is_err());
    }
    #[test]
    fn a_decimal_can_always_be_seen() {
        let mut s = Session::new(12);
        s.enter("1500 m to mi").unwrap();
        s.previous();
        let first = status(&s);
        assert!(first.as_ref().unwrap().contains("… mi [decimal "), "{first:?}");
        let count = s.answer.as_ref().unwrap().units().len();
        for _ in 0..count {
            // Whole numbers of metres come between fractions of miles and kilometres.
            s.next_unit();
            assert!(!s.views[s.current].number.contains('/'), "{:?}", status(&s));
        }
        assert_eq!(status(&s), first);
        assert!(s.other_units().contains(&"1.5 km".into()));
        assert!(s.other_units().iter().all(|line| !line.contains('(') || line.contains(" = ")));
        assert!(s.other_units().contains(&"1500 m".into()));
    }
    #[test]
    fn stored_values_can_be_saved() {
        let values = [
            "3/4", "sqrt(2 + sqrt(3)) + pi^e", "-7/3 + ln(5)", "2^400 / 3", "1e-900", "root(5, 7) sin(1)", "cosh(sqrt(2))",
            "5 km", "60 mph to km/h", "3 J/(kg K)", "sqrt(5 m)", "7 /s", "5 /s + 3 Hz", "4 Hz", "4 Bq", "2 Gy",
            "20%", "1/3 to %", "asin(1/3)", "acos(1/3)^2", "asin(1/3) / (1 s)", "asin(1/3) / (1 s) to Hz", "30°", "5 N m",
            "asin(1/3) / (1 s) to Hz to /s", "2 m * 3 rad", "-40 °F", "(1/3) °C", "5 Δ°C", "2 W to dBm", "3 dB/km",
            "20 dB to amplitude_ratio", "7 semitone", "pH 7.4", "59 mV/ΔpH", "1 GiB", "atan(2) m",
        ];
        for text in values {
            let mut s = Session::new(12);
            s.enter(&format!("x = {text}")).unwrap_or_else(|e| panic!("{text}: {e}"));
            let mut again = Session::new(12);
            assert_eq!(again.restore(&s.save()), [""; 0], "{text}: {}", s.save());
            assert_eq!(again.save(), s.save(), "{text}");
            for name in ["x", "ans"] {
                assert_eq!(again.enter(name).unwrap(), s.enter(name).unwrap(), "{text}");
                assert_eq!(again.units(), s.units(), "{text}");
            }
            // The two are of the same kind as well as the same size.
            s.vars.insert("y".into(), again.vars["x"].clone());
            assert!(s.enter("max(x, y)").is_ok(), "{text}");
        }
    }

    #[test]
    fn what_cannot_be_restored_is_named() {
        let mut s = Session::new(12);
        let lost = s.restore("x\t1/0\t\t\ny\t2\tkm\t\nm\t3\t\t\nz\t1\tnonsense\t\nw\n");
        assert_eq!(lost, ["x", "m", "z", "w"].map(String::from));
        assert_eq!(s.enter("y").unwrap()[0].text, "2 km");
        assert_eq!(Session::new(12).restore(""), [""; 0]);
    }
}
