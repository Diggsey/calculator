use engine::{Error, Vars, evaluate};

/// Exactly zero: the eleventh-power counterpart of Cardano's formula, for the root z = π.
/// Only roots up to the seventh are denested.
const HIDDEN_ZERO: &str = "root((pi^11 - 11pi^9 + 44pi^7 - 77pi^5 + 55pi^3 - 11pi \
       + sqrt((pi^11 - 11pi^9 + 44pi^7 - 77pi^5 + 55pi^3 - 11pi)^2 - 4))/2, 11) \
     + root((pi^11 - 11pi^9 + 44pi^7 - 77pi^5 + 55pi^3 - 11pi \
       - sqrt((pi^11 - 11pi^9 + 44pi^7 - 77pi^5 + 55pi^3 - 11pi)^2 - 4))/2, 11) - pi";

/// Without any unit: these are about numbers, and angles are in radians.
fn simplest(text: &str) -> String {
    evaluate(text, &Vars::new()).unwrap_or_else(|e| panic!("{text}: {e}")).views(12).swap_remove(0).number
}

fn views(text: &str) -> Vec<String> {
    evaluate(text, &Vars::new()).unwrap().views(12).into_iter().map(|v| v.number).collect()
}

fn check(cases: &[(&str, &str)]) {
    for (text, want) in cases {
        assert_eq!(simplest(text), *want, "{text}");
    }
}

#[test]
fn rationals() {
    check(&[
        ("0.1 + 0.2", "3/10"),
        ("-2^2", "-4"),
        ("2^3^2", "512"),
        ("2^-1", "1/2"),
        ("1/2/2", "1/4"),
        ("1.5e3", "1500"),
        ("0^0", "1"),
        ("(1/3 - 1/3) * pi", "0"),
    ]);
}

#[test]
fn roots() {
    check(&[
        ("sqrt(8) + 1/2", "1/2 + 2√2"),
        ("1/sqrt(2)", "√2/2"),
        ("sqrt(2) * sqrt(3)", "√6"),
        ("sqrt(2)^2", "2"),
        ("sqrt((-3)^2)", "3"),
        ("abs(3 - pi)", "π - 3"),
        ("cbrt(-8)", "-2"),
        ("root(32, 5)", "2"),
        ("1/(sqrt(3) - sqrt(2))", "√2 + √3"),
        ("sqrt(3 + 2sqrt(2))", "1 + √2"),
        ("sqrt(3 - 2sqrt(2))", "√2 - 1"),
        ("cbrt(2)^2 * cbrt(4)", "2^(4/3)"),
        ("(1 + sqrt(5))/2 * (1 - sqrt(5))/2", "-1"),
    ]);
}

#[test]
fn transcendentals() {
    check(&[
        ("ln(12)", "ln(12)"),
        ("ln(e^3)", "3"),
        ("log10(1000)", "3"),
        ("log2(1/8)", "-3"),
        ("exp(ln(5))", "5"),
        ("e^2 * e^-2", "1"),
        ("6^sqrt(2)", "6^(√2)"),
        ("(pi^2 - 1)/(pi + 1)", "π - 1"),
        ("(1 + pi)/(2 + 2pi)", "1/2"),
        ("sin(30 deg)", "1/2"),
        ("cos(pi/12) - (sqrt(6) + sqrt(2))/4", "0"),
        ("tan(pi/4)", "1"),
        ("sin(-pi/2)", "-1"),
        ("sin(100pi + pi/6)", "1/2"),
        ("sin(1)^2 + cos(1)^2", "1"),
        ("sin(1 + pi)", "-sin(1)"),
        ("cos(1 - pi/2)", "sin(1)"),
        ("tan(1)", "tan(1)"),
    ]);
}

