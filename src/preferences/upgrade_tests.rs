//! Settings across packages: every older file loads, and going back to an older
//! package or losing power during a write never costs them.
use super::*;
use std::{
    io::{BufRead, BufReader},
    time::Duration,
};

/// One file as each version wrote it. Never change these; add the next one.
const WRITTEN: [&str; 8] = [
    include_str!("../../tests/settings/v1.toml"),
    include_str!("../../tests/settings/v2.toml"),
    include_str!("../../tests/settings/v3.toml"),
    include_str!("../../tests/settings/v4.toml"),
    include_str!("../../tests/settings/v5.toml"),
    include_str!("../../tests/settings/v6.toml"),
    include_str!("../../tests/settings/v7.toml"),
    include_str!("../../tests/settings/v8.toml"),
];

#[test]
fn files_of_every_version_keep_every_choice() {
    for (at, text) in WRITTEN.iter().enumerate() {
        let version = at + 1;
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.toml");
        fs::write(&path, text).unwrap();
        let mut store = Store::load(path.clone());
        assert!(store.saved, "version {version}: {:?}", store.error);
        assert_eq!(fs::read_to_string(&path).unwrap(), *text);
        let found = store.current.clone();
        assert!(found.notifications.dnd && found.notifications.hide_previews);
        assert_eq!(found.display.rotation_locked, version >= 2);
        assert_eq!(found.display.idle.lock_after_seconds == 60, version >= 2);
        assert_eq!(
            found
                .quick_launch
                .as_ref()
                .map_or(0, |f| f.applications.len()),
            if version >= 3 { 2 } else { 0 }
        );
        assert_eq!(
            found.launcher.as_ref().map(|l| l.pages[0].name.as_str()),
            (version >= 4).then_some("Work")
        );
        assert_eq!(found.feedback.notifications, version < 5);
        assert_eq!(found.display.sleep.automatic, version >= 6);
        assert_eq!(found.android.keep_ready, version >= 7);
        assert_eq!(found.buttons_lights.notification_light, version < 7);
        assert_eq!(found.appearance != Default::default(), version >= 8);
        // The first change writes the present version, with everything in it.
        store.replace(found.clone());
        assert!(store.saved, "version {version}: {:?}", store.error);
        assert_eq!(Store::load(path).current, found, "version {version}");
    }
}

#[test]
fn a_newer_file_is_used_as_far_as_it_is_known_and_never_written() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.toml");
    let newer = WRITTEN[7]
        .replacen("version = 8", "version = 99", 1)
        .replacen("dnd = true", "dnd = true\nschedule = [{ from = 1 }]", 1)
        .replacen("[android]", "[later]\nnews = 1\n\n[android]", 1)
        .replacen("press = \"camera\"", "press = \"juggle\"", 1);
    assert!(newer.contains("schedule") && newer.contains("juggle"));
    fs::write(&path, &newer).unwrap();
    let mut store = Store::load(path.clone());
    assert!(store.error.is_some() && !store.saved);
    let found = store.current.clone();
    let same = Store::load({
        let path = directory.path().join("same.toml");
        fs::write(&path, WRITTEN[7]).unwrap();
        path
    })
    .current;
    // Only the section with a value that has no meaning here is left at its defaults.
    assert_eq!(found.buttons_lights, Default::default());
    assert_eq!(
        Preferences {
            buttons_lights: same.buttons_lights.clone(),
            ..found.clone()
        },
        same
    );
    store.replace(Preferences::default());
    assert!(!store.saved);
    assert_eq!(fs::read_to_string(&path).unwrap(), newer);
}

#[test]
fn killed_while_writing_the_last_saved_settings_are_there() {
    const CHILD: &str = "TAROT_TEST_SETTINGS_WRITER";
    if let Some(path) = std::env::var_os(CHILD) {
        let mut store = Store::load(path.into());
        for step in 0..u32::MAX {
            let mut next = store.current.clone();
            next.display.idle.lock_after_seconds = 60 + step % 3000;
            next.display.idle.screen_off_enabled = false;
            store.replace(next);
            println!("saved {}", 60 + step % 3000);
        }
    }
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("settings.toml");
    for round in 0..25_u64 {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "preferences::upgrade_tests::killed_while_writing_the_last_saved_settings_are_there",
                "--nocapture",
            ])
            .env(CHILD, &path)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let saved = |line: String| line.split("saved ").nth(1)?.parse::<u32>().ok();
        let mut last = 0;
        let mut count = 0;
        while count < 3 + round {
            if let Some(value) = saved(lines.next().unwrap().unwrap()) {
                (last, count) = (value, count + 1);
            }
        }
        std::thread::sleep(Duration::from_micros(round * 137));
        child.kill().unwrap();
        child.wait().unwrap();
        // What was written before the end, but only read now.
        last = lines
            .map_while(Result::ok)
            .filter_map(saved)
            .last()
            .unwrap_or(last);
        let store = Store::load(path.clone());
        assert!(store.saved, "{:?}", store.error);
        let found = store.current.display.idle.lock_after_seconds;
        assert!(found == last || found == last + 1, "{found}, after {last}");
    }
}
