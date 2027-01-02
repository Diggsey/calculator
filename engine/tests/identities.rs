//! Values that have to be recognised as equal, and those that must not be.

mod common;

use common::{check, simplest, views};
use engine::{Error, Vars, evaluate};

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
            format!("1/(1 - cos({zero}))"),
            format!("1/(sqrt({zero}))"),
        ] {
            assert_eq!(evaluate(&text, &Vars::new()).unwrap_err(), Error::DivisionByZero, "{text}");
        }
    }
    let tan = evaluate("tan(pi/2 + ln(1 + sqrt(2)) + ln(sqrt(2) - 1))", &Vars::new());
    assert!(matches!(tan, Err(Error::Domain(_))));
    check(&[("asin(ln(1 + 2pi + pi^2)/2 - ln(1 + pi) + 1)", "π/2"), ("acos(ln(1 + sqrt(2)) + ln(sqrt(2) - 1) - 1)", "π")]);
}

#[test]
fn nothing_cancels_with_a_divisor_that_is_zero() {
    let zeros = ["(ln(1 + 2pi + pi^2) - 2ln(1 + pi))", "(sin(2) - 2sin(1)cos(1))", "(sqrt(pi^2 + pi^3) - pi sqrt(1 + pi))"];
    for z in zeros {
        for x in ["Z/Z", "Z^2/Z", "1/(1/Z)", "1/Z - 1/Z", "2 + 3Z/Z", "Z^-2 Z^2"] {
            let x = x.replace('Z', z);
            assert!(matches!(evaluate(&x, &Vars::new()), Err(Error::DivisionByZero)), "{x}");
        }
    }
}

#[test]
fn whole_numbers_and_fractions_are_recognised() {
    // Each Z is zero, without being a part of its own once something is added to it.
    for z in ["ln(sin(2)) - ln(sin(1)) - ln(2cos(1))", "cbrt(pi^3 + pi^4) - pi cbrt(1 + pi)"] {
        for (text, want) in [
            ("floor(Z + 4)", "4"),
            ("ceil(Z + 4)", "4"),
            ("floor(Z + 4 - 1e-90)", "3"),
            ("ceil(Z + 4 + 1e-90)", "5"),
            ("trunc(Z - 4)", "-4"),
            ("round(Z - 5/2)", "-3"),
            ("mod(Z + 6, 3)", "0"),
            ("gcd(Z + 4, 6)", "2"),
            ("(Z + 3)!", "6"),
            ("nCr(Z + 6, 2)", "15"),
            ("(4 m^2)^(Z + 1/2)", "2 m"),
            ("5 km^(Z + 2)", "5 km^2"),
            ("(-8)^(Z + 1/3)", "-2"),
        ] {
            let found = evaluate(&text.replace('Z', z), &Vars::new()).unwrap();
            assert_eq!(found.simplest(), want, "{text} with {z}");
        }
        for text in ["log(5, Z + 1)", "atanh(Z + 1)", "(Z + 3 + 1e-90)!"] {
            let found = evaluate(&text.replace('Z', z), &Vars::new());
            assert!(matches!(found, Err(Error::Domain(_))), "{text} with {z}: {found:?}");
        }
    }
    check(&[("floor(3 - e^-e^e^3)", "2")]);
}

#[test]
fn equal_inputs_give_equal_results() {
    // None of these is zero, but there is something in each that only a proof can cancel.
    check(&[
        ("sin(ln(1 + sqrt(2))) + sin(ln(sqrt(2) - 1)) + 5", "5"),
        ("floor(sqrt(pi^2 + pi^3) - pi sqrt(1 + pi) + 4)", "4"),
        ("cos(ln(ln(1 + 2pi + pi^2)))/cos(ln(2ln(1 + pi)))", "1"),
    ]);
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
fn nested_roots_are_derived() {
    let cubic = |s| format!("cbrt((pi^3 - 3pi {s} sqrt((pi^3 - 3pi)^2 - 4))/2)");
    let quintic = |s| format!("root((pi^5 - 5pi^3 + 5pi {s} sqrt((pi^5 - 5pi^3 + 5pi)^2 - 4))/2, 5)");
    // The answers aren't in the question, unlike in "… - pi".
    assert_eq!(simplest(&format!("{} + {}", cubic("+"), cubic("-"))), "π");
    assert_eq!(simplest(&format!("{} + {}", quintic("+"), quintic("-"))), "π");
    assert_eq!(simplest("((sqrt(3) + 1)^2)^(1/4)"), "√(1 + √3)");
    assert_eq!(simplest("(4 + 2sqrt(3))^(1/4)"), "√(1 + √3)");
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
    check(&[("sqrt((cos(3pi/8) + 8)*(cos(3pi/8) + 8))", "8 + cos(3π/8)")]);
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
        ("acos(cos(acos(1/pi) + pi/3))", "π/3 + acos(1/π)"),
        ("acos(cos(2acos(ln(2))))", "2acos(ln(2))"),
        ("atan(tan(atan(e) + 1))", "1 + atan(e) - π"),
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
fn roots_of_sums_of_roots() {
    check(&[
        // Several of these are Ramanujan's.
        ("cbrt(cbrt(2) - 1)", "∛3·(1 + 2^(2/3) - ∛2)/3"),
        ("sqrt(cbrt(5) - cbrt(4))", "(∛2 + ∛20 - 5^(2/3))/3"),
        ("sqrt(cbrt(28) - 3)", "(∛2·7^(2/3) - 1 - ∛28)/3"),
        ("root(7cbrt(20) - 19, 6)", "3^(2/3)·(∛5 - ∛2)/3"),
        ("root((3 + 2root(5, 4))/(3 - 2root(5, 4)), 4)", "(3 + √5 + ∜5 + 5^(3/4))/2"),
        ("sqrt(1 + 2cbrt(2) + cbrt(4))", "1 + ∛2"),
        ("cbrt(1 + cbrt(2) + cbrt(4))", "3^(2/3)·(1 + ∛2)/3"),
        // No simpler form exists.
        ("sqrt(2 + sqrt(2))", "√(2 + √2)"),
        ("cbrt(1 + sqrt(2) + cbrt(2))", "∛(1 + √2 + ∛2)"),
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
        ("cos(1) - cos(2) + cos(3) - cos(4)", "2cos(1)·(cos(2) - cos(3))"),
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
fn inverses_of_waves_end() {
    check(&[
        ("asin(sin(40°)/1.5)", "asin(2sin(2π/9)/3)"),
        ("atan(cos(pi/7))", "atan(cos(π/7))"),
        ("atan(sin(20°))", "atan(sin(π/9))"),
        ("asin(sin(23.4°) sin(51.5°))", "asin(cos(77π/360)·sin(13π/100))"),
        ("tan(1 + 20°)", "tan(1 + π/9)"),
        ("atan(0.01) + asin(sin(44°))", "11π/45 + atan(1/100)"),
    ]);
}

/// Too long for its parts to be searched, but rules can still work on it as a whole.
#[test]
fn long_sums_are_simplified() {
    let long = "sin(2) + cos(3) + cbrt(2 + pi) + cbrt(3 + pi) + e^2 + e^3 + pi^5 + ln(4 + pi) + ln(5 + pi) \
                + sqrt(1 + pi) + sqrt(2 + pi) + sin(5) + cos(7) + cbrt(5 + pi) + cbrt(6 + pi) + ln(6 + pi)";
    let found = simplest(&format!("{long} + sin(1)cos(1) + sqrt(3 + 2sqrt(2))"));
    assert!(!found.contains("cos(1)") && !found.contains("√(3 + 2√2)"), "{found}");
}