#[test]
fn errors() {
    let cases = [
        ("1/0", Error::DivisionByZero),
        ("1/(sqrt(2)^2 - 2)", Error::DivisionByZero),
        ("0 * (1/0)", Error::DivisionByZero),
        ("1/(cos(pi/7) - cos(2pi/7) + cos(3pi/7) - 1/2)", Error::DivisionByZero),
        // True zero, but beyond what the exact core can recognise.
        (&format!("1/({HIDDEN_ZERO})"), Error::Undetermined),
        ("2^2^100", Error::TooLarge),
        ("1e99999", Error::TooLarge),
        ("2^-2^100", Error::TooSmall),
        ("(1/2)^2^100", Error::TooSmall),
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
fn view_lists() {
    assert_eq!(views("sqrt(8) + 1/2"), ["1/2 + 2√2", "(1 + 4√2)/2", "3.32842712474…"]);
    // The typed form is shown only when it is the simplest.
    assert_eq!(views("1/sqrt(2)"), ["√2/2", "0.707106781186…"]);
    assert_eq!(views("1/(1 + sqrt(2) + cbrt(3))")[0], "1/(1 + √2 + 3^(1/3))");
    assert_eq!(views("22/7"), ["22/7", "3 1/7", "3.(142857)", "2·11/7", "3.14285714285…"]);
    assert_eq!(views("-7/6"), ["-7/6", "-1 1/6", "-1.1(6)", "-7/(2·3)", "-1.16666666666…"]);
    assert_eq!(views("1/8"), ["1/8", "1/2^3", "0.125"]);
    assert_eq!(views("7"), ["7"]);
    assert_eq!(views("10/4"), ["5/2", "2 1/2", "2.5"]);
}

#[test]
fn decimals() {
    let last = |text: &str, digits| {
        evaluate(text, &Vars::new()).unwrap().views(digits).pop().unwrap().text
    };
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
fn hidden_algebraic_values() {
    check(&[
        ("cos(π/7) − cos(2π/7) + cos(3π/7) − 1/2", "0"),
        ("cos(pi/7) - cos(2pi/7) + cos(3pi/7)", "1/2"),
        ("cos(pi/7) * cos(2pi/7) * cos(3pi/7)", "1/8"),
        ("8 sin(pi/7) sin(2pi/7) sin(3pi/7)", "√7"),
        ("tan(pi/7) tan(2pi/7) tan(3pi/7)", "√7"),
        ("cos(pi/9) cos(2pi/9) cos(4pi/9)", "1/8"),
        ("cos(pi/15) + cos(11pi/15) + cos(7pi/5)", "0"),
        ("sin(10 deg) sin(50 deg) sin(70 deg)", "1/8"),
        ("sqrt(2 + sqrt(2)) * sqrt(2 - sqrt(2))", "√2"),
        ("cbrt(2 + sqrt(5)) + cbrt(2 - sqrt(5))", "1"),
        // The same relation as a coefficient of something transcendental.
        ("pi cos(pi/7) - pi cos(2pi/7) + pi cos(3pi/7) + e", "e + π/2"),
        ("cos(pi/7)", "cos(π/7)"),
        // Found by the search rather than the exact core.
        ("ln(1 + sqrt(2)) + ln(sqrt(2) - 1)", "0"),
        ("ln(1 + 2pi + pi^2) - 2ln(1 + pi)", "0"),
        ("ln(cos(pi/7)) + ln(cos(2pi/7)) + ln(cos(3pi/7)) + 3ln(2)", "0"),
    ]);
    for n in [11, 13, 17, 21, 36] {
        let sum: Vec<String> = (1..n).map(|k| format!("cos({}pi/{n})", 2 * k)).collect();
        assert_eq!(simplest(&sum.join(" + ")), "-1", "n = {n}");
    }
}

#[test]
fn near_misses_are_not_simplified() {
    for text in [
        // Within 1e-10 of a rational, and 1e-60 of zero, but equal to neither.
        "cos(pi/7) - 0.9009688679",
        "cos(pi/7) - cos(2pi/7) + cos(3pi/7) - 1/2 + 1e-60",
        "cos(pi/7) - cos(2pi/7) + cos(3pi/7) - 1/2 + 1e-60 * cos(pi/7)",
        "cos(pi/7) - cos(2pi/7) + cos(4pi/7)",
    ] {
        assert_ne!(simplest(text), "0", "{text}");
        assert!(evaluate(&format!("1/({text})"), &Vars::new()).is_ok(), "{text}");
    }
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
fn trig_identities() {
    let zeros = [
        "sin(1) cos(1) - sin(2)/2",
        "sin(3) - 3sin(1) + 4sin(1)^3",
        "cos(5) - 16cos(1)^5 + 20cos(1)^3 - 5cos(1)",
        "cos(1/2)^2 - (1 + cos(1))/2",
        "sin(1 + sqrt(2)) - sin(1) cos(sqrt(2)) - cos(1) sin(sqrt(2))",
        "sin(e) + sin(pi^2) - 2 sin((e + pi^2)/2) cos((e - pi^2)/2)",
        "tan(2) - 2tan(1)/(1 - tan(1)^2)",
        "tan(1 + e) - (tan(1) + tan(e))/(1 - tan(1) tan(e))",
        "1 + tan(1)^2 - 1/cos(1)^2",
        "tan(1/2) - (1 - cos(1))/sin(1)",
        "sin(1) sin(1 + pi/3) sin(1 + 2pi/3) - sin(3)/4",
        "sin(1)^10 + cos(1)^10 - (63 + 60cos(4) + 5cos(8))/128 + 0",
        // No trigonometry, but the same method of clearing denominators.
        "1/(pi + 1) + 1/(pi - 1) - 2pi/(pi^2 - 1)",
    ];
    for text in zeros {
        assert_eq!(simplest(text), "0", "{text}");
        assert_eq!(evaluate(&format!("1/({text})"), &Vars::new()).unwrap_err(), Error::DivisionByZero);
    }
    check(&[
        ("sin(1) cos(1)", "sin(2)/2"),
        ("cos(1)^2 - sin(1)^2", "cos(2)"),
        ("sin(2)/cos(1)", "2sin(1)"),
        ("sin(1)^2", "sin(1)^2"),
        ("sin(1) cos(1) - sin(2)/2 + pi", "π"),
        ("2tan(1)/(1 - tan(1)^2) - tan(2) + 5", "5"),
    ]);
    for text in ["sin(1) cos(1) - sin(2)/2 + 1e-60", "sin(3) - 3sin(1) + 4sin(1)^3 + 1e-60 sin(1)"] {
        assert_ne!(simplest(text), "0", "{text}");
    }
}

#[test]
fn a_divisor_is_judged_as_it_would_be_alone() {
    for zero in [
        "ln(1 + 2pi + pi^2) - 2ln(1 + pi)",
        "ln(1 + sqrt(2)) + ln(sqrt(2) - 1)",
        "ln(cos(pi/7)) + ln(cos(2pi/7)) + ln(cos(3pi/7)) + 3ln(2)",
        "pi ln(2 + sqrt(3)) + pi ln(2 - sqrt(3))",
        "ln(ln(1 + 2pi + pi^2)) - ln(2ln(1 + pi))",
        "ln(ln(ln(1 + 2pi + pi^2) + 5)) - ln(ln(2ln(1 + pi) + 5))",
        "ln(pi e^sqrt(2) + e^sqrt(2)) - sqrt(2) - ln(pi + 1)",
        "ln(1 + 2pi + pi^2) ln(3) - 2ln(1 + pi) ln(3)",
        "ln(1 + 2pi + pi^2)/ln(1 + pi) - 2",
        "ln(sin(2)) - ln(2) - ln(sin(1)) - ln(cos(1))",
        "sin(ln(1 + 2pi + pi^2)) - sin(2ln(1 + pi))",
        "sin(ln(1 + sqrt(2))) + sin(ln(sqrt(2) - 1))",
        "(1 + 2pi + pi^2)^sqrt(2) - (1 + pi)^(2sqrt(2))",
        "(1 + pi)^e (1 + e)^e - (1 + pi + e + pi e)^e",
        "sqrt(1 + 2pi + pi^2) - 1 - pi",
        "sqrt(pi^3 + 1) - sqrt(pi + 1) sqrt(pi^2 - pi + 1)",
        "e^(sin(1)^2 pi) e^(cos(1)^2 pi) - e^pi",
        "sqrt(pi^2 + pi^3) - pi sqrt(1 + pi)",
        "sqrt((1 + pi)^2 (2 + pi)) - (1 + pi) sqrt(2 + pi)",
        "cbrt(pi^3 + pi^4) - pi cbrt(1 + pi)",
        "sqrt(pi + sqrt(pi^2 - 1)) - sqrt((pi + 1)/2) - sqrt((pi - 1)/2)",
        "sqrt(pi + 1) - sqrt(pi) - 1/(sqrt(pi + 1) + sqrt(pi))",
        "sqrt(pi^2 + pi^3) + sqrt(e^2 + pi e^2) - (pi + e) sqrt(1 + pi)",
        "sin(sqrt(pi^2 + pi^3)) - sin(pi sqrt(1 + pi))",
        "cbrt(pi^3 + pi^4) + cbrt(e^3 + pi e^3) - (pi + e) cbrt(1 + pi)",
        "ln(pi^2 - 1) - ln(pi - 1) - ln(pi + 1)",
        // Cardano's formula for the root z = π of z³ − 3z = π³ − 3π.
        "cbrt((pi^3 - 3pi + sqrt((pi^3 - 3pi)^2 - 4))/2) + cbrt((pi^3 - 3pi - sqrt((pi^3 - 3pi)^2 - 4))/2) - pi",
        "1/(cbrt(pi) - 1) - (cbrt(pi)^2 + cbrt(pi) + 1)/(pi - 1)",
        "cos(pi/2 + ln(1 + sqrt(2)) + ln(sqrt(2) - 1))",
    ] {
        assert_eq!(simplest(zero), "0", "{zero}");
        for text in [
            format!("1/({zero})"),
            format!("({zero})^-2"),
            format!("pi + 3/(5({zero}))"),
            format!("1/sin({zero})"),
            format!("1/(sqrt({zero}))"),
        ] {
            assert_eq!(evaluate(&text, &Vars::new()).unwrap_err(), Error::DivisionByZero, "{text}");
        }
    }
    let tan = evaluate("tan(pi/2 + ln(1 + sqrt(2)) + ln(sqrt(2) - 1))", &Vars::new());
    assert!(matches!(tan, Err(Error::Domain(_))));
}

#[test]
fn logs_that_are_nearly_equal_stay_apart() {
    for text in [
        "ln(ln(1 + 2pi + pi^2)) - ln(2ln(1 + pi)) + 1e-60",
        "ln(ln(1 + 2pi + pi^2 + 1e-60)) - ln(2ln(1 + pi))",
        "ln(1 + 2pi + pi^2)/ln(1 + pi) - 2 - 1e-60",
    ] {
        assert_ne!(simplest(text), "0", "{text}");
        assert!(evaluate(&format!("1/({text})"), &Vars::new()).is_ok(), "{text}");
    }
    check(&[("ln(1 + 2pi + pi^2)/ln(1 + pi)", "2")]);
}

#[test]
fn perfect_powers() {
    check(&[
        ("sqrt(1 + 2pi + pi^2)", "1 + π"),
        ("sqrt(1 - 2pi + pi^2)", "π - 1"),
        ("sqrt(pi^2 - 8pi + 16)", "4 - π"),
        ("cbrt(1 + 3e + 3e^2 + e^3)", "1 + e"),
        ("cbrt(1 - 3pi + 3pi^2 - pi^3)", "1 - π"),
        ("root((1 + pi)^4, 4)", "1 + π"),
        ("sqrt(pi + 2 + 1/pi) - sqrt(pi)", "1/√π"),
        ("sqrt(1 - cos(1)^2)", "sin(1)"),
        ("sqrt(1 - cos(4)^2)", "-sin(4)"),
        ("sqrt(1 + pi + pi^2)", "√(1 + π + π^2)"),
    ]);
}

#[test]
fn nearly_equal_inputs_stay_apart() {
    for text in [
        "sin(ln(1 + 2pi + pi^2)) - sin(2ln(1 + pi) + 1e-60)",
        "(1 + 2pi + pi^2)^sqrt(2) - (1 + pi)^(2sqrt(2) + 1e-60)",
        "sqrt(1 + 2pi + pi^2 + 1e-60) - 1 - pi",
    ] {
        assert_ne!(simplest(text), "0", "{text}");
        assert!(evaluate(&format!("1/({text})"), &Vars::new()).is_ok(), "{text}");
    }
}

#[test]
fn equal_squares_are_not_enough() {
    for text in [
        // The squares are equal, but the signs differ.
        "sqrt(pi^2 + pi^3) + pi sqrt(1 + pi)",
        "sqrt(pi^2 + pi^3 + 1e-60) - pi sqrt(1 + pi)",
        "sqrt(pi^2 + pi^3) - pi sqrt(1 + pi) + 1e-60",
    ] {
        assert_ne!(simplest(text), "0", "{text}");
        assert!(evaluate(&format!("1/({text})"), &Vars::new()).is_ok(), "{text}");
    }
    check(&[("sqrt(pi^2 + pi^3)/(pi sqrt(1 + pi))", "1")]);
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
        let mut labels: Vec<_> =
            evaluate(text, &Vars::new()).unwrap().views(12).into_iter().map(|v| v.label).collect();
        let count = labels.len();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), count, "{text}");
    }
}

#[test]
fn textbook_identities() {
    for zero in [
        "log2(3) log10(2) - log10(3)",
        "2^log10(3) - 3^log10(2)",
        "sin(e) + sin(1) - 2sin((e + 1)/2) cos((e - 1)/2)",
        "sin(1) + cos(1) - sqrt(2) sin(1 + pi/4)",
        "(e - 1/e)/(e + 1/e) - (e^2 - 1)/(e^2 + 1)",
        "((e + 1/e)/2)^2 - ((e - 1/e)/2)^2 - 1",
        "tan(1) + 1/tan(1) - 2/sin(2)",
        "(1 - tan(1)^2)/(1 + tan(1)^2) - cos(2)",
        "sqrt((1 - cos(1))/(1 + cos(1))) - tan(1/2)",
        "1/(sqrt(pi) + sqrt(e)) - (sqrt(pi) - sqrt(e))/(pi - e)",
        "sqrt(pi + e + 2sqrt(pi e)) - sqrt(pi) - sqrt(e)",
        "sqrt(1 + sin(2)) - sin(1) - cos(1)",
        // Gauss's construction of the 17-sided polygon.
        "cos(2pi/17) - (sqrt(17) - 1 + sqrt(34 - 2sqrt(17)) \
           + 2sqrt(17 + 3sqrt(17) - sqrt(34 - 2sqrt(17)) - 2sqrt(34 + 2sqrt(17))))/16",
    ] {
        assert_eq!(simplest(zero), "0", "{zero}");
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
        ("pi/(pi + 1) + 1/(pi + 1)", "1"),
        ("(1 - cos(1))/sin(1)", "tan(1/2)"),
        ("sin(1)/(1 + cos(1))", "tan(1/2)"),
        ("tan(1) + 1/tan(1)", "2/sin(2)"),
        ("sin(1) cos(e) + cos(1) sin(e)", "sin(1 + e)"),
        ("sqrt(pi)/pi", "√π/π"),
    ]);
    assert!(views("sin(1) + cos(1)").contains(&"√2·sin(1 + π/4)".to_string()));
}

