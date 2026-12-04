//! Application icons are arbitrary PNG and SVG files.
#![no_main]
mod icons;

use libfuzzer_sys::fuzz_target;
use std::path::Path;

thread_local!(static DECODER: icons::decode::Decoder = icons::decode::Decoder::new());

fuzz_target!(|data: &[u8]| {
    let Some((pixels, bytes)) = data.split_first() else {
        return;
    };
    icons::FILE.replace(bytes.to_vec());
    let pixels = u32::from(*pixels).max(1);
    let name = if bytes.starts_with(b"\x89PNG") { "icon.png" } else { "icon.svg" };
    if let Some(raster) = DECODER.with(|decoder| decoder.load(Path::new(name), pixels)) {
        assert_eq!(raster.size(), [pixels as usize; 2]);
    }
});
