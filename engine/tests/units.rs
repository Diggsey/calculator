use engine::{Error, Vars, evaluate};

fn shown(text: &str) -> String {
    evaluate(text, &Vars::new()).unwrap_or_else(|e| panic!("{text}: {e}")).simplest()
}

fn check(cases: &[(&str, &str)]) {
    for (text, want) in cases {
        assert_eq!(shown(text), *want, "{text}");
    }
}

fn unit_error(text: &str) -> String {
    match evaluate(text, &Vars::new()) {
        Err(Error::Units(message)) => message,
        other => panic!("{text}: {other:?}"),
    }
}

#[test]
fn arithmetic() {
    check(&[
        ("5 km", "5 km"),
        ("2 km + 5 m", "(401/200) km"),
        ("5 m + 2 km", "2005 m"),
        ("3 * 2 m", "6 m"),
        ("2 m * 3 m", "6 m^2"),
        ("6 m / 2 m", "3"),
        ("-5 m", "-5 m"),
        ("1 kg - 1000 g", "0 kg"),
        ("sqrt(2) m * sqrt(2) m", "2 m^2"),
        ("sqrt(4 m^2)", "2 m"),
        ("cbrt(8 cm^3)", "2 cm"),
        ("root(16 m^4, 4)", "2 m"),
        ("(2 m)^3", "8 m^3"),
        ("(9 m^2)^(1/2)", "3 m"),
        ("|-3 m|", "3 m"),
        ("max(1 km, 1500 m)", "(3/2) km"),
        ("7 m mod 3 m", "1 m"),
        ("sign(-3 m)", "-1"),
        ("ln(5 m / (1 m))", "ln(5)"),
        ("sin(pi m / (6 m))", "1/2"),
        ("2^(6 m / (2 m))", "8"),
    ]);
}

#[test]
fn units_bind_to_the_number_before() {
    check(&[
        ("10 m / 2 s", "5 m/s"),
        ("10 km / 2 m/s to s", "5000 s"),
        ("3 m^2", "3 m^2"),
        ("3 m²", "3 m^2"),
        ("2^3 m", "8 m"),
        ("2 pi m", "2π m"),
        ("1/2 m", "(1/2) /m"),
        ("(1/2) m", "(1/2) m"),
        ("10 J/(kg K)", "10 J/(kg·K)"),
        ("10 J/kg/K", "10 J/(kg·K)"),
        ("5 kg·m/s²", "5 kg·m/s^2"),
        ("5 m (2 + 1)", "15 m"),
        ("5 m s^-1", "5 m/s"),
        ("2 / s", "2 /s"),
        ("5 cd", "5 cd"),
        ("5 dam", "5 dam"),
        ("5 um + 5 μm", "10 µm"),
        ("2 ohm", "2 Ω"),
    ]);
}

#[test]
fn combinations_with_names() {
    check(&[
        ("5 kg * 2 m/s^2", "10 N"),
        ("5 N * 2 m", "10 J"),
        ("10 J / 2 N", "5 m"),
        ("2 V * 3 A", "6 W"),
        ("6 V / 2 A", "3 Ω"),
        ("2 km * 3 m", "(3/500) km^2"),
        ("sqrt(4 J / 1 kg)", "2 m/s"),
        ("5 /s", "5 /s"),
    ]);
}

#[test]
fn conversions() {
    check(&[
        ("5 km to m", "5000 m"),
        ("2 km + 5 m to cm", "200500 cm"),
        ("5 km to m to mm", "5000000 mm"),
        ("(5 km to m) + 1 km", "6000 m"),
        ("10 N to kg m/s^2", "10 kg·m/s^2"),
        ("5 Hz to /s", "5 /s"),
        ("5 Hz to 1/s", "5 /s"),
        ("5 /s to Hz", "5 Hz"),
        ("sqrt(2) km to m", "1000√2 m"),
    ]);
    assert_eq!(unit_error("5 km to s"), "can't convert a length (km) to a time (s)");
    assert_eq!(unit_error("5 to m"), "can't convert a plain number to a length (m)");
    for text in ["5 m to", "5 m to 3", "to m", "5 to to m"] {
        assert!(matches!(evaluate(text, &Vars::new()), Err(Error::Parse(_))), "{text}");
    }
}

