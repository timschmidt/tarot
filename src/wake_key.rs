//! Whether the power key ended a system sleep.
//!
//! The seat takes the input devices away around system sleep, so the press that wakes
//! the phone never arrives as an event, and a panel that was dark would stay dark. These
//! are the shell's own read-only handles on the devices with a power key. They are open
//! only while the phone goes to sleep and wakes up; nothing but that key is looked at.
//! Without the right to open them the panel stays dark until the next press.
use std::{
    ffi::c_ulong,
    fs::{self, File, OpenOptions},
    io::Read,
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

const EV_KEY: u16 = 1;
const KEY_POWER: u16 = 116;
/// The kernel's `struct input_event`: a time of two longs, type, code and value.
const TIME: usize = 2 * size_of::<c_ulong>();
const EVENT: usize = TIME + 8;

pub struct WakeKey(Vec<File>);

impl WakeKey {
    pub fn watch() -> Self {
        Self::in_directories(Path::new("/sys/class/input"), Path::new("/dev/input"))
    }
    fn in_directories(classes: &Path, devices: &Path) -> Self {
        let entries = fs::read_dir(classes).into_iter().flatten().flatten();
        Self(
            entries
                .filter(|entry| {
                    fs::read_to_string(entry.path().join("device/capabilities/key"))
                        .is_ok_and(|keys| has_key(&keys, KEY_POWER))
                })
                .filter_map(|entry| {
                    OpenOptions::new()
                        .read(true)
                        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
                        .open(devices.join(entry.file_name()))
                        .ok()
                })
                .collect(),
        )
    }
    /// Pressed at any time since `watch`.
    pub fn pressed(mut self) -> bool {
        let mut buffer = [0; EVENT * 64];
        self.0.iter_mut().any(|device| {
            // The kernel keeps a bounded number of events for each reader.
            for _ in 0..64 {
                match device.read(&mut buffer) {
                    Ok(size) if size > 0 => {
                        if has_press(&buffer[..size]) {
                            return true;
                        }
                    }
                    _ => return false,
                }
            }
            false
        })
    }
}

/// The kernel prints a bitmap as hexadecimal longs, the highest first.
fn has_key(bitmap: &str, key: u16) -> bool {
    let bits = c_ulong::BITS as usize;
    let key = usize::from(key);
    bitmap
        .split_whitespace()
        .rev()
        .nth(key / bits)
        .and_then(|word| c_ulong::from_str_radix(word, 16).ok())
        .is_some_and(|word| word >> (key % bits) & 1 == 1)
}

fn has_press(events: &[u8]) -> bool {
    events.as_chunks::<EVENT>().0.iter().any(|event| {
        let half = |at: usize| u16::from_ne_bytes([event[TIME + at], event[TIME + at + 1]]);
        half(0) == EV_KEY && half(2) == KEY_POWER && event[TIME + 4..] == 1i32.to_ne_bytes()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(kind: u16, code: u16, value: i32) -> Vec<u8> {
        let mut bytes = vec![0; TIME];
        bytes.extend(kind.to_ne_bytes());
        bytes.extend(code.to_ne_bytes());
        bytes.extend(value.to_ne_bytes());
        bytes
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn power_keys_are_told_from_other_devices() {
        // As the Jelly Star prints them: its power key, its keypad, its headset jack.
        assert!(has_key("10000000000000 0", KEY_POWER));
        assert!(has_key("400000000000000 0 10000000000000 0", KEY_POWER));
        assert!(!has_key("100000 c000000000000 0 ", KEY_POWER));
        assert!(!has_key("40 0 0 0", KEY_POWER));
        assert!(!has_key("", KEY_POWER));
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn only_a_press_of_the_power_key_counts() {
        let directory = tempfile::tempdir().unwrap();
        let (classes, devices) = (directory.path().join("sys"), directory.path().join("dev"));
        fs::create_dir(&devices).unwrap();
        for (name, keys) in [("event0", "10000000000000 0"), ("event1", "ffff 0 0 0")] {
            let capabilities = classes.join(name).join("device/capabilities");
            fs::create_dir_all(&capabilities).unwrap();
            fs::write(capabilities.join("key"), keys).unwrap();
        }
        let pressed = |power: Vec<Vec<u8>>, other: Vec<Vec<u8>>| {
            fs::write(devices.join("event0"), power.concat()).unwrap();
            fs::write(devices.join("event1"), other.concat()).unwrap();
            WakeKey::in_directories(&classes, &devices).pressed()
        };
        let press = event(EV_KEY, KEY_POWER, 1);
        assert!(!pressed(vec![], vec![]));
        assert!(pressed(
            vec![event(EV_KEY, 115, 1), press.clone(), event(0, 0, 0)],
            vec![]
        ));
        // The release of an earlier press, another key, another kind of event.
        assert!(!pressed(
            vec![
                event(EV_KEY, KEY_POWER, 0),
                event(EV_KEY, 114, 1),
                event(4, KEY_POWER, 1)
            ],
            vec![press]
        ));
        fs::remove_file(devices.join("event0")).unwrap();
        assert!(!WakeKey::in_directories(&classes, &devices).pressed());
    }
}
