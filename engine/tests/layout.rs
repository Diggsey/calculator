//! Checks that layouts mean the same as the text they came from.

use engine::{Form, Layout, Vars, evaluate};

/// The layout as text, with brackets wherever the drawing shows what belongs together.
fn write(x: &Layout) -> String {
    match x {
        Layout::Text(t) => t.replace('−', "-"),
        // Nothing else has a fraction straight after a number.
        Layout::Row(xs) => {
            let mixed = |i: usize| {
                let digits = matches!(&xs[i], Layout::Text(t) if t.chars().all(|c| c.is_ascii_digit()));
                digits && matches!(xs.get(i + 1), Some(Layout::Fraction(..)))
            };
            let part = |i: usize| match i {
                i if mixed(i) => format!("({} + {})", write(&xs[i]), write(&xs[i + 1])),
                i if i > 0 && mixed(i - 1) => String::new(),
                i => write(&xs[i]),
            };
            (0..xs.len()).map(part).collect()
        }
        Layout::Fraction(a, b) => format!("(({})/({}))", write(a), write(b)),
        // Units can only have so many brackets.
        Layout::Power(a, b) => match &**a {
            Layout::Text(_) | Layout::Brackets(_) => format!("{}^({})", write(a), write(b)),
            _ => format!("({})^({})", write(a), write(b)),
        },
        Layout::Root(None, x) => format!("sqrt({})", write(x)),
        Layout::Root(Some(n), x) => format!("root({}, {})", write(x), write(n)),
        Layout::Brackets(x) => format!("({})", write(x)),
        Layout::Bars(x) => format!("abs({})", write(x)),
    }
}

/// `{a|b}` for a over b, `^{}` for what is raised, and `[ ]` for what a root covers.
fn sketch(x: &Layout) -> String {
    match x {
        Layout::Text(t) => t.clone(),
        Layout::Row(xs) => xs.iter().map(sketch).collect(),
        Layout::Fraction(a, b) => format!("{{{}|{}}}", sketch(a), sketch(b)),
        Layout::Power(a, b) => format!("{}^{{{}}}", sketch(a), sketch(b)),
        Layout::Root(None, x) => format!("√[{}]", sketch(x)),
        Layout::Root(Some(n), x) => format!("{}√[{}]", sketch(n), sketch(x)),
        Layout::Brackets(x) => format!("({})", sketch(x)),
        Layout::Bars(x) => format!("|{}|", sketch(x)),
    }
}

#[test]
fn layouts() {
    for (text, want) in [
        ("1/2 + 2√2", "{1|2} + 2√[2]"),
        ("(11 + 7√5)/28", "{11 + 7√[5]|28}"),
        ("-1/3", "−{1|3}"),
        ("(1/3) km", "{1|3} km"),
        ("2 (1/3) km", "2({1|3}) km"),
        ("1/2 m", "{1|2} m"),
        ("1/2 m/s", "{1|2} m/s"),
        ("1/2°", "1/2°"),
        ("1 / 2m", "{1|2 m}"),
        ("x / 2m", "{x|2 m}"),
        ("x/2 m", "{x|2} m"),
        ("1/2 %", "{1|2}%"),
        ("1/2m", "1/2m"),
        ("x / 2°", "{x|2°}"),
        ("10 m / 2 s", "{10 m|2 s}"),
        ("1/2 m / 3 s", "{{1|2} m|3 s}"),
        ("x / 10 s", "{x|10 s}"),
        ("60 km/h * 1/2 h", "60 km/h × {1|2} h"),
        ("2²^3", "(2^{2})^{3}"),
        ("x / 10", "{x|10}"),
        ("1/2 pi", "{1|2} π"),
        ("1 / 2pi", "{1|2π}"),
        ("1/2pi", "1/2pi"),
        ("a/b/c", "{{a|b}|c}"),
        ("2^(1/4)", "2^{{1|4}}"),
        ("2^3 m", "2^{3} m"),
        ("(x + 1)^2", "(x + 1)^{2}"),
        ("x²", "x^{2}"),
        ("sqrt(x + 1)/2", "{√[x + 1]|2}"),
        ("root(5, 7) sin(1)^2", "7√[5] sin(1)^{2}"),
        ("√(2 + √3)", "√[2 + √[3]]"),
        ("2∛5 + 1/∜(x + 1)", "23√[5] + {1|4√[x + 1]}"),
        ("|x - 1|", "|x − 1|"),
        ("5 kg*m/s^2", "5 kg·m/s^{2}"),
        ("60 mph * 30 min to km", "60 mph × 30 min to km"),
        ("x = 3/4", "x = {3|4}"),
        ("30°", "30°"),
        ("20 °C", "20 °C"),
        ("(100·2^(1/4))%", "(100·2^{{1|4}})%"),
        ("96 1752/3125 km/h", "96{1752|3125} km/h"),
        ("-2 1/3 + 1", "−2{1|3} + 1"),
        ("33 1/3%", "33{1|3}%"),
        ("1 2/3 / 4", "{1{2|3}|4}"),
        ("π 2", "π 2"),
        ("(1 + 2)3", "(1 + 2) 3"),
        ("1/π 2", "{1|π} 2"),
        ("2 3", "2 3"),
        ("1.23…×10^-7 rad", "1.23…×10^{−7} rad"),
        ("≈ 0.5…", "≈ 0.5…"),
        ("0.1(6)", "0.1(6)"),
        ("log(8, 2)", "log(8, 2)"),
        ("pH 7", "pH 7"),
        // Not a calculation, so left alone.
        ("can't be worked out: too hard", "can't be worked out: too hard"),
        ("2 +", "2 +"),
        ("1/(2", "1/(2"),
    ] {
        assert_eq!(sketch(&Layout::read(text)), want, "{text}");
    }
}

