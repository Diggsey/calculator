//! The ways that an answer is written.

mod common;

use common::{HIDDEN_ZERO, check, simplest, views};
use engine::{Error, Vars, evaluate};

#[test]
fn view_lists() {
    assert_eq!(views("sqrt(8) + 1/2"), ["1/2 + 2√2", "(1 + 4√2)/2", "3.32842712474…"]);
    // The typed form is shown only when it is the simplest.
    assert_eq!(views("1/sqrt(2)"), ["√2/2", "0.707106781186…"]);
    assert_eq!(views("1/(1 + sqrt(2) + cbrt(3))")[0], "1/(1 + √2 + ∛3)");
    assert_eq!(views("22/7"), ["3 1/7", "22/7", "3.(142857)", "2·11/7", "3.14285714285…"]);
    assert_eq!(views("-7/6"), ["-1 1/6", "-7/6", "-1.1(6)", "-7/(2·3)", "-1.16666666666…"]);
    assert_eq!(views("1/8"), ["1/8", "1/2^3", "0.125"]);
    assert_eq!(views("7"), ["7"]);
    assert_eq!(views("10/4"), ["2.5", "2 1/2", "5/2"]);
}

#[test]
fn decimals() {
    let last = |text: &str, digits| evaluate(text, &Vars::new()).unwrap().views(digits).pop().unwrap().text;
    assert_eq!(last("pi", 50), "3.1415926535897932384626433832795028841971693993751…");
    assert_eq!(last("e", 30), "2.71828182845904523536028747135…");
    assert_eq!(last("sqrt(2)", 30), "1.41421356237309504880168872420…");
    assert_eq!(last("ln(2)", 30), "0.693147180559945309417232121458…");
    assert_eq!(last("sin(1)", 30), "0.841470984807896506652502321630…");
    assert_eq!(last("cos(1)", 30), "0.540302305868139717400936607442…");
    assert_eq!(last("sin(1e30)", 8), "-0.090116901…");
    assert_eq!(last("-pi/1000000000", 4), "-3.141…×10^-9");
    assert_eq!(last("e^100", 6), "2.68811…×10^43");
    assert_eq!(last("2/3", 3), "0.666…");
    assert_eq!(last("1000pi", 4), "3141.59…");
}

#[test]
fn searches_can_run_at_the_same_time() {
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                for _ in 0..10 {
                    check(&[("ln(12) + 0", "ln(12)"), ("sqrt(2) * sqrt(3)", "√6")]);
                }
            });
        }
    });
}

#[test]
fn huge_and_tiny_are_told_apart() {
    let last = |text: &str| evaluate(text, &Vars::new()).unwrap().views(6).pop().unwrap().text;
    // log10(e^e^e^e) = e^e^e / ln 10 = 1656520.36764…
    assert_eq!(last("e^e^e^e"), "2.33150…×10^1656520");
    assert_eq!(last("e^-e^e^e"), "4.28907…×10^-1656521");
    assert_eq!(last("-e^e^e^e"), "-2.33150…×10^1656520");
    assert_eq!(last("e^-100000"), "3.56294…×10^-43430");
    // One more level: the exponent is e^e^e^e / ln 10.
    assert_eq!(last("e^e^e^e^e"), "10^(1.01255…×10^1656520)");
    assert_eq!(last("e^-e^e^e^e"), "10^(-1.01255…×10^1656520)");
    assert!(last("e^e^e^e^e^e").starts_with("10^(10^("));
    assert!(last("1/(1 + e^e^e^e^e^e)").starts_with("10^(-10^("));
    // Sums and signs still work out there.
    assert_eq!(last("e^e^e^e^e + 1"), last("e^e^e^e^e"));
    assert!(last("e^e^e^e - e^e^e^e^e").starts_with("-10^("));
    assert_eq!(last("ln(1 + e^e^e^e^e)"), last("e^e^e^e"));
    assert_eq!(last("1 + e^-e^e^e^e"), "≈ 1.00000…");
    // Neither huge nor tiny.
    assert!(last(HIDDEN_ZERO).starts_with("0.000… (zero to at least"));
    assert!(last("sin(e^e^e^e^e)").starts_with("can't be worked out"));
}

#[test]
fn simplest_considers_every_rule_in_every_part() {
    check(&[
        ("sqrt(pi^2 + pi^3)", "π·√(1 + π)"),
        ("1 + sin(sqrt(pi^2 + pi^3))", "1 + sin(π·√(1 + π))"),
        ("ln(1 + 2pi + pi^2)", "2ln(1 + π)"),
        ("e^2 + 2e pi + pi^2", "(e + π)^2"),
        ("sqrt(cos(1)^2 + pi cos(1)^2)", "cos(1)·√(1 + π)"),
        ("e^(sin(1) cos(1))", "e^(sin(2)/2)"),
        ("sqrt(sin(2)/cos(1))", "√(2sin(1))"),
        ("cos(1) - (4 + e)", "cos(1) - 4 - e"),
        // Longer once rewritten, so left alone.
        ("pi^4 - 1", "π^4 - 1"),
        ("sqrt(pi^2 - 1)", "√(π^2 - 1)"),
    ]);
}

