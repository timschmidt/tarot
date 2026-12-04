//! App packages come from the web. The manifest, the resource table and the
//! icon's drawing are fuzzed directly inside an otherwise valid package.
#![no_main]
use libfuzzer_sys::fuzz_target;
use std::io::{Cursor, Write};
use tarot_android::apk::{Apk, Icon, valid_package};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

fuzz_target!(|data: &[u8]| {
    let Some(([a, b, c, d], files)) = data.split_first_chunk::<4>() else {
        return;
    };
    let split = usize::from(u16::from_le_bytes([*a, *b])).min(files.len());
    let (manifest, files) = files.split_at(split);
    let split = usize::from(u16::from_le_bytes([*c, *d])).min(files.len());
    let (table, drawing) = files.split_at(split);
    let mut package = ZipWriter::new(Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, contents) in [
        ("AndroidManifest.xml", manifest),
        ("resources.arsc", table),
        ("res/vector.xml", drawing),
        ("lib/arm64-v8a/libx.so", b""),
    ] {
        package.start_file(name, stored).unwrap();
        package.write_all(contents).unwrap();
    }
    let bytes = package.finish().unwrap().into_inner();
    if let Ok(apk) = Apk::read(Cursor::new(bytes)) {
        assert!(valid_package(&apk.info.package));
        assert!(!apk.info.label.is_empty() && !apk.info.label.contains(['\n', '\0']));
        if let Some(Icon::Svg(svg)) = apk.icon {
            // Nothing in a drawing may become markup of its own.
            for element in svg.split('<').skip(1) {
                assert!(["svg ", "g ", "path ", "rect ", "clipPath ", "/"].iter().any(|known| element.starts_with(known)), "{element}");
            }
            assert_eq!(svg.matches("<g ").count(), svg.matches("</g>").count());
        }
        assert!(apk.info.activity.bytes().all(|byte| byte.is_ascii_graphic() && !b"\"';&|<>()`\\".contains(&byte)));
    }
});
