use engine::{Error, Form, Vars, evaluate};

/// The simplest form, but as a fraction rather than a mixed number or a decimal.
fn shown(text: &str) -> String {
    let mut views = evaluate(text, &Vars::new()).unwrap_or_else(|e| panic!("{text}: {e}")).views(12);
    let fraction = views.iter().position(|v| v.form == Form::Fraction);
    views.swap_remove(fraction.unwrap_or(0)).text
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
        ("1/2 m", "(1/2) m"),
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
    let units = |text: &str| -> Vec<String> { evaluate(text, &Vars::new()).unwrap().units().map(|u| u.to_string()).collect() };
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
                if [Form::Decimal, Form::RepeatingDecimal].contains(&view.form) {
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

#[test]
fn angles() {
    check(&[
        ("asin(1/2)", "(π/6) rad"),
        ("asin(1/2) to deg", "30°"),
        ("sin(asin(1/3))", "1/3"),
        ("180° + pi rad", "360°"),
        ("180° + pi", "360°"),
        ("pi + 180°", "360°"),
        ("400° mod 360°", "40°"),
        // An angle stands for a number wherever one is needed.
        ("ln(asin(1/2))", "ln(π/6)"),
        ("ln(30°)", "ln(π/6)"),
        ("2^(1 rad)", "2"),
        ("sqrt(4 rad^2)", "2 rad"),
        ("180° / (1 turn)", "1/2"),
        ("cos(60°) m", "(1/2) m"),
        ("asin(1/2) m", "(π/6) m"),
        ("30 deg m", "30°·m"),
        // In a larger unit, radians stay until they are taken out.
        ("2 m * 3 rad", "6 m·rad"),
        ("2 m * 3 rad to m", "6 m"),
        ("6 m to m rad", "6 m·rad"),
        ("5 N m / (1 rad) to J", "5 J"),
        ("4 rad / 2 s", "2 rad/s"),
        ("1 cd * 2 sr", "2 lm"),
    ]);
}

#[test]
fn hertz_are_per_second() {
    check(&[
        ("2 to rad", "2 rad"),
        ("2 /s to rad/s", "2 rad/s"),
        ("2 Hz to rad/s", "2 rad/s"),
        ("(2 Hz * 1 m) / (1 m) to rad/s", "2 rad/s"),
        ("sqrt((2 Hz)^2) to rad/s", "2 rad/s"),
        ("2 rad/s to Hz", "2 Hz"),
        ("1 / (50 Hz) to ms", "20 ms"),
        // Only a turn is 2π.
        ("1 turn to rad", "2π rad"),
        ("1 turn/s to rad/s", "2π rad/s"),
        ("50 Hz * 1 turn to rad/s", "100π rad/s"),
        ("60 rpm to turn/s", "1 turn/s"),
        ("100pi rad/s / 1 turn to Hz", "50 Hz"),
        ("60 rpm * 1 min to turn", "60 turn"),
        ("1 rad/s to /s", "1 /s"),
    ]);
    assert_eq!(unit_error("1 Hz + 1 rad/s"), "can't add frequency (Hz) and an angular velocity (rad/s)");
    unit_error("5 Bq to rpm");
}

#[test]
fn ratios() {
    check(&[
        ("20% + 5%", "25%"),
        ("100% - 20%", "80%"),
        ("1 + 5%", "21/20"),
        ("20% * 5 m", "1 m"),
        ("(50%)^2", "1/4"),
        ("ln(50%)", "-ln(2)"),
        ("0.2 to %", "20%"),
        ("1/4 to %", "25%"),
        ("5% to ppm", "50000 ppm"),
        ("50% mod 0.3", "20%"),
        ("4 m / (5 m) to %", "80%"),
    ]);
    unit_error("5 m to %");
}

#[test]
fn information() {
    check(&[
        ("10 MB/s * 5 s", "50 MB"),
        ("1 GiB to MiB", "1024 MiB"),
        ("1 KiB to bit", "8192 bit"),
        ("100 Mbit/s to MB/s", "(25/2) MB/s"),
    ]);
    assert_eq!(unit_error("5 MB + 1"), "can't add an amount of information (MB) and a plain number");
    assert!(evaluate("5 Kim", &Vars::new()).is_err());
}

#[test]
fn units_from_outside_the_si() {
    check(&[
        ("5 min", "5 min"),
        ("min(2 h, 90 min)", "(3/2) h"),
        ("5 h to min", "300 min"),
        ("60 km/h * 30 min", "30 km"),
        ("12 in to ft", "1 ft"),
        ("1 mi to yd", "1760 yd"),
        ("1 mi/h to mph", "1 mph"),
        ("1 nmi/h to kn", "1 kn"),
        ("1 lbf/in^2 to psi", "1 psi"),
        ("550 ft lbf/s to hp", "1 hp"),
        ("16 oz to lb", "1 lb"),
        ("14 lb to st", "1 st"),
        ("8 pt_uk to gal_uk", "1 gal_uk"),
        ("231 in^3 to gal_us", "1 gal_us"),
        ("4840 yd^2 to acre", "1 acre"),
        ("1 L to cm^3", "1000 cm^3"),
        ("1 kWh to MJ", "(18/5) MJ"),
        ("1 atm to Pa", "101325 Pa"),
        ("1 eV / (1 C) to V", "(801088317/5000000000000000000000000000) V"),
        // Products of SI units don't turn into any of these.
        ("10 m * 20 m", "200 m^2"),
        ("6 m / 2 s", "3 m/s"),
    ]);
    let error = evaluate("5 km in m", &Vars::new()).unwrap_err().to_string();
    assert!(error.contains("use 'to' to convert"), "{error}");
    for text in ["5 kmin", "5 kft", "5 m°C", "in m"] {
        assert!(evaluate(text, &Vars::new()).is_err(), "{text}");
    }
    for text in ["m^999999999", "5 km^999999999", "(5 km)^100000", "(km^900)^900", "m^(1/99999)"] {
        assert_eq!(evaluate(text, &Vars::new()).unwrap_err(), Error::TooLarge, "{text}");
    }
}

#[test]
fn rounding_needs_a_unit() {
    let error = unit_error("round(2.6 km)");
    assert_eq!(error, "round would depend on the unit, so write round(x / (1 km)) * 1 km");
    check(&[("round(2.6 km / (1 km)) * 1 km", "3 km"), ("round(12.5% / (1 %)) * 1 %", "13/100")]);
    unit_error("round(12.5%)");
}

/// Whatever is offered works, and converting back gives what it came from.
#[test]
fn every_unit_offered_can_be_used() {
    let none = Vars::new();
    for table in engine::units::UNITS {
        let start = format!("3 {}", table.symbol);
        let answer = evaluate(&start, &none).unwrap_or_else(|e| panic!("{start}: {e}"));
        for (i, unit) in answer.units().enumerate() {
            answer.views_in(i, 12).unwrap_or_else(|e| panic!("{start} in {unit}: {e}"));
            let unit = unit.to_string();
            if !unit.is_empty() {
                let back = format!("({start} to {unit}) to {}", table.symbol);
                let back = evaluate(&back, &none).unwrap_or_else(|e| panic!("{back}: {e}")).simplest();
                assert_eq!(back, answer.simplest(), "{start} to {unit}");
            }
        }
    }
}

#[test]
fn temperatures() {
    check(&[
        ("20 °C to °F", "68 °F"),
        ("-40 °C to °F", "-40 °F"),
        ("20 degC to degF", "68 °F"),
        ("0 °C to K", "(5463/20) K"),
        ("0 K to °F", "(-45967/100) °F"),
        ("5 Δ°C to K", "5 K"),
        ("9 Δ°F to Δ°C", "5 Δ°C"),
        ("25 °C - 20 °C", "5 Δ°C"),
        ("25 °C - 41 °F", "20 Δ°C"),
        ("-5 °C + 3 Δ°C", "-2 °C"),
        ("3 Δ°C + 20 °C", "23 °C"),
        ("20 °C + 5 K", "25 °C"),
        // What is added and taken away can come in any order.
        ("20 °C + 30 °C - 10 °C", "40 °C"),
        ("mean(20 °C, 50 °F)", "15 °C"),
        ("mean(20 °C, 50 °F) to °F", "59 °F"),
        ("max(20 °C, 70 °F) to °F", "70 °F"),
        ("5 J/(kg Δ°C) * 2 kg * 3 K", "30 J"),
        ("2^3 °C", "8 °C"),
        ("-2^2 °C", "-4 °C"),
        ("-273.15 °C to K", "0 K"),
        ("20 °C - 300 °C", "-280 Δ°C"),
        ("-5 K", "-5 K"),
    ]);
    for text in ["-300 °C", "-460 °F", "-5 K to °C", "20 °C - 300 Δ°C", "(-273.15 - 1e-30) °C"] {
        assert!(unit_error(text).contains("below absolute zero"), "{text}");
    }
    for text in [
        "20 °C + 30 °C",
        "300 K - 20 °C",
        "20 °C + 5",
        "2 * 20 °C",
        "20 °C / 2",
        "2 * 1/2 °C",
        "-(20 °C)",
        "abs(-5 °C)",
        "round(20.4 °C)",
        "sqrt(20 °C)",
        "20 °C mod 3 °C",
        "min(20 °C, 300 K)",
        "5 J/(kg °C)",
        "5 Δ°C to °C",
        "20 °C to Δ°C",
        "20 °C to J",
        "mean(20 °C, 5 K)",
    ] {
        unit_error(text);
    }
    assert_eq!(
        unit_error("20 °C + 30 °C"),
        "can't add one temperature reading (°C) to another; add Δ°C, convert to K, or use mean"
    );
}

#[test]
fn averages() {
    check(&[("mean(1, 2, 4)", "7/3"), ("mean(2 km, 500 m)", "(5/4) km"), ("mean(5)", "5"), ("mean(30°, 90°)", "60°")]);
    unit_error("mean(1 m, 1 s)");
}

#[test]
fn gains() {
    check(&[
        ("3 dB + 3 dB", "6 dB"),
        ("3 dB/km * 10 km", "30 dB"),
        ("3 dB / (1 dB)", "3"),
        ("20 dB to power_ratio", "100 power_ratio"),
        ("20 dB to amplitude_ratio", "10 amplitude_ratio"),
        ("100 power_ratio to dB", "20 dB"),
        ("10 amplitude_ratio to dB", "20 dB"),
        ("10 amplitude_ratio to power_ratio", "100 power_ratio"),
        ("100 power_ratio to amplitude_ratio", "10 amplitude_ratio"),
        ("20 dB to Np", "ln(10) Np"),
        ("ln(10) Np to dB", "20 dB"),
        ("0.5 Np to power_ratio", "e power_ratio"),
        ("2 * (3 amplitude_ratio) to power_ratio", "36 power_ratio"),
        ("(2 amplitude_ratio) * (3 amplitude_ratio) to power_ratio", "36 power_ratio"),
        ("1 / (2 amplitude_ratio) to power_ratio", "(1/4) power_ratio"),
        ("(6 amplitude_ratio) / 2 to power_ratio", "9 power_ratio"),
        ("5 V * (20 dB to amplitude_ratio)", "50 V"),
    ]);
    for text in [
        "3 dB * 3 dB",
        "(3 dB)^2",
        "5 dB^2",
        "sqrt(3 dB)",
        "exp(3 dB)",
        "ln(20 dB)",
        "3 dB + 1",
        "100 to dB",
        "20 dB to %",
        "0 power_ratio to dB",
        "2 power_ratio + 3 amplitude_ratio",
    ] {
        unit_error(text);
    }
}

#[test]
fn levels() {
    check(&[
        ("30 dBm to W", "1 W"),
        ("30 dBm to dBW", "0 dBW"),
        ("1 kW to dBm", "60 dBm"),
        ("33 dBm to W to dBm", "33 dBm"),
        ("30 dBm + 3 dB", "33 dBm"),
        ("3 dB + 30 dBm", "33 dBm"),
        ("33 dBm - 0 dBW", "3 dB"),
        ("20 dBV to V", "10 V"),
        ("10 V to dBV", "20 dBV"),
        ("(20 dBm to mW) + (100 mW) to dBm to mW", "200 mW"),
        ("(2 W to dBm) - (1 W to dBm) to power_ratio", "2 power_ratio"),
        ("mean(10 dBm, 20 dBm)", "15 dBm"),
    ]);
    for text in [
        "30 dBm + 30 dBm",
        "30 dBm + 1 W",
        "30 dBm to V",
        "30 dBm to dBV",
        "30 dBm - 3 dBV",
        "30 dBm to dB",
        "3 dB to dBm",
        "0 W to dBm",
        "-1 W to dBm",
        "2 * 30 dBm",
        "-174 dBm/Hz",
        "20 °C + 3 dB",
    ] {
        unit_error(text);
    }
}

#[test]
fn intervals() {
    check(&[
        ("1 octave to cent", "1200 cent"),
        ("7 semitone + 50 cent", "(15/2) semitone"),
        ("1 octave to frequency_ratio", "2 frequency_ratio"),
        ("880 Hz / (440 Hz) to octave", "1 octave"),
        ("1000 to decade", "3 decade"),
        ("8 frequency_ratio to octave", "3 octave"),
        ("440 Hz * (12 semitone to frequency_ratio)", "880 Hz"),
        ("440 Hz * (3 semitone to frequency_ratio)", "440∜2 Hz"),
        ("20 dB/decade * 2 decade", "40 dB"),
        ("6 dB/octave * 3 octave", "18 dB"),
        ("20 dB/decade to dB/octave to dB/decade", "20 dB/decade"),
    ]);
    for text in [
        "1 octave * 1 octave",
        "1 octave + 3 dB",
        "1 octave + 1",
        "0 to octave",
        "100 power_ratio to octave",
        "2 power_ratio to frequency_ratio",
        "1 octave to %",
        "1 octave to Hz",
        "440 Hz + 1 octave",
    ] {
        unit_error(text);
    }
}

#[test]
fn acidity() {
    check(&[
        ("pH 7", "7 pH"),
        ("pH 7.4 - pH 7", "(2/5) ΔpH"),
        ("mean(pH 6, pH 8) to mol/L", "(1/10000000) mol/L"),
        ("7 pH to mol/L", "(1/10000000) mol/L"),
        ("0.01 mol/L to pH", "2 pH"),
        ("1 mmol/L to pH", "3 pH"),
        ("7 pH - 4 pH", "3 ΔpH"),
        ("7 pH - 1 ΔpH", "6 pH"),
        ("7 pH + 1 deltapH", "8 pH"),
        ("59 mV/ΔpH * (7 pH - 4 pH)", "177 mV"),
        ("(3 pH to mol/L) + (3 pH to mol/L) to pH to mol/L", "(1/500) mol/L"),
        ("mean(6 pH, 8 pH)", "7 pH"),
    ]);
    for text in ["7 pH + 7 pH", "2 * 7 pH", "7 pH + 1", "7 pH + 3 dB", "3 ΔpH to pH", "0 mol/L to pH", "7 pH to W"] {
        unit_error(text);
    }
    assert_eq!(
        unit_error("7 pH + 7 pH"),
        "can't add one acidity reading (pH) to another; add ΔpH, convert to mol/L, or use mean"
    );
}

/// What every form in every unit gives to type back in means the same thing.
#[test]
fn everything_shown_can_be_read_back() {
    let none = Vars::new();
    for start in [
        "sqrt(2)/3 to %",
        "2^(1/4) to %",
        "3 semitone to frequency_ratio",
        "asin(1/3) to deg",
        "asin(1/3)",
        "acos(1/3)^2",
        "asin(1/3) / (1 s) to Hz",
        "asin(1/3) m",
        "atan(2) / (3 kg s) to /(kg s)",
        "-1/3 m",
        "7/6",
        "1/3 to %",
        "1/7e9 rad",
        "(1/7e9) °C",
        "1e30/7",
        "-60 mph to km/h",
        "(1 - sqrt(2)) °C",
        "2 W to dBm",
        "(2 pi) °C",
        "(-sqrt(2)) °C",
        "(1/3e9) °C",
        "(-7/3) °F",
        "(1/3) pH",
        "2^(1/3) km/h",
        "3 dB to power_ratio",
        "20 dB/decade",
        "5 Hz",
        "7 MB/s",
    ] {
        let answer = evaluate(start, &none).unwrap_or_else(|e| panic!("{start}: {e}"));
        let unit = answer.units().next().unwrap().to_string();
        for i in 0..answer.units().len() {
            for view in answer.views_in(i, 12).unwrap() {
                if !view.is_exact() {
                    // Still something that can be typed, just not all of it.
                    evaluate(&view.input, &none).unwrap_or_else(|e| panic!("{start}: {}: {e}", view.input));
                    continue;
                }
                let text = if unit.is_empty() { view.input } else { format!("{} to {unit}", view.input) };
                let again = evaluate(&text, &none).unwrap_or_else(|e| panic!("{start}: {text}: {e}"));
                let decimal = |a: &engine::Answer| a.views(30).pop().unwrap().text;
                assert_eq!(decimal(&again), decimal(&answer), "{start}: {text}");
            }
        }
    }
}

#[test]
fn mixed_numbers() {
    let first = |text: &str| evaluate(text, &Vars::new()).unwrap_or_else(|e| panic!("{text}: {e}")).simplest();
    for (text, want) in [
        ("7/3", "2 1/3"),
        ("-7/3", "-2 1/3"),
        ("2/3", "2/3"),
        ("6/3", "2"),
        ("60 mph to km/h", "96 1752/3125 km/h"),
        ("4/3 to %", "133 1/3%"),
        ("0 °C to K", "273.15 K"),
        // Only when it is the whole of the answer.
        ("7/3 + sqrt(2)", "7/3 + √2"),
        ("7pi/3", "7π/3"),
        // They can be typed too, and a unit after one belongs to all of it.
        ("1 2/3", "1 2/3"),
        ("1 2/3 m", "1 2/3 m"),
        ("-1 2/3 °C", "-1 2/3 °C"),
        ("3 * 1 2/3", "5"),
        ("2 1/2 - 1 1/2", "1"),
        ("33 1/3% * 3", "1"),
        ("5 1/3 mod 2", "1 1/3"),
        ("1 1/3 / 4", "1/3"),
        ("(1 1/3)^2", "1 7/9"),
        ("7 /(3 s)", "2 1/3 /s"),
    ] {
        assert_eq!(first(text), want, "{text}");
    }
    for text in ["1 2/3^2", "1 2/3!", "1 2/3²", "2/1 2/3", "√1 2/3", "1 3/2", "1 2", "1.5 2/3", "2^1 2/3", "1 2 3/4"] {
        assert!(evaluate(text, &Vars::new()).is_err(), "{text}");
    }
}

#[test]
fn short_decimals() {
    for (text, want) in [
        ("1/2", "0.5"),
        ("-1/20", "-0.05"),
        ("193/2", "96.5"),
        ("7/4 km", "1.75 km"),
        ("(7/4) km", "1.75 km"),
        ("1/8", "1/8"),
        ("9/8", "1 1/8"),
        ("1/3", "1/3"),
        ("5/2 + 1/2", "3"),
        ("0.01", "0.01"),
        ("0.001", "1/1000"),
        ("90 min to h", "1.5 h"),
        ("20 °C to K", "293.15 K"),
        ("1/2 + sqrt(2)", "1/2 + √2"),
    ] {
        assert_eq!(evaluate(text, &Vars::new()).unwrap().simplest(), want, "{text}");
    }
    let labels = |text: &str| -> Vec<_> {
        evaluate(text, &Vars::new()).unwrap().views(12).into_iter().map(|v| (v.label(), v.number)).collect()
    };
    let owned = |views: &[(&'static str, &str)]| -> Vec<_> { views.iter().map(|(a, b)| (*a, b.to_string())).collect() };
    assert_eq!(labels("5/2"), owned(&[("simplest", "2.5"), ("mixed number", "2 1/2"), ("fraction", "5/2")]));
    assert_eq!(labels("1/2"), owned(&[("simplest", "0.5"), ("fraction", "1/2")]));
}

#[test]
fn numbers_after_values_multiply() {
    for (text, want) in [
        ("pi 2", "2π"),
        ("2 e 3", "6·e"),
        ("(1 + 2)3", "9"),
        ("(2 m) 3", "6 m"),
        ("sqrt(4) 3", "6"),
        ("3! 2", "12"),
        ("3² 2", "18"),
        ("|2 - 4| 3", "6"),
        ("|2 (1) 3|", "6"),
        ("e 1 1/2", "3·e/2"),
        ("1/pi 2", "2/π"),
        ("2^pi 3", "3·2^π"),
        ("pi 2 m", "2π m"),
    ] {
        assert_eq!(shown(text), want, "{text}");
    }
    for text in ["2 3", "6 ft 2 in", "5 km 3", "5 m² 3", "30° 2", "2^3 4", "√2 3"] {
        assert!(evaluate(text, &Vars::new()).is_err(), "{text}");
    }
}

#[test]
fn units_to_choose_from() {
    let groups = engine::units::groups();
    let find = |name: &str| groups.iter().find(|g| g.measures == name).unwrap_or_else(|| panic!("{name}")).units.clone();
    assert_eq!(find("speed"), ["m/s", "mph", "kn", "km/h"]);
    assert_eq!(find("acceleration"), ["m/s²"]);
    assert_eq!(find("force"), ["N", "kN", "mN", "lbf"]);
    let all: Vec<String> = groups.into_iter().flat_map(|g| g.units).collect();
    for unit in engine::units::UNITS {
        assert!(all.iter().any(|u| u.ends_with(unit.symbol)), "{} is missing", unit.symbol);
    }
    for (i, unit) in all.iter().enumerate() {
        assert!(!all[..i].contains(unit), "{unit} is there twice");
        // The scale for acidity goes first.
        let text = if unit == "pH" { "pH 3".into() } else { format!("3 {unit}") };
        assert!(evaluate(&text, &Vars::new()).is_ok(), "{text}");
    }
}

#[test]
fn dividing_by_units_goes_from_left_to_right() {
    for (text, same) in [
        ("6/s/s", "6/s^2"),
        ("6 / s / h", "6/(s h)"),
        ("6/m/s", "6/(m s)"),
        ("(6)/s/s", "6/s^2"),
        ("6/s*m", "6 m/s"),
        ("6/2/s*m", "3 m/s"),
        ("6 m/s/s", "6 m/s^2"),
        ("6/(m/s)", "6 s/m"),
        ("6/kg K", "6/(kg K)"),
        ("6/s/2", "3/s"),
        ("km/h/s", "1 km/(h s)"),
    ] {
        let ratio = evaluate(&format!("({text})/({same})"), &Vars::new()).unwrap();
        assert_eq!(ratio.simplest(), "1", "{text}");
    }
    assert!(evaluate("6 /s to /s/s", &Vars::new()).is_err());
    assert!(evaluate("6/s/s to /s/s", &Vars::new()).is_ok());
}

#[test]
fn division_goes_before_a_unit() {
    let vars = |text: &str| Vars::from([("x".to_string(), evaluate(text, &Vars::new()).unwrap().quantity(0).unwrap())]);
    let check = |text: &str, same: &str, x: &str| {
        let ratio = evaluate(&format!("({text})/({same})"), &vars(x)).unwrap_or_else(|e| panic!("{text}: {e}"));
        assert_eq!(ratio.simplest(), "1", "{text}");
    };
    for (text, same) in [
        ("1/2 m", "(1/2) m"),
        ("1/2 m/s", "(1/2) (m/s)"),
        ("-1/2 m/s", "-(1/2) (m/s)"),
        ("1/2/5 m^2", "(1/10) (m^2)"),
        ("3 * 1/2 m", "(3/2) m"),
        ("pi/2 rad", "90°"),
        ("sqrt(2)/2 m", "(sqrt(2)/2) m"),
        ("(7 mod 4)/5 m", "(3/5) m"),
        ("3 m + 1/2 m", "(7/2) m"),
        // A unit goes with the number before it.
        ("10 m / 2 s", "5 m/s"),
        ("1/2 m / 3 s", "(1/6) m/s"),
        ("60 km * 2 / 5 h", "24 km/h"),
        ("(10 m) / 2 s", "5 m/s"),
        ("|10 m| / 2 s", "5 m/s"),
        ("sqrt(4 m^2) / 2 s", "1 m/s"),
        ("6/s/2 m", "3/(s m)"),
        ("1/(2 m)", "0.5 /m"),
        ("60 km/h * 1/2 h", "30 km"),
        ("5 N * 1/2 m", "2.5 J"),
        ("60 J / 2 kg / K", "30 J/(kg K)"),
        ("100 m / 5 s * kg", "20 m kg/s"),
        ("100 m / 5 s / kg", "20 m/(s kg)"),
        ("10 km / 2 m/s", "5000 s"),
        ("1 / 2 m", "1/(2 m)"),
        // Things written together stay together.
        ("1 / 2m", "1/(2 m)"),
        ("1 / 2m/s", "1/(2 m/s)"),
        ("6 / 2/3 * 1 m", "1 m"),
        ("1/2 / 3m", "1/(6 m)"),
        ("2 / 4 * 1/2 m", "(1/4) m"),
        ("1 / sqrt(4)m", "1/(2 m)"),
        ("1/2 %", "(1/2)%"),
        ("1 / 2%", "1/(2%)"),
        ("1/2 °", "(1/2)°"),
        ("1 / 2°", "1/(2°)"),
        ("10 m/2 s", "5 m/s"),
        ("10m/2s", "5 m/s"),
        ("1 / 2 pi", "pi/2"),
        ("1 / 2pi", "1/(2 pi)"),
        ("1 / 2x", "1/2"),
        ("6 / 2(1 + 2)", "1"),
        ("2pi/3 m", "(2 pi/3) m"),
        ("6 / 2/3", "1"),
        ("7 mod 4/3", "1"),
        ("1 / 5%^2", "400"),
        ("360 / 2°/s", "360/(2 °/s)"),
        ("100/5 %", "20%"),
        ("100 / 5%", "2000"),
        ("1/2 deg", "(1/2)°"),
        ("1/2 °C - 0 °C", "0.5 Δ°C"),
    ] {
        check(text, same, "1");
    }
    for text in [
        "1/2°",
        "1/2%",
        "100/5%",
        "1/2°/s",
        "1/2m",
        "1/2/3m",
        "1 / 2/3 m",
        "7 mod 4/5 m",
        "1/2°C",
        "1/2km/h",
        "x/2s",
        "1/2pi",
        "1/2x",
        "6/2(1 + 2)",
    ] {
        let e = evaluate(text, &vars("3")).err().unwrap_or_else(|| panic!("{text} was accepted")).to_string();
        assert!(e.starts_with("it isn't clear what "), "{text}: {e}");
    }
    // What is stored makes no difference to how it is read.
    for (x, over, whole) in [("100 m", "10 m/s", "10 m s"), ("100", "10 /s", "10 s")] {
        check("x / 10 s", over, x);
        check("x/10 s", whole, x);
    }
    assert_eq!(evaluate("1/2 °C to K", &Vars::new()).unwrap().simplest(), "273.65 K");
}

#[test]
fn abbreviations_that_are_not_units() {
    let error = |text: &str| evaluate(text, &Vars::new()).unwrap_err().to_string();
    assert_eq!(error("2 pt"), "there is more than one 'pt': use pt_uk or pt_us");
    assert_eq!(error("2 gal"), "there is more than one 'gal': use gal_uk or gal_us");
    assert!(error("3 ct").contains("ct"));
    assert_eq!(evaluate("3 Mt to kg", &Vars::new()).unwrap().simplest(), "3000000000 kg");
}

#[test]
fn every_form_reads_back_in_its_unit() {
    for text in ["asin(1/3) ln(1234567)", "asin(1/3) ln(5) to °", "1e6 J * (ln(2) m/s)", "asin(1/3) sqrt(2) / (1 s)"] {
        let answer = evaluate(text, &Vars::new()).unwrap();
        for view in answer.views(12).iter().filter(|v| v.is_exact()) {
            let again = evaluate(&format!("({}) / ({text})", view.input), &Vars::new());
            assert_eq!(again.unwrap_or_else(|e| panic!("{}: {e}", view.input)).simplest(), "1", "{text} as {}", view.input);
        }
    }
}

#[test]
fn asking_for_too_much() {
    let answer = evaluate("(1/3) km", &Vars::new()).unwrap();
    let missing = answer.units().len();
    assert!(answer.views_in(missing, 12).is_err() && answer.quantity(missing).is_err());
    let decimal = |digits| answer.views(digits).pop().unwrap().text;
    assert_eq!(decimal(usize::MAX), decimal(engine::MAX_DIGITS));
}

/// asin(3/5), acos(4/5) and atan(3/4) are equal and as simple as each other, so it takes a
/// fixed preference to always show the same one, whichever was typed.
#[test]
fn equally_simple_angles_are_always_written_the_same_way() {
    let shown = |text| {
        let answer = evaluate(text, &Vars::new()).unwrap();
        let simplest = |i| answer.views_in(i, 12).unwrap().swap_remove(0).input;
        (0..answer.units().len()).map(simplest).collect::<Vec<_>>()
    };
    let want = shown("asin(3/5)");
    assert_eq!(want[0], "asin(3/5) rad");
    for text in ["acos(4/5)", "atan(3/4)", "2atan(1/3)"] {
        assert_eq!(shown(text), want, "{text}");
    }
}