#[test]
fn what_cannot_be_combined() {
    assert_eq!(unit_error("5 m + 3 s"), "can't add a length (m) and a time (s)");
    assert_eq!(unit_error("5 m + 3"), "can't add a length (m) and a plain number");
    assert_eq!(unit_error("5 Hz + 3 Bq"), "can't add frequency (Hz) and radioactivity (Bq)");
    assert_eq!(unit_error("ln(5 m)"), "ln needs a plain number, not a length (m)");
    assert_eq!(unit_error("2^(3 s)"), "a power has to be a plain number, not a time (s)");
    assert_eq!(unit_error("max(1 m, 1 s)"), "can't compare a length (m) and a time (s)");
    for text in ["(2 m)^pi", "(3 m)!", "round(2.5 m)", "gcd(4 m, 6 m)", "root(8 m, 3 s)", "m^sqrt(2)", "5 m mod 3"] {
        unit_error(text);
    }
    // Something of no stated kind goes with either.
    check(&[("5 Hz + 3 /s", "8 Hz"), ("3 /s + 5 Bq", "8 /s")]);
    assert_eq!(evaluate("1/(1 km - 1000 m)", &Vars::new()).unwrap_err(), Error::DivisionByZero);
}

#[test]
fn choosing_a_unit() {
    let units = |text: &str| -> Vec<String> {
        evaluate(text, &Vars::new()).unwrap().units().map(|u| u.to_string()).collect()
    };
    assert_eq!(units("5"), [""]);
    assert_eq!(units("5 cm")[..4], ["cm", "m", "km", "mm"]);
    assert!(units("5 kg * 2 m/s^2").contains(&"kg·m/s^2".into()));
    assert!(units("5 km^2").contains(&"cm^2".into()));
    assert!(units("5 /s").contains(&"Bq".into()));
    // Those of the same kind come before those of others.
    let hertz = units("5 Hz");
    let at = |u: &str| hertz.iter().position(|x| x == u).unwrap();
    assert!(at("kHz") < at("/s") && at("/s") < at("Bq"));
    let answer = evaluate("(1/4) km", &Vars::new()).unwrap();
    let unit = answer.units().position(|u| u.to_string() == "m").unwrap();
    let view = &answer.views_in(unit, 12).unwrap()[0];
    assert_eq!((&*view.text, &*view.number, &*view.unit), ("250 m", "250", "m"));
}

/// Every form in every unit means the same when typed back in.
#[test]
fn every_form_reads_back() {
    let none = Vars::new();
    for text in ["(1/2 + sqrt(2)) km", "sqrt(2)/3 m^2", "5 kg * 2 m/s^2", "pi /s", "-7/3 V/A", "3 J/(kg K)", "2 (m/s)^(1/2)"] {
        let answer = evaluate(text, &none).unwrap();
        for unit in 0..answer.units().len() {
            for view in answer.views_in(unit, 12).unwrap() {
                if ["decimal", "mixed number", "repeating decimal"].contains(&view.label) {
                    continue;
                }
                let gap = format!("({}) - ({text})", view.text);
                let value = evaluate(&gap, &none).unwrap_or_else(|e| panic!("{gap}: {e}"));
                assert!(value.simplest().starts_with("0 "), "{gap} = {}", value.simplest());
            }
        }
    }
}

/// Changing the units that something is written in never changes the answer.
#[test]
fn units_never_change_the_answer() {
    let none = Vars::new();
    let sizes = [("m", ["1000 mm", "100 cm", "(1/1000) km"]), ("s", ["1000 ms", "10^6 us", "(1/1000) ks"])];
    let sums = ["(3 m + 2 m) / (4 s)", "sqrt((3 m)^2 + (4 m)^2) / (2 s)", "mod(7 m, 2 m) / (1 s)", "max(2 m, 3 m) / (5 s)"];
    for sum in sums {
        let expected = evaluate(&format!("{sum} to m/s"), &none).unwrap().simplest();
        for i in 0..9 {
            let mut other = sum.to_string();
            for ((unit, ways), way) in sizes.iter().zip([i % 3, i / 3]) {
                other = other.replace(&format!(" {unit}"), &format!(" * ({})", ways[way]));
            }
            assert_eq!(evaluate(&format!("{other} to m/s"), &none).unwrap().simplest(), expected, "{other}");
        }
    }
}

#[test]
fn small_and_large_decimals_that_end() {
    let decimal = |text: &str| evaluate(text, &Vars::new()).unwrap().views(12).pop().unwrap().text;
    for (text, want) in [
        ("-8e-19 m", "-8×10^-19 m"),
        ("5625e-34", "5.625×10^-31"),
        ("5 fm to km", "5×10^-18 km"),
        ("6.02214076e23 /mol", "6.02214076×10^23 /mol"),
        ("1/3e20", "3.33333333333…×10^-21"),
        ("5e-3 m", "0.005 m"),
        ("1234567890123e-30", "1.23456789012…×10^-18"),
    ] {
        assert_eq!(decimal(text), want, "{text}");
    }
}
