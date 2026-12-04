//! App packages come from the web. The manifest and resource table are fuzzed
//! directly inside an otherwise valid package.
#![no_main]
use libfuzzer_sys::fuzz_target;
use std::io::{Cursor, Write};
use tarot_android::apk::{Apk, valid_package};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

fuzz_target!(|data: &[u8]| {
    let Some((split, files)) = data.split_first_chunk::<2>() else {
        return;
    };
    let split = usize::from(u16::from_le_bytes(*split)).min(files.len());
    let (manifest, table) = files.split_at(split);
    let mut package = ZipWriter::new(Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, contents) in [
        ("AndroidManifest.xml", manifest),
        ("resources.arsc", table),
        ("lib/arm64-v8a/libx.so", b""),
    ] {
        package.start_file(name, stored).unwrap();
        package.write_all(contents).unwrap();
    }
    let bytes = package.finish().unwrap().into_inner();
    if let Ok(apk) = Apk::read(Cursor::new(bytes)) {
        assert!(valid_package(&apk.info.package));
        assert!(!apk.info.label.is_empty() && !apk.info.label.contains(['\n', '\0']));
        assert!(apk.info.activity.bytes().all(|byte| byte.is_ascii_graphic() && !b"\"';&|<>()`\\".contains(&byte)));
    }
});
