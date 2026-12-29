//! Random expressions, checked against a separate floating-point calculation.

use engine::{Error, Vars, evaluate};

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// Checks that a difference that is zero alone is also seen to be zero as a divisor.
/// Returns whether it was zero.
fn check_divisor(difference: &str) -> bool {
    let zero = evaluate(difference, &Vars::new()).is_ok_and(|a| a.simplest() == "0");
    if zero {
        let inverse = evaluate(&format!("1/({difference})"), &Vars::new());
        assert_eq!(inverse.err(), Some(Error::DivisionByZero), "1/({difference})");
    }
    zero
}

fn divisors(seed: u64) {
    let mut r = Rng(seed);
    let mut zeros = 0;
    for _ in 0..60 {
        let (a, _) = build(&mut r, 2);
        let (b, _) = build(&mut r, 1);
        // Each is zero whenever both parts are positive.
        zeros += check_divisor(&format!("ln({a}) + ln({b}) - ln(({a}) * ({b}))")) as u32;
        zeros += check_divisor(&format!("ln(({a})^2 + 2({a})({b}) + ({b})^2) - 2ln({a} + {b})")) as u32;
        zeros += check_divisor(&format!("sqrt({a}) sqrt({b}) - sqrt(({a}) * ({b}))")) as u32;
    }
    println!("seed {seed}: {zeros} of 180 were zero");
    assert!(zeros >= 124, "only {zeros} of 180 were zero");
}

fn square_divisors(seed: u64) {
    let mut r = Rng(seed);
    let mut zeros = 0;
    for _ in 0..15 {
        let (a, _) = build(&mut r, 1);
        let (b, _) = build(&mut r, 1);
        let square = format!("(({a})^2 + 2({a})({b}) + ({b})^2)");
        zeros += check_divisor(&format!("sqrt({square}) - abs({a} + {b})")) as u32;
        zeros += check_divisor(&format!("sqrt({square} (pi + 1)) - abs({a} + {b}) sqrt(pi + 1)")) as u32;
        zeros += check_divisor(&format!("sin(ln({square})) - sin(2ln(abs({a} + {b})))")) as u32;
    }
    println!("seed {seed}: {zeros} of 45 were zero");
    assert!(zeros >= 44, "only {zeros} of 45 were zero");
}

#[test]
fn divisors_1() {
    divisors(0x9E37_79B9_7F4A_7C15);
}
#[test]
fn square_divisors_1() {
    square_divisors(0x9E37_79B9_7F4A_7C15);
}
#[test]
fn square_divisors_2() {
    square_divisors(0xD1B5_4A32_D192_ED03);
}
#[test]
fn square_divisors_3() {
    square_divisors(0x2545_F491_4F6C_DD1D);
}
#[test]
fn square_divisors_4() {
    square_divisors(0x1234_5678_9ABC_DEF1);
}
#[test]
fn divisors_2() {
    divisors(0xD1B5_4A32_D192_ED03);
}

/// Returns the text of an expression and its approximate value.
fn build(r: &mut Rng, depth: u32) -> (String, f64) {
    if depth == 0 || r.below(5) == 0 {
        return match r.below(8) {
            0 => ("pi".into(), std::f64::consts::PI),
            1 => ("e".into(), std::f64::consts::E),
            2 | 3 => {
                let n = r.below(12) + 1;
                (format!("sqrt({n})"), (n as f64).sqrt())
            }
            _ => {
                let n = r.below(12) + 1;
                (n.to_string(), n as f64)
            }
        };
    }
    let (a, x) = build(r, depth - 1);
    match r.below(13) {
        0 | 1 => {
            let (b, y) = build(r, depth - 1);
            (format!("({a} + {b})"), x + y)
        }
        2 | 3 => {
            let (b, y) = build(r, depth - 1);
            (format!("({a} - {b})"), x - y)
        }
        4 | 5 => {
            let (b, y) = build(r, depth - 1);
            (format!("({a} * {b})"), x * y)
        }
        6 | 7 => {
            let (b, y) = build(r, depth - 1);
            (format!("({a} / {b})"), x / y)
        }
        8 => (format!("({a})^2"), x * x),
        9 => (format!("sqrt({a})"), x.sqrt()),
        10 => (format!("ln({a})"), x.ln()),
        11 => (format!("sin({a})"), x.sin()),
        _ => (format!("cos({a})"), x.cos()),
    }
}

/// The decimal, which is the simplest form if there is no other.
fn decimal(answer: &engine::Answer) -> String {
    let mut views = answer.views(12);
    let i = views.iter().position(|v| v.label == "decimal").unwrap_or(0);
    views.swap_remove(i).number
}

