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
    let mut folders = vec![concat!(env!("CARGO_MANIFEST_DIR"), "/src").into()];
    let (mut asking, mut read) = (Vec::new(), Vec::new());
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir::<std::path::PathBuf>(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let name = path.file_name().unwrap().to_owned();
            if text.contains("Instant") || text.contains("SystemTime") {
                asking.push(name.clone());
            }
            read.push(name);
        }
    }
    assert!(read.contains(&"force.rs".into()), "folders are read too");
    assert_eq!(asking, ["watch.rs"]);
}
