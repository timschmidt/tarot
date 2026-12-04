//! Any installed package, or the user, can add a desktop entry.
#![no_main]
#[path = "../../src/apps/exec.rs"]
mod exec;

use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: (&str, &str, Option<&str>)| {
    let (line, name, icon) = input;
    if let Ok(argv) = exec::parse(line, name, icon, "/usr/share/applications/x.desktop") {
        let program = argv.first().expect("a launch has a program");
        assert!(!program.is_empty() && !program.contains('='));
        // Expansion only adds the entry's own name, path and icon, never text
        // out of nowhere, and it cannot grow without bound.
        let added = name.len() + icon.map_or(0, str::len) + 64;
        let total: usize = argv.iter().map(String::len).sum();
        assert!(total <= line.len() * (added + 1));
    }
});