fn run(seed: u64) {
    let mut r = Rng(seed);
    let (mut solved, mut compared) = (0, 0);
    let mut slowest = (std::time::Duration::ZERO, String::new());
    for _ in 0..150 {
        let (text, approx) = build(&mut r, 3);
        let start = std::time::Instant::now();
        let answer = match evaluate(&text, &Vars::new()) {
            Ok(a) => a,
            Err(Error::Internal) => panic!("exact and numeric results disagree: {text}"),
            Err(Error::Parse(e)) => panic!("{text}: {e}"),
            Err(_) => continue,
        };
        let views = answer.views(12);
        if start.elapsed() > slowest.0 {
            slowest = (start.elapsed(), text.clone());
        }
        solved += 1;
        let close = |shown: &str| -> bool {
            let shown: f64 = shown.trim_end_matches('…').parse().unwrap();
            (shown - approx).abs() <= 1e-6 * approx.abs().max(1.0)
        };
        let decimal = &decimal(&answer);
        // Skip values f64 can't judge, and text that isn't a plain decimal.
        let plain = decimal.trim_end_matches('…').parse::<f64>().is_ok();
        if approx.is_finite() && approx.abs() < 1e9 && plain {
            assert!(close(decimal), "{text} = {approx}, but got {decimal}");
            compared += 1;
        }
        for v in views.iter().filter(|v| !["repeating decimal", "decimal"].contains(&v.label)) {
            let again = evaluate(&v.number, &Vars::new())
                .unwrap_or_else(|e| panic!("{text}: can't read back {}: {e}", v.number));
            let shown = self::decimal(&again);
            if plain && decimal.contains('…') {
                assert_eq!(&shown, decimal, "{text}: {} reads back differently", v.number);
            }
        }
    }
    println!("seed {seed}: {solved} solved, {compared} compared, slowest {slowest:?}");
    assert!(compared > 75, "only {compared} of 150 were compared");
}

#[test]
fn seed_1() {
    run(0x9E37_79B9_7F4A_7C15);
}
#[test]
fn seed_2() {
    run(0xD1B5_4A32_D192_ED03);
}
#[test]
fn seed_3() {
    run(0x2545_F491_4F6C_DD1D);
}
#[test]
fn seed_4() {
    run(0x1234_5678_9ABC_DEF1);
}

/// The k-th root of (a + b)^k, multiplied out, has to come back as a + b.
#[test]
fn roots_of_expanded_powers() {
    let parts = ["pi", "e", "1", "7", "sqrt(2)", "sqrt(5)", "sqrt(7)", "cos(pi/8)", "cos(2pi/5)"];
    for (i, a) in parts.iter().enumerate() {
        for b in &parts[..i] {
            for k in [2, 3, 5] {
                let power = vec![format!("({a} + {b})"); k].join("*");
                let text = format!("root({power}, {k}) - ({a} + {b})");
                assert_eq!(evaluate(&text, &Vars::new()).unwrap().simplest().to_string(), "0", "{text}");
            }
        }
    }
}

#[test]
fn inverse_functions() {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let parts = [("pi", std::f64::consts::PI), ("sqrt(2)", 2f64.sqrt()), ("sin(1)", 1f64.sin())];
    for _ in 0..60 {
        let pick = |r: &mut Rng| {
            let (n, d) = (r.below(19) as i64 - 9, r.below(9) as i64 + 1);
            let (text, value) = if r.below(3) == 0 { parts[r.below(3) as usize] } else { ("1", 1.0) };
            (format!("({n}/{d}*{text})"), n as f64 / d as f64 * value)
        };
        let ((x, a), (y, b)) = (pick(&mut r), pick(&mut r));
        let shown = |text: &str| -> f64 {
            let answer = evaluate(text, &Vars::new()).unwrap_or_else(|e| panic!("{text}: {e}"));
            let last = decimal(&answer);
            last.trim_end_matches('…').parse().unwrap_or_else(|_| evaluate(&last, &Vars::new()).map_or(f64::NAN, |_| 0.0))
        };
        let close = |text: &str, right: f64| {
            let got = shown(text);
            assert!((got - right).abs() < 1e-9, "{text} = {right}, but got {got}");
        };
        close(&format!("atan({x}) + 2atan({y})"), a.atan() + 2.0 * b.atan());
        close(&format!("asin(sin({x}))"), a.sin().asin());
        close(&format!("acos(cos({x}))"), a.cos().acos());
        close(&format!("sin(atan({x}) - atan({y}))"), (a.atan() - b.atan()).sin());
        if a.abs() < 1.0 {
            close(&format!("asin({x}) - acos({x})/3"), a.asin() - a.acos() / 3.0);
        }
        if (1.0 - a * b).abs() > 1e-9 {
            let sum = format!("tan(atan({x}) + atan({y})) - ({x} + {y})/(1 - {x}*{y})");
            assert_eq!(evaluate(&sum, &Vars::new()).unwrap().simplest().to_string(), "0", "{sum}");
        }
    }
}