#[test]
fn factored_forms_are_offered() {
    let want = [
        ("1 - pi^2", "(1 + π)·(1 - π)"),
        ("pi^4 - 1", "(1 + π)·(π - 1)·(1 + π^2)"),
        ("pi^2 + 5pi + 6", "(2 + π)·(3 + π)"),
        ("6pi^2 + pi - 1", "(1 + 2π)·(3π - 1)"),
        ("pi e + pi + e + 1", "(1 + e)·(1 + π)"),
        ("pi^3 + e^3", "(e + π)·(e^2 + π^2 - e·π)"),
    ];
    for (text, form) in want {
        assert!(views(text).contains(&form.to_string()), "{text}: {:?}", views(text));
    }
    assert_eq!(views("1 + pi + pi^2"), ["1 + π + π^2", "14.0111970546…"]);
}

#[test]
fn views_have_distinct_labels() {
    for text in ["1/(1 + sqrt(2) + cbrt(3))", "ln(12)", "((12/pi) + ln(9)) ((e - 1)(pi + 6))"] {
        let mut labels: Vec<_> = evaluate(text, &Vars::new()).unwrap().views(12).into_iter().map(|v| v.label()).collect();
        let count = labels.len();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), count, "{text}");
    }
}

#[test]
fn simpler_forms() {
    check(&[
        ("cbrt(7 + 5sqrt(2))", "1 + √2"),
        ("cbrt(2 + sqrt(5))", "(1 + √5)/2"),
        ("sqrt(10 + 2sqrt(6) + 2sqrt(10) + 2sqrt(15))", "√2 + √3 + √5"),
        ("1/(pi + 1) + 1/(pi - 1)", "2π/(π^2 - 1)"),
        ("1/(sqrt(pi) + 1) + 1/(sqrt(pi) - 1)", "2√π/(π - 1)"),
        // What was typed can be built on, and not only its standard form.
        ("pi + ln(2) + e + ln(5) + sinh(1)", "e + π + ln(10) + sinh(1)"),
        ("(sin(1) + tan(1))/(e^2/sin(1))", "sin(1)·(sin(1) + tan(1))/e^2"),
        // Dividing rather than a negative power, and a sign for any root that has one.
        ("sqrt(sqrt(1/e))", "1/∜e"),
        ("e^-pi sin(1)", "sin(1)/e^π"),
        ("e^(-pi - 1)", "1/e^(1 + π)"),
        ("2^(1/4) pi", "π·∜2"),
        ("root(pi, 5)", "root(π, 5)"),
        ("pi^(2/3)", "π^(2/3)"),
        // Nothing but the rules simplifies these.
        ("sin(4)*sin(4) + pi", "π + sin(4)^2"),
        ("(pi - 4)^3/(pi - 4) + e", "e + (π - 4)^2"),
        ("e + e + ln(2)/(-pi)", "2·e - ln(2)/π"),
        // These take rules from both Rust and egglog, more than once each.
        ("sqrt(e - cosh(1))", "√sinh(1)"),
        ("sin(1)^2 + sin(2)*sinh(1) - sin(2)", "sin(1)^2 + sin(2)·(sinh(1) - 1)"),
        // Rules for part of a sum leave the rest of it alone.
        ("1 + 2cos(2) + 2cos(4) + 2cos(6) + ln(2)", "ln(2) + sin(7)/sin(1)"),
        ("sin(1)^2 + ln(2) - cos(1)^2 - 1/2", "ln(2) - 1/2 - cos(2)"),
        ("sqrt(sin(1)^2 + ln(2) - cos(1)^2 - 1/2)", "√(ln(2) - 1/2 - cos(2))"),
        ("(sin(5) + sin(1))/(cos(5) + cos(1)) + ln(2)", "ln(2) + tan(3)"),
        ("ln(2) + cos(1) + 1/2 + e/2 - 1/(2e)", "1/2 + ln(2) + cos(1) + sinh(1)"),
        ("atan(1/2) + atan(1/7) + asin(1/3)", "asin(1/3) + atan(9/13)"),
        // Powers of 1 are never built on, or this would have no end of them.
        ("((e/10)/sqrt(1)^2) - cos(sin(e))", "e/10 - cos(sin(e))"),
        // A common factor in part of a long sum.
        ("2 + sqrt(3) + cos(2)/2 - tan(1) - tan(1)cosh(1)", "2 + √3 + cos(2)/2 - tan(1)·(1 + cosh(1))"),
        ("pi/(pi + 1) + 1/(pi + 1)", "1"),
        ("(1 - cos(1))/sin(1)", "tan(1/2)"),
        ("sin(1)/(1 + cos(1))", "tan(1/2)"),
        ("tan(1) + 1/tan(1)", "2/sin(2)"),
        ("sin(1) cos(e) + cos(1) sin(e)", "sin(1 + e)"),
        ("sqrt(pi)/pi", "√π/π"),
    ]);
    assert!(views("sin(1) + cos(1)").contains(&"√2·sin(1 + π/4)".to_string()));
}

