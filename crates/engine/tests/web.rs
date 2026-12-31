//! What a browser needs. Here on a system with a clock and threads; how to run the
//! same checks as WebAssembly is told in `examples/web.mjs`.
#[path = "../examples/web.rs"]
#[allow(dead_code)]
mod web;

/// In a file of its own, for it changes the clock of the whole program.
#[test]
fn the_checks_for_the_browser_hold_here() {
    assert_eq!(web::fingerprint(1), web::SAME, "see `SAME`");
    assert_eq!(web::check(), 0);
}

/// Asking the standard library for the time ends the program in a browser.
#[test]
fn only_one_file_asks_the_system_for_the_time() {
    let source = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut asking = Vec::new();
    for entry in std::fs::read_dir(source).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        if text.contains("Instant") || text.contains("SystemTime") {
            asking.push(path.file_name().unwrap().to_owned());
        }
    }
    assert_eq!(asking, ["watch.rs"]);
}