#[test]
fn nested_roots_are_derived() {
    let cubic = |s| format!("cbrt((pi^3 - 3pi {s} sqrt((pi^3 - 3pi)^2 - 4))/2)");
    let quintic =
        |s| format!("root((pi^5 - 5pi^3 + 5pi {s} sqrt((pi^5 - 5pi^3 + 5pi)^2 - 4))/2, 5)");
    // The answers aren't in the question, unlike in "… - pi".
    assert_eq!(simplest(&format!("{} + {}", cubic("+"), cubic("-"))), "π");
    assert_eq!(simplest(&format!("{} + {}", quintic("+"), quintic("-"))), "π");
    check(&[
        ("root(41 + 29sqrt(2), 5)", "1 + √2"),
        ("cbrt(2 - sqrt(5))", "(1 - √5)/2"),
        ("sqrt(3 - 2sqrt(2))", "√2 - 1"),
        ("sqrt(pi + e + 2sqrt(pi e))", "√e + √π"),
        ("cos(pi/7) - cos(2pi/7) + cos(3pi/7)", "1/2"),
        ("tan(pi/7) tan(2pi/7) tan(3pi/7)", "√7"),
        ("sqrt(2 + sqrt(2)) sqrt(2 - sqrt(2))", "√2"),
        ("sqrt(1 + sin(2))/(sin(1) + cos(1))", "1"),
    ]);
    // A factor that is zero at one of the points used to test for divisibility.
    check(&[("(pi^2 - 9)/(pi - 3)", "3 + π"), ("(pi^3 - 2pi^2 - 9pi + 18)/(pi^2 - 5pi + 6)", "3 + π")]);
    // These used to go round in circles.
    check(&[("sqrt((cos(3pi/8) + 8)*(cos(3pi/8) + 8))", "8 + √(2 - √2)/2")]);
    // Joining these roots used to undo factoring, and be undone by it, for ever.
    assert_eq!(evaluate("sqrt(sin(7))/((11 - sqrt(7))/sqrt(12))", &Vars::new()).map(|_| ()), Ok(()));
}

