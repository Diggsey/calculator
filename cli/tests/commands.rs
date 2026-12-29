use std::io::Write;
use std::process::{Command, Stdio};

/// What it prints, what it says went wrong, and whether it succeeded.
fn calc(arguments: &[&str], input: &[u8]) -> (String, String, bool) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_calc"));
    let command = command.args(arguments).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap().replace("\r\n", "\n");
    (text(out.stdout), text(out.stderr), out.status.success())
}

#[test]
fn expressions_as_arguments() {
    assert_eq!(calc(&["1/3 + 1", "ans * 3", "-2+3", "--5+3"], b"").0, "1 1/3\n4\n1\n8\n");
    assert_eq!(calc(&["--", "--5+3"], b"").0, "8\n");
    let (_, error, ok) = calc(&["--nothing"], b"");
    assert!(error.contains("unknown option --nothing") && !ok);
    assert!(!calc(&["-d", "0", "1"], b"").2);
}

#[test]
fn lines_from_a_pipe() {
    // A mark at the start, both kinds of line ending, and a line that isn't text.
    let (out, error, ok) = calc(&[], b"\xef\xbb\xbfx = 2\r\n\n\xff\xfe\nx + 1");
    assert_eq!((out.as_str(), error.as_str(), ok), ("2\n3\n", "error: line 3 isn't UTF-8 text\n", false));
}

#[test]
fn deep_and_long_input() {
    let brackets = format!("{}1{}", "(".repeat(99), ")".repeat(99));
    assert_eq!(calc(&[&brackets, "sqrt(1.01^10001)", "tan(1 + 20°)"], b"").0, "1\n√((101/100)^10001)\ntan(1 + π/9)\n");
}
