//! Device descriptions come from distribution and administrator files. A bad one
//! must never prevent a login or give an unusable display.
#![no_main]
#[allow(dead_code)]
#[path = "../../src/device.rs"]
mod device;

use libfuzzer_sys::fuzz_target;
use tarot_core::{orientation::{Orientation, OutputGeometry}, scale::Scale};

fuzz_target!(|input: (&str, u16, u16, bool)| {
    let (text, width, height, sideways) = input;
    if let Some(name) = device::codename(text) {
        // It becomes a file name.
        assert!(!name.is_empty() && !name.contains(['/', '.', '\0', ' ']));
    }
    if let Ok(scale) = text.parse::<Scale>() {
        assert_eq!(scale.to_string().parse::<Scale>(), Ok(scale));
    }
    let profile = device::Profile::parse(text).unwrap_or_default();
    let panel = (u32::from(width.max(1)), u32::from(height.max(1)));
    let scale = profile.scale(panel);
    let mut geometry = OutputGeometry::default();
    let orientation = if sideways { Orientation::LeftUp } else { Orientation::Normal };
    geometry.apply(panel.0, panel.1, scale, orientation);
    let (exact, layout, canvas) = (geometry.logical_size(), geometry.layout_size(), geometry.canvas_size());
    let pixels = if sideways { (panel.1, panel.0) } else { panel };
    // The layout covers the panel, and by less than one unit too much.
    for (exact, layout, canvas, pixels) in [
        (exact.0, layout.0, canvas.0, pixels.0),
        (exact.1, layout.1, canvas.1, pixels.1),
    ] {
        assert!(canvas >= pixels && f64::from(layout) < exact + 1.0);
    }
});