#[test]
fn inverse_trigonometry() {
    check(&[
        // Machin's formula and two others like it.
        ("4atan(1/5) - atan(1/239)", "π/4"),
        ("12atan(1/18) + 8atan(1/57) - 5atan(1/239)", "π/4"),
        ("atan(1) + atan(2) + atan(3)", "π"),
        ("atan(pi) + atan(1/pi)", "π/2"),
        ("asin(1/3) + acos(1/3)", "π/2"),
        ("e atan(1/2) + e atan(1/3)", "e·π/4"),
        ("asin(-1)", "-π/2"),
        ("acos(-1/2)", "2π/3"),
        ("atan(sqrt(2) - 1)", "π/8"),
        ("asin((sqrt(5) - 1)/4)", "π/10"),
        ("acos(cos(2pi/7))", "2π/7"),
        // Undoing a sine gives the angle nearest zero, not always the one put in.
        ("asin(sin(2))", "π - 2"),
        ("asin(sin(4))", "π - 4"),
        ("asin(sin(100))", "100 - 32π"),
        ("acos(cos(1))", "1"),
        ("atan(tan(2))", "2 - π"),
        ("cos(2atan(1/2))", "3/5"),
        ("cos(asin(1/3))", "2√2/3"),
        ("sin(atan(pi))", "π/√(1 + π^2)"),
        ("arcsin(-1/3)", "asin(-1/3)"),
        ("acos(-1/3)", "acos(-1/3)"),
        ("atan(1/2) + atan(1/5)", "atan(7/9)"),
        ("ln(pi/2) - ln(2)", "ln(π/4)"),
        ("2asin(sqrt((1 - 1/3)/2)) - acos(1/3)", "0"),
    ]);
    let near_miss = "4atan(1/5) - atan(1/239) - pi/4 + 1e-60";
    assert_ne!(simplest(near_miss), "0");
    let error = |x: &str| evaluate(x, &Vars::new()).err();
    assert_eq!(error("1/(4atan(1/5) - atan(1/239) - pi/4)"), Some(Error::DivisionByZero));
    assert!(matches!(error("asin(1 + 1e-60)"), Some(Error::Domain(_))));
    assert!(matches!(error("acos(-2)"), Some(Error::Domain(_))));
}

