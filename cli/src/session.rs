//! What the prompt remembers between lines, kept apart from the terminal so it can be tested.

use engine::{Answer, Error, Vars, View};

const MAX_DIGITS: usize = 1000;
const SIMPLEST: &str = "simplest";
const DECIMAL: &str = "decimal";

pub struct Session {
    vars: Vars,
    digits: usize,
    /// Digits shown for the current answer, which Alt+M can raise.
    shown: usize,
    answer: Option<Answer>,
    views: Vec<View>,
    current: usize,
    /// The label of the form last chosen. Not every unit has every form, so this can differ
    /// from the one shown.
    wanted: &'static str,
    /// Which of the answer's units is shown.
    unit: usize,
    message: Option<String>,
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
            message: None,
        }
    }

    pub fn enter(&mut self, line: &str) -> Result<&[View], Error> {
        self.message = None;
        let result = self.calculate(line);
        if let Err(e) = &result {
            // Clear the old result, so Tab can't show an answer to a different question.
            self.answer = None;
            self.views.clear();
            self.message = Some(format!("error: {e}"));
        }
        result.map(|()| self.views.as_slice())
    }

    fn calculate(&mut self, line: &str) -> Result<(), Error> {
        let (name, text) = match engine::assignment(line) {
            Some(split) => split.map(|(name, text)| (Some(name), text))?,
            None => (None, line),
        };
        let answer = engine::evaluate(text, &self.vars)?;
        if let Some(name) = name {
            self.vars.insert(name.into(), answer.quantity(0)?);
        }
        self.vars.insert("ans".into(), answer.quantity(0)?);
        self.shown = self.digits;
        self.views = answer.views(self.shown);
        self.answer = Some(answer);
        self.current = 0;
        self.wanted = SIMPLEST;
        self.unit = 0;
        Ok(())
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

    /// Changes the unit but keeps to the same kind of form, if there is one.
    fn step_unit(&mut self, by: usize) {
        let Some(answer) = &self.answer else { return };
        let count = answer.units().len();
        // Skip any unit that this can't be shown in.
        let found = (1..=count).find_map(|k| {
            let unit = (self.unit + k * by) % count;
            Some((unit, answer.views_in(unit, self.shown).ok()?, answer.quantity(unit).ok()?))
        });
        let Some((unit, views, value)) = found else { return };
        // With no decimal of its own, the simplest form is a whole number, so it is one.
        self.current = views.iter().position(|v| v.label == self.wanted).unwrap_or(0);
        (self.unit, self.views) = (unit, views);
        // Carry on from what is on screen.
        self.vars.insert("ans".into(), value);
    }

    pub fn next(&mut self) {
        self.step(1);
    }

    pub fn previous(&mut self) {
        self.step(self.views.len().saturating_sub(1));
    }

    fn step(&mut self, by: usize) {
        if !self.views.is_empty() {
            self.current = (self.current + by) % self.views.len();
            self.wanted = self.views[self.current].label;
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

    pub fn show(&mut self, message: &str) {
        self.message = Some(message.into());
    }

    /// The text above the input line.
    pub fn status(&self) -> Option<String> {
        if self.message.is_some() {
            return self.message.clone();
        }
        let view = self.views.get(self.current)?;
        let form = format!("{} {}/{}", view.label, self.current + 1, self.views.len());
        let units = self.answer.as_ref().map_or(1, |a| a.units().len());
        let unit = if units > 1 { format!(", unit {}/{units}", self.unit + 1) } else { String::new() };
        Some(format!("= {}   [{form}{unit}]", view.text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(s: &mut Session, n: usize) -> Vec<String> {
        (0..n)
            .map(|_| {
                let status = s.status().unwrap();
                s.next();
                status
            })
            .collect()
    }

    #[test]
    fn tab_cycles_and_wraps() {
        let mut s = Session::new(12);
        let n = s.enter("sqrt(8) + 1/2").unwrap().len();
        let first_round = labels(&mut s, n);
        assert!(first_round[0].starts_with("= 1/2 + 2√2 "));
        assert!(first_round[n - 1].starts_with("= 3.32842712474… "));
        assert_eq!(first_round, labels(&mut s, n));
        s.previous();
        assert_eq!(s.status().unwrap(), first_round[n - 1]);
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
        assert_eq!(s.status().unwrap(), "error: division by zero");
        assert_eq!(s.enter("ans * 3").unwrap()[0].text, "1");
    }

    #[test]
    fn more_digits_keeps_growing() {
        let mut s = Session::new(12);
        s.enter("pi").unwrap();
        s.more_digits();
        assert!(s.status().unwrap().starts_with("= 3.14159265358979323846264… "));
        s.more_digits();
        assert!(s.status().unwrap().starts_with("= 3.14159265358979323846264338327950288419716939937… "));
    }
    #[test]
    fn units_and_forms_cycle_separately() {
        let mut s = Session::new(12);

        s.enter("(1/3) km").unwrap();
        assert!(s.status().unwrap().starts_with("= (1/3) km   [simplest 1/"));
        s.previous();
        assert!(s.status().unwrap().starts_with("= 0.333333333333… km   [decimal "));
        s.next_unit();
        assert!(s.status().unwrap().starts_with("= 333.333333333… m   [decimal "), "{:?}", s.status());
        s.previous_unit();
        assert!(s.status().unwrap().starts_with("= 0.333333333333… km "));
        let first = s.status();
        let count = s.answer.as_ref().unwrap().units().len();
        for _ in 0..count {
            s.next_unit();
        }
        assert_eq!(s.status(), first);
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
        assert_eq!(s.status().unwrap(), "= 5   [simplest 1/1]");
        assert!(s.enter("m = 3").is_err());
    }
    #[test]
    fn a_decimal_can_always_be_seen() {
        let mut s = Session::new(12);
        s.enter("1500 m to km").unwrap();
        s.previous();
        assert!(s.status().unwrap().starts_with("= 1.5 km "));
        let count = s.answer.as_ref().unwrap().units().len();
        for _ in 0..count {
            // Whole numbers of metres come between fractions of miles and kilometres.
            s.next_unit();
            assert!(!s.views[s.current].number.contains('/'), "{:?}", s.status());
        }
        assert!(s.status().unwrap().starts_with("= 1.5 km "));
        assert!(s.other_units().iter().all(|line| !line.contains('(') || line.contains(" = ")));
        assert!(s.other_units().contains(&"1500 m".into()));
    }
}