/// Each of these takes a rule of its own to work out.
#[test]
fn single_steps_are_worked_out() {
    check(&[
        ("(pi^2 - 1)/(pi + 1)", "π - 1"),
        ("1/(1 + sqrt(2))", "√2 - 1"),
        ("sqrt(2)/(sqrt(2) + sqrt(3) + sqrt(5))", "(3 + √6 - √15)/6"),
        ("cos(2pi/5)", "(√5 - 1)/4"),
        ("sqrt(8) + 1/2", "1/2 + 2√2"),
        ("sinh(1) + cosh(1)", "e"),
        ("ln(cosh(2) + 1) - ln(2)", "2ln(cosh(1))"),
        ("10^99999 * 1000", "10^100002"),
    ]);
}

#[test]
fn long_sums_keep_their_functions() {
    let sinhs: String = (1..=9).map(|n| format!(" + sinh({n}) + ln({n} + pi)")).collect();
    let found = simplest(&format!("asin(1/3) + asin(-1/3) + tanh(-2) + tan(1){sinhs}"));
    assert!(found.contains("sinh(9)") && found.contains("tan(1)") && found.contains(" - tanh(2)"), "{found}");
    assert!(!found.contains("asin"), "{found}");
}

#[test]
fn long_powers_stay_powers() {
    check(&[
        ("2^2^100", "2^(2^100)"),
        ("2^-2^100", "1/2^(2^100)"),
        ("1.01^100000 * 5", "5(101/100)^100000"),
        ("(1 + 0.04125/365)^(365*30)", "(292033/292000)^10950"),
        ("1.0325^3000.5", "(413/400)^(6001/2)"),
        ("sqrt(1.01^10001)", "√((101/100)^10001)"),
        ("(-1.5)^(1000001/3)", "(-3/2)^(1000001/3)"),
        // The same power can come about in different ways.
        ("1.01^100000 - 1.01^99999 * 1.01", "0"),
        ("2^300001 - 2 * 2^300000", "0"),
        ("2^300000 + 2^300001", "3·2^300000"),
        ("(2^300000)^(1/300000)", "2"),
        ("ln(1.01^100000) / ln(1.01)", "100000"),
        ("10^99999 * 1000", "10^100002"),
    ]);
    for (text, want) in [
        ("(1 + 0.04125/365)^(365*30)", "3.44674420936…"),
        ("1.0001^36500.5", "38.4695688653…"),
        ("2^-2^100", "10^(-3.81600854690…×10^29)"),
        ("1000 / (1 - 1.0001^-200000)", "1000.00000206…"),
    ] {
        let views = evaluate(text, &Vars::new()).unwrap().views(12);
        assert!(views.last().unwrap().number.starts_with(want), "{text}: {views:?}");
    }
    assert_eq!(evaluate("1/(1.01^100000 - 1.01^99999 * 1.01)", &Vars::new()).unwrap_err(), Error::DivisionByZero);
}

#[test]
fn precision_follows_the_numbers() {
    check(&[
        ("floor(pi * 10^1300) mod 1000", "912"),
        ("floor(3 + pi * 10^-1500)", "3"),
        ("sign(exp(1e-3000) - 1)", "1"),
        ("nCr(10^20, 2)", "4999999999999999999950000000000000000000"),
        ("(pi^(-1/3) - sqrt(9))^2", "(1/∛π - 3)^2"),
    ]);
    assert!(evaluate("1/(e^(1e-3000) - 1)", &Vars::new()).is_ok());
    let views = |text| evaluate(text, &Vars::new()).unwrap().views(12);
    assert_eq!(views("123456789012.5")[0].number, "123456789012.5");
    assert_eq!(views("123456789012.5").last().unwrap().number, "246913578025/2");
    assert_eq!(views("123456789012.125").last().unwrap().number, "123456789012.12…");
    assert_eq!(views("1234567.890625").last().unwrap().number, "1234567.89062…");
}

#[test]
fn building_on_answers_stays_quick() {
    for (step, times) in [("x^2 + pi", 20), ("ln(x + 3)", 40), ("abs(-1 - x)", 20), ("sqrt(x + pi)", 20), ("x * x + pi", 12)] {
        let mut s = engine::Session::new(12);
        s.enter("x = 2").unwrap();
        for i in 0..times {
            s.enter(&format!("x = {step}")).unwrap_or_else(|e| panic!("{step} {i}: {e}"));
        }
    }
}