#[test]
fn exact_angles_have_no_cutoff() {
    check(&[
        ("acos(sqrt(2 + sqrt(2 + sqrt(2 + sqrt(2 + sqrt(2)))))/2)", "π/64"),
        ("atan(sin(pi/97)/cos(pi/97))", "π/97"),
        // Gauss's 17-sided polygon again, with the angle as the answer.
        (
            "acos((sqrt(17) - 1 + sqrt(34 - 2sqrt(17)) \
               + 2sqrt(17 + 3sqrt(17) - sqrt(34 - 2sqrt(17)) - 2sqrt(34 + 2sqrt(17))))/16)",
            "2π/17",
        ),
    ]);
}

#[test]
fn divided_angles() {
    check(&[
        ("cos(atan(3/4)/2)", "3√10/10"),
        ("sin(atan(3/4)/2)", "√10/10"),
        ("atan(3/4)/2", "atan(1/3)"),
        ("cos(acos(1/3)/2)", "√6/3"),
        ("cos(acos(-117/125)/3)", "3/5"),
        ("atan(pi)/2 - atan((sqrt(1 + pi^2) - 1)/pi)", "0"),
        // Known to have no form in real roots.
        ("cos(acos(-1/3)/3)", "cos(acos(-1/3)/3)"),
    ]);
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
fn roots_of_sums_of_roots() {
    check(&[
        // Several of these are Ramanujan's.
        ("cbrt(cbrt(2) - 1)", "(3^(1/3)·(1 + 2^(2/3)) - 6^(1/3))/3"),
        ("sqrt(cbrt(5) - cbrt(4))", "(2^(1/3) + 2^(2/3)·5^(1/3) - 5^(2/3))/3"),
        ("sqrt(cbrt(28) - 3)", "(2^(1/3)·7^(2/3) - 1 - 2^(2/3)·7^(1/3))/3"),
        ("root(7cbrt(20) - 19, 6)", "3^(2/3)·(5^(1/3) - 2^(1/3))/3"),
        ("root((3 + 2root(5, 4))/(3 - 2root(5, 4)), 4)", "(3 + √5 + 5^(1/4) + 5^(3/4))/2"),
        ("sqrt(1 + 2cbrt(2) + cbrt(4))", "1 + 2^(1/3)"),
        ("cbrt(1 + cbrt(2) + cbrt(4))", "3^(2/3)·(1 + 2^(1/3))/3"),
        // No simpler form exists.
        ("sqrt(2 + sqrt(2))", "√(2 + √2)"),
        ("cbrt(1 + sqrt(2) + cbrt(2))", "(1 + √2 + 2^(1/3))^(1/3)"),
    ]);
    for zero in [
        "root(root(32/5, 5) - root(27/5, 5), 3) - root(1/25, 5) - root(3/25, 5) + root(9/25, 5)",
        "sqrt(11 + 2sqrt(29)) + sqrt(16 - 2sqrt(29) + 2sqrt(55 - 10sqrt(29))) - sqrt(5) - sqrt(22 + 2sqrt(5))",
        "cbrt(cos(2pi/7)) + cbrt(cos(4pi/7)) + cbrt(cos(8pi/7)) - cbrt((5 - 3cbrt(7))/2)",
        "cbrt(cos(2pi/9)) + cbrt(cos(4pi/9)) + cbrt(cos(8pi/9)) - cbrt((3cbrt(9) - 6)/2)",
    ] {
        assert_eq!(simplest(zero), "0", "{zero}");
        assert_ne!(simplest(&format!("{zero} + 1e-60")), "0", "{zero}");
    }
}

#[test]
fn logarithms_of_powers_of_one_number() {
    check(&[
        ("ln(7 + 4sqrt(3))/ln(2 + sqrt(3))", "2"),
        ("ln(26 + 15sqrt(3))/ln(7 + 4sqrt(3))", "3/2"),
        ("ln(2 - sqrt(3))/ln(7 + 4sqrt(3))", "-1/2"),
        ("ln((3 + sqrt(5))/2)/ln((1 + sqrt(5))/2)", "2"),
        ("ln((sqrt(2) + sqrt(6))/2)/ln(2 + sqrt(3))", "1/2"),
        ("ln(2)/ln(1 + sqrt(2))", "ln(2)/ln(1 + √2)"),
    ]);
    assert_ne!(simplest("ln(7 + 4sqrt(3) + 1e-60)/ln(2 + sqrt(3))"), "2");
}

#[test]
fn hidden_squares_and_shifted_angles() {
    check(&[
        ("sqrt(sin(1)^4 + 4cos(1)^2) - sqrt(cos(1)^4 + 4sin(1)^2)", "cos(2)"),
        ("sin(1) sin(pi/3 - 1) sin(pi/3 + 1)", "sin(3)/4"),
        ("sin(1) + sin(1 + 2pi/3) + sin(1 + 4pi/3)", "0"),
        ("sqrt(cosh(1) - 1)", "√2·sinh(1/2)"),
        ("sqrt(cosh(1) + 1)", "√2·cosh(1/2)"),
    ]);
}

#[test]
fn angles_from_combined_tangents() {
    check(&[
        ("atan((1 + tan(1/2))/(1 - tan(1/2)))", "(2 + π)/4"),
        ("atan((tan(1) + 1/2)/(1 - tan(1)/2))", "1 + atan(1/2)"),
        // The answer has to come back between −π/2 and π/2.
        ("atan((sin(1) + sin(3))/(cos(1) + cos(3)))", "2 - π"),
        ("atan((1 - cos(1))/sin(1))", "1/2"),
    ]);
    assert_ne!(simplest("atan((1 + tan(1/2))/(1 - tan(1/2)) + 1e-40)"), "(2 + π)/4");
}

#[test]
fn fewer_waves() {
    check(&[
        ("tan(1) + tan(2) + tan(1)tan(2)tan(3)", "tan(3)"),
        ("(2sin(1) + 2sin(3))/(cos(1) + cos(3))", "2tan(2)"),
        ("sin(1)/(1 + cos(1))", "tan(1/2)"),
        ("(1 + tan(1))/(1 - tan(1))", "tan(1 + π/4)"),
        ("1/sin(2) + 1/tan(2)", "1/tan(1)"),
        ("1/cos(1) - cos(1)", "sin(1)·tan(1)"),
        ("sin(1) + sqrt(3)cos(1)", "2sin(1 + π/3)"),
        ("sin(1) + cos(1)", "cos(1) + sin(1)"),
        ("1 + 2cos(2) + 2cos(4) + 2cos(6)", "sin(7)/sin(1)"),
        ("cos(1) - cos(2) + cos(3) - cos(4)", "sin(2)·sin(5/2)/cos(1/2)"),
    ]);
    assert!(views("cos(1)cos(2)cos(4)").contains(&"sin(8)/(8sin(1))".into()));
}

#[test]
fn squares_of_sines() {
    check(&[
        ("sqrt(1 + 2sin(1) + sin(1)^2)", "1 + sin(1)"),
        ("sqrt(sin(1) + 2 + 1/sin(1))", "√sin(1) + 1/√sin(1)"),
        ("sqrt(4 - 4sin(4) + sin(4)^2)", "2 - sin(4)"),
        ("ln(1 + 2sin(1) + sin(1)^2)", "2ln(1 + sin(1))"),
        ("ln(1 + sin(1)) + ln(1 - sin(1))", "2ln(cos(1))"),
        ("ln(cosh(2) + 1) - ln(2)", "2ln(cosh(1))"),
        ("e^pi * 2^pi", "(2·e)^π"),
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
fn other_notation() {
    check(&[
        ("sin(30°)", "1/2"),
        ("3²", "9"),
        ("-3²", "-9"),
        ("2^3²", "512"),
        ("2⁻¹⁰", "1/1024"),
        ("2**3", "8"),
        ("|3 - pi|", "π - 3"),
        ("2|-3|", "6"),
        ("|-2||-3|", "6"),
        ("|1 - |2 - 5||", "2"),
        ("|2(1 - |-3|)|", "4"),
        ("|-3|²", "9"),
        ("max(|-2|, |-5|)", "5"),
    ]);
    for text in ["|3", "3|", "||", "²", "2⁻", "|(3|)"] {
        assert!(matches!(evaluate(text, &Vars::new()), Err(Error::Parse(_))), "{text}");
    }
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
