#![cfg(unix)]

use std::{
    io::Write as _,
    process::{Command, Output, Stdio},
};

fn voyager(arguments: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_voyager"))
        .args(arguments)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn send_with_a_dash_takes_the_entry_from_standard_input() {
    for (input, reason) in [
        (&b"{\"plan\":\"p\"}"[..], "missing field `kind`"),
        (b"{\"kind\":\"finish\",\"plan\":\"\xff\"}", "UTF-8"),
        (
            b"{\"kind\":\"finish\",\"plan\":\"isaac's\"}",
            "HC_SESSION is unset",
        ),
    ] {
        let output = voyager(&["send", "-"], input);
        let told = String::from_utf8(output.stderr).unwrap();
        assert_eq!(output.status.code(), Some(1));
        assert!(told.contains(reason), "{told}");
    }
}

#[test]
fn send_and_agents_answer_help_with_the_usage() {
    for word in ["send", "agents"] {
        let output = voyager(&[word, "--help"], b"");
        let told = String::from_utf8(output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(0), "{word}");
        assert!(told.starts_with("Usage: voyager status"), "{told}");
    }
}
