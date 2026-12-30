use std::process::Command;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_thien-ky"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn real_entry_declares_unsupported_capabilities() {
    let out = run(&["capabilities"]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    for value in ["notation=true", "rules=false", "engine=false", "ui=false"] {
        assert!(text.contains(value));
    }
}

#[test]
fn real_entry_accepts_syntax_and_rejects_invalid() {
    let out = run(&["parse-move", "a7a8n"]);
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim(),
        "a7a8n (syntax only)"
    );
    assert_eq!(run(&["parse-move", "z7a8n"]).status.code(), Some(2));
    assert_eq!(run(&["go"]).status.code(), Some(2));
}
