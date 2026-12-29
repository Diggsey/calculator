//! What different ways of writing a calculation mean.

mod common;

use common::check;
use engine::{Error, Vars, evaluate};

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
fn what_is_unclear_is_named_in_full() {
    for (text, want) in [
        ("1/2N·m", "it isn't clear what N·m applies to"),
        ("1/2m^2", "it isn't clear what m^2 applies to"),
        ("1/2pi", "it isn't clear what pi applies to"),
        ("1/2sin(1)", "it isn't clear what sin applies to"),
        ("1/2pis", "unknown name 'pis'"),
        ("1/2kg3", "unknown name 'kg3'"),
        ("1/2ans", "there is no previous answer yet"),
    ] {
        let error = evaluate(text, &Vars::new()).unwrap_err().to_string();
        assert!(error.starts_with(want), "{text}: {error}");
    }
}
