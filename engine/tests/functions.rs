//! What each function gives, and what it refuses.

mod common;

use common::{HIDDEN_ZERO, check};
use engine::{Error, Vars, evaluate};

#[test]
fn errors() {
    let cases = [
        ("1/0", Error::DivisionByZero),
        ("1/(sqrt(2)^2 - 2)", Error::DivisionByZero),
        ("0 * (1/0)", Error::DivisionByZero),
        ("1/(cos(pi/7) - cos(2pi/7) + cos(3pi/7) - 1/2)", Error::DivisionByZero),
        // True zero, but beyond what the exact core can recognise.
        (&format!("1/({HIDDEN_ZERO})"), Error::Undetermined),
        ("1e99999", Error::TooLarge),
        ("1e-99999", Error::TooSmall),
    ];
    for (text, want) in cases {
        assert_eq!(evaluate(text, &Vars::new()).unwrap_err(), want, "{text}");
    }
    for text in ["sqrt(-1)", "ln(0)", "ln(-1)", "tan(pi/2)", "(-2)^pi"] {
        assert!(matches!(evaluate(text, &Vars::new()), Err(Error::Domain(_))), "{text}");
    }
    let nested = "(".repeat(100_000);
    for text in ["", "1 +", "(1", "1)", "2 3", "foo", "sin 1", "1 $ 2", "1..2", nested.as_str()] {
        assert!(matches!(evaluate(text, &Vars::new()), Err(Error::Parse(_))), "{text:.20}");
    }
}

#[test]
fn hyperbolic_functions() {
    check(&[
        ("sinh(0)", "0"),
        ("(e - 1/e)/2", "sinh(1)"),
        ("(e^2 - 1)/(e^2 + 1)", "tanh(1)"),
        ("e^pi + e^-pi", "2cosh(π)"),
        ("cosh(1)^2 - sinh(1)^2", "1"),
        ("sinh(1) + cosh(1)", "e"),
        ("sinh(ln(2))", "3/4"),
        ("tanh(ln(3)/2)", "1/2"),
        ("cosh(ln(1 + sqrt(2)))", "√2"),
        ("sinh(2) - 2sinh(1) cosh(1)", "0"),
        ("tanh(2) - 2tanh(1)/(1 + tanh(1)^2)", "0"),
        ("atan(sinh(1)) - asin(tanh(1))", "0"),
        ("2^pi + 2^-pi", "2^π + 2^(-π)"),
        ("e^2 + e", "e + e^2"),
    ]);
}

#[test]
fn factorials_and_percentages() {
    check(&[
        ("5!", "120"),
        ("0!", "1"),
        ("-3!", "-6"),
        ("2^3!", "64"),
        ("√4!", "2√6"),
        ("(3!)!", "720"),
        ("(sin(1)^2 + cos(1)^2 + 2)!", "6"),
        ("20%", "20"),
        ("50 + 10%", "501/10"),
        ("20% * 50", "10"),
        ("4^50%", "2"),
    ]);
    let error = |text: &str| evaluate(text, &Vars::new()).unwrap_err();
    for text in ["(1/2)!", "(-1)!", "pi!"] {
        assert!(matches!(error(text), Error::Domain(_)), "{text}");
    }
    assert_eq!(error("1000000!"), Error::TooLarge);
    for text in ["3!!", "7 % 3", "7 % (3)", "!3", "%"] {
        assert!(matches!(error(text), Error::Parse(_)), "{text}");
    }
}

#[test]
fn inverse_hyperbolics() {
    check(&[
        ("asinh(1)", "ln(1 + √2)"),
        ("asinh(-3/4)", "-ln(2)"),
        ("asinh(sinh(2))", "2"),
        ("acosh(cosh(-2))", "2"),
        ("acosh(1)", "0"),
        ("atanh(tanh(1))", "1"),
        ("sinh(asinh(pi))", "π"),
        ("cosh(arcosh(pi))", "π"),
        ("tanh(artanh(1/pi))", "1/π"),
        ("asinh(2) - acosh(sqrt(5))", "0"),
    ]);
    for text in ["acosh(1/2)", "acosh(-2)", "atanh(1)", "atanh(-3)"] {
        let error = evaluate(text, &Vars::new()).unwrap_err();
        assert!(error.to_string().contains("needs a number"), "{text}: {error}");
    }
}

#[test]
fn remainders() {
    check(&[
        ("7 mod 3", "1"),
        ("mod(7, 3)", "1"),
        ("6 mod 3", "0"),
        // The result takes the sign of the divisor.
        ("-7 mod 3", "2"),
        ("7 mod -3", "-2"),
        ("2 * 7 mod 4 + 1", "3"),
        ("2^10 mod (3 + 4)", "2"),
        ("7.5 mod 2", "3/2"),
        ("10 mod pi", "10 - 3π"),
        ("sqrt(8) mod sqrt(2)", "0"),
        ("ln(8) mod ln(2)", "0"),
        ("100! mod 101", "100"),
    ]);
    let error = |text: &str| evaluate(text, &Vars::new()).unwrap_err();
    assert_eq!(error("7 mod 0"), Error::DivisionByZero);
    assert_eq!(error("7 mod (sqrt(8) - 2sqrt(2))"), Error::DivisionByZero);
    for text in ["mod(7)", "mod 3", "7 mod"] {
        assert!(matches!(error(text), Error::Parse(_)), "{text}");
    }
}