/// Both what was typed and every exact form of the answer.
#[test]
fn layouts_mean_what_the_text_does() {
    let none = Vars::new();
    for text in [
        "1/2 + 2√2",
        "pi 2 e 3",
        "(1 + 2)3^2",
        "2²^3",
        "1 / 2pi",
        "6 / 2(1 + 2)",
        "60 km/h * 1/2 h",
        "sqrt(4) 3 1/2 + 3! 2",
        "|2 - 5| 3/7",
        "3² 2",
        "2 1/3 - 1 1/2",
        "3 * 1 2/3 / 4",
        "33 1/3%",
        "-1 2/3 m",
        "-2^2/3*5/7",
        "2/3/5",
        "1/2 pi",
        "2^3^2/7",
        "-(1 - 3)^2/5",
        "10 km / 2 m/s",
        "1/2 m",
        "(1/3) km",
        "1/2 m / 3 s",
        "60 km * 2 / 5 h",
        "6/s/2 m",
        "(10 m) / 2 s",
        "|10 m| / 2 s",
        "sin(30°)/2 m",
        "asin(1)/2 s",
        "50%/2 m",
        "pi/2/3 m",
        "2 * 3/4 m",
        "1/(2 s) m",
        "10/s/s",
        "1 / 2°",
        "360 / 2°/s",
        "1/2 deg",
        "1 / 2m/s",
        "1/2 / 3m",
        "1/2 %",
        "1 / 2%",
        "1/2 °",
        "1 / sqrt(4)m",
        "10m/2s",
        "2 / 4 * 1/2 m",
        "sin(30°) / 2m",
        "asin(1)/2 m",
        "10/s/s to /s/s",
        "6/s*m",
        "6/kg K",
        "6/m/s to /m/s",
        "5 kg m/s^2 * 3 s",
        "7 mod 4 / 3",
        "3!^2/5",
        "sqrt(2)^3/cbrt(5)",
        "root(5, 7) sin(1)^2/ln(3)",
        "|1/3 - 2| pi/2",
        "asin(1/3) to deg",
        "cos(pi/7) + cos(3pi/7)",
        "20% * 5",
        "(1/3) °C",
        "2 W to dBm",
        "59 mV/ΔpH * (pH 7 - pH 4)",
        "7 semitone to frequency_ratio",
        "3 J/(kg K)",
        "sqrt(5 m)",
        "1e-9 m",
        "2^-3 + 5^(1/3)",
        "7∛5 + ∜(2pi)/root(3, 5)",
        "e^-pi sin(1) + e^(-1/4)",
        "e^(-1/2)/(1 + e)",
        "-1/3 - -2/5",
        "2(3 + 4)/5",
        "5 m^2/s^-1",
        "x² + 1".replace('x', "3").as_str(),
        "30°/7",
        "1 GiB/3",
    ] {
        let answer = evaluate(text, &none).unwrap_or_else(|e| panic!("{text}: {e}"));
        let decimal = |text: &str, context: &str| {
            let answer = evaluate(text, &none).unwrap_or_else(|e| panic!("{context}: {text}: {e}"));
            answer.views(30).pop().unwrap().text
        };
        assert_eq!(decimal(&write(&Layout::read(text)), text), decimal(text, text), "{text}");
        for view in answer.views(12) {
            let layout = Layout::read(&view.input);
            assert!(!matches!(layout, Layout::Text(_)) || !view.input.contains(['/', '^', '√']), "not read: {}", view.input);
            let context = format!("{text}: {}", view.input);
            assert_eq!(decimal(&write(&layout), &context), decimal(&view.input, &context), "{context}");
            // Repeating digits are in brackets, but aren't multiplied.
            if view.is_exact() && view.form != Form::RepeatingDecimal {
                assert_eq!(decimal(&write(&view.layout), &context), decimal(&view.input, &context), "{context}");
            }
        }
    }
}

#[test]
fn answers_are_one_fraction() {
    let views = evaluate("14/5", &Vars::new()).unwrap().views(12);
    let factors = views.iter().find(|v| v.form == Form::PrimeFactors).unwrap();
    assert_eq!(factors.text, "2·7/5");
    assert!(matches!(factors.layout, Layout::Fraction(..)));
}

#[test]
fn deep_nesting_is_left_as_text() {
    let nested = "1 / (".repeat(30) + "1" + &")m".repeat(30);
    assert_ne!(Layout::read(&nested), Layout::Text(nested.clone()));
    for text in ["(".repeat(5_000) + "1" + &")".repeat(5_000), "√".repeat(5_000) + "2", "2^".repeat(5_000) + "2"] {
        assert_eq!(Layout::read(&text), Layout::Text(text.clone()));
    }
}