#[test]
fn whole_parts() {
    check(&[
        ("floor(7/2)", "3"),
        ("ceil(7/2)", "4"),
        ("floor(-7/2)", "-4"),
        ("ceil(-7/2)", "-3"),
        ("floor(5)", "5"),
        ("ceil(5)", "5"),
        ("floor(pi)", "3"),
        ("ceil(-pi)", "-3"),
        // Exactly whole numbers, which rounded digits could put on either side.
        ("floor(sqrt(8)/sqrt(2))", "2"),
        ("ceil(ln(8)/ln(2))", "3"),
        ("floor(log10(1000))", "3"),
        ("ceil(4sin(1)^2 + 4cos(1)^2)", "4"),
        ("floor(3 - 1e-60)", "2"),
        ("ceil(3 + 1e-60)", "4"),
        ("floor(e^(pi sqrt(163)))", "262537412640768743"),
        ("ceil(e^(pi sqrt(163)))", "262537412640768744"),
        ("pi - floor(pi)", "π - 3"),
    ]);
    // This is exactly zero, but isn't proved to be.
    assert_eq!(evaluate(&format!("floor({HIDDEN_ZERO})"), &Vars::new()).unwrap_err(), Error::Undetermined);
}

#[test]
fn more_functions() {
    check(&[
        ("log(8, 2)", "3"),
        ("log(1/9, 3)", "-2"),
        ("log(2, 8)", "1/3"),
        ("log(pi^2, pi)", "2"),
        ("nCr(5, 2)", "10"),
        ("nCr(1000000, 999998)", "499999500000"),
        ("nCr(2, 5)", "0"),
        ("nCr(5, 0)", "1"),
        ("nPr(5, 2)", "20"),
        ("nPr(2, 5)", "0"),
        ("gcd(12, 18, 27)", "3"),
        ("gcd(-4, 6)", "2"),
        ("gcd(0, 0)", "0"),
        ("lcm(4, 6, 10)", "60"),
        ("lcm(0, 5)", "0"),
        ("min(3, pi, 22/7)", "3"),
        ("max(3, pi, 22/7)", "22/7"),
        ("max(sqrt(2) + sqrt(3), sqrt(5 + 2sqrt(6)))", "√2 + √3"),
        ("max(1, 1 + 1e-60) - 1 - 1e-60", "0"),
        ("sign(-pi)", "-1"),
        ("sign(sqrt(8) - 2sqrt(2))", "0"),
        ("tau", "2π"),
        ("phi^2 - phi", "1"),
    ]);
    for text in ["log(8, 1)", "log(8, -2)", "gcd(1/2, 3)", "nCr(-1, 2)", "nPr(5/2, 1)", "round(1, 1/2)"] {
        assert!(matches!(evaluate(text, &Vars::new()), Err(Error::Domain(_))), "{text}");
    }
    for text in ["log(8)", "gcd(4)", "sin(1, 2)", "nCr(5)", "min()", "round(1, 2, 3)"] {
        assert!(matches!(evaluate(text, &Vars::new()), Err(Error::Parse(_))), "{text}");
    }
}

#[test]
fn rounding() {
    check(&[
        ("round(2.4)", "2"),
        ("round(2.5)", "3"),
        ("round(-2.5)", "-3"),
        ("round(-2.4)", "-2"),
        ("round(-0.5)", "-1"),
        ("round(0.5)", "1"),
        ("round(-0.4)", "0"),
        ("round(2.675, 2)", "67/25"),
        ("round(-2.675, 2)", "-67/25"),
        ("round(pi, 4)", "3927/1250"),
        ("round(1250, -2)", "1300"),
        ("round(5/2 - 1e-60)", "2"),
        ("round(sqrt(2)^2 + 1/2)", "3"),
        ("trunc(2.7)", "2"),
        ("trunc(-2.7)", "-2"),
        ("trunc(-3)", "-3"),
        ("trunc(-pi)", "-3"),
    ]);
}

#[test]
fn function_table() {
    use engine::functions::{CONSTANTS, FUNCTIONS};
    let mut names: Vec<&str> = FUNCTIONS.iter().flat_map(|f| f.aliases.iter().copied().chain([f.name])).collect();
    names.extend(CONSTANTS.iter().flat_map(|c| c.aliases.iter().copied().chain([c.name])));
    let count = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), count, "a name is used twice");
    for f in FUNCTIONS {
        assert!(f.usage.starts_with(&format!("{}(", f.name)), "{}", f.usage);
        // Every function accepts its fewest and most arguments.
        for n in [f.arguments.0, f.arguments.1.min(4)] {
            let text = format!("{}({})", f.name, vec!["2"; n].join(", "));
            let result = evaluate(&text, &Vars::new());
            assert!(!matches!(result, Err(Error::Parse(_))), "{text}: {result:?}");
        }
    }
}
