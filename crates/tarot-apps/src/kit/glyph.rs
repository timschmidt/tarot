//! The packet's line glyphs, and more in the same hand: a 28-unit box, round ends.
use eframe::egui;
use resvg::{tiny_skia, usvg};

macro_rules! glyphs {
    ($($name:ident = $body:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub enum Glyph { $($name),* }
        impl Glyph {
            #[cfg(test)]
            const ALL: &[Self] = &[$(Self::$name),*];
            fn body(self) -> &'static str {
                match self { $(Self::$name => $body),* }
            }
        }
    };
}

// `class="f"` is filled; everything else is a line.
glyphs! {
    Back = r#"<path d="M17 6 9 14l8 8"/>"#,
    Forward = r#"<path d="m11 6 8 8-8 8"/>"#,
    Close = r#"<path d="m7 7 14 14M21 7 7 21"/>"#,
    Check = r#"<path d="m6 15 5 5L22 8"/>"#,
    Plus = r#"<path d="M14 6v16M6 14h16"/>"#,
    Search = r#"<circle cx="12" cy="12" r="6.500"/><path d="m17 17 6 6"/>"#,
    Refresh = r#"<path d="M21 10a8 8 0 1 0 1 6"/><path d="M22 5v5.500h-5.500"/>"#,
    Pencil = r#"<path d="m7 21 1-5L19 5l4 4-11 11Z"/>"#,
    Trash = r#"<path d="M7 9h14M11 9V6h6v3M9 9l1 13h8l1-13"/>"#,
    More = r#"<circle class="f" cx="7" cy="14" r="2"/><circle class="f" cx="14" cy="14" r="2"/><circle class="f" cx="21" cy="14" r="2"/>"#,
    List = r#"<path d="M10 8h12M10 14h12M10 20h12"/><circle class="f" cx="5.500" cy="8" r="1.500"/><circle class="f" cx="5.500" cy="14" r="1.500"/><circle class="f" cx="5.500" cy="20" r="1.500"/>"#,
    Play = r#"<path class="f" d="M9 6v16l13-8Z"/>"#,
    Pause = r#"<path class="f" d="M8 6h4.500v16H8ZM15.500 6H20v16h-4.500Z"/>"#,
    Next = r#"<path class="f" d="M6 7v14l11-7ZM18.500 7h3v14h-3Z"/>"#,
    Previous = r#"<path class="f" d="M22 7v14l-11-7ZM6.500 7h3v14h-3Z"/>"#,
    Rewind = r#"<path d="M9 6 5 10l4 4"/><path d="M5 10h10a6.500 6.500 0 1 1-6.500 8"/>"#,
    Skip = r#"<path d="m19 6 4 4-4 4"/><path d="M23 10H13a6.500 6.500 0 1 0 6.500 8"/>"#,
    Shuffle = r#"<path d="M5 9h4l9 11h5M5 20h4l3-3.500M15 12.500 18 9h5M20 6l3 3-3 3M20 17l3 3-3 3"/>"#,
    Repeat = r#"<path d="M7 13v-2a3 3 0 0 1 3-3h13M20 5l3 3-3 3M21 15v2a3 3 0 0 1-3 3H5M8 23l-3-3 3-3"/>"#,
    Note = r#"<path d="M11 20V7l11-2v12"/><circle class="f" cx="8.500" cy="20" r="3"/><circle class="f" cx="19.500" cy="17" r="3"/>"#,
    Download = r#"<path d="M14 5v12M9 12.500l5 5 5-5M6 22h16"/>"#,
    Speaker = r#"<path d="M5 11h4l6-5v16l-6-5H5Z"/><path d="M18.500 10a6 6 0 0 1 0 8M21.500 7a10 10 0 0 1 0 14"/>"#,
    Volume = r#"<path d="M7 11h4l6-5v16l-6-5H7Z"/><path d="M20.500 10.500a5 5 0 0 1 0 7"/>"#,
    Mute = r#"<path d="M5 11h4l6-5v16l-6-5H5Z"/><path d="m19 11 5 6M24 11l-5 6"/>"#,
    Microphone = r#"<rect x="10.500" y="4" width="7" height="12" rx="3.500"/><path d="M7 13a7 7 0 0 0 14 0M14 20v4M10 24h8"/>"#,
    Phone = r#"<path d="M8 5 5.500 7.500c-.5 7 8 15.500 15 15L23 20l-4.500-4-3 2c-2-1-4.500-3.500-5.500-5.500l2-3Z"/>"#,
    HangUp = r#"<path class="f" d="M4 16c5-6 15-6 20 0l-2 3.500-5-1.500v-2.500c-2-.7-4-.7-6 0V18l-5 1.500Z"/>"#,
    Keypad = r#"<g class="f"><circle cx="7" cy="7" r="2"/><circle cx="14" cy="7" r="2"/><circle cx="21" cy="7" r="2"/><circle cx="7" cy="14" r="2"/><circle cx="14" cy="14" r="2"/><circle cx="21" cy="14" r="2"/><circle cx="7" cy="21" r="2"/><circle cx="14" cy="21" r="2"/><circle cx="21" cy="21" r="2"/></g>"#,
    Backspace = r#"<path d="M10 7h13v14H10l-6-7ZM13.500 11l5.500 6M19 11l-5.500 6"/>"#,
    Person = r#"<circle class="f" cx="14" cy="10" r="4.500"/><path class="f" d="M5 24c0-11 18-11 18 0Z"/>"#,
    Message = r#"<path d="M5 6h18v13H13l-4 4v-4H5Z"/>"#,
    Send = r#"<path d="M14 22V7M8 13l6-6 6 6"/>"#,
    Clock = r#"<circle cx="14" cy="14" r="9"/><path d="M14 9v5.500l4 2"/>"#,
    Missed = r#"<path d="m6 8 8 8 8-8M6 14V8h6"/>"#,
    Incoming = r#"<path d="M21 7 8 20M8 12v8h8"/>"#,
    Outgoing = r#"<path d="M7 21 20 8M12 8h8v8"/>"#,
    Power = r#"<path d="M14 4v9M9 7.500a8.500 8.500 0 1 0 10 0"/>"#,
    Up = r#"<path d="m6 17 8-8 8 8"/>"#,
    Down = r#"<path d="m6 11 8 8 8-8"/>"#,
    Home = r#"<path d="M5 14 14 6l9 8M8 12v10h12V12"/>"#,
    Input = r#"<path d="M11 5h12v18H11M4 14h11M11 10l4 4-4 4"/>"#,
    Wave = r#"<path d="M9 10c2 2 2 6 0 8M14 7c4 4 4 10 0 14M19 4c6 6 6 14 0 20"/><circle class="f" cx="5" cy="14" r="1.500"/>"#,
    Link = r#"<path d="m12 16 5-5M11 12l-4 4a3.500 3.500 0 0 0 5 5l4-4M17 16l4-4a3.500 3.500 0 0 0-5-5l-4 4"/>"#,
    Shutter = r#"<circle class="f" cx="14" cy="14" r="9"/>"#,
    Record = r#"<circle class="f" cx="14" cy="14" r="7"/>"#,
    Stop = r#"<path class="f" d="M8 8h12v12H8Z"/>"#,
    Turn = r#"<path d="M6 11a8.500 8.500 0 0 1 15-2M22 17a8.500 8.500 0 0 1-15 2M21 4v5h-5M7 24v-5h5"/>"#,
    Flash = r#"<path d="M16 4 8 15h5l-1 9 8-12h-5Z"/>"#,
    Video = r#"<path d="M5 9h12v10H5ZM17 13l6-3.500v9L17 15"/>"#,
    Camera = r#"<path d="M5 9h4l2-3h6l2 3h4v13H5Z"/><circle cx="14" cy="15" r="4"/>"#,
    Picture = r#"<path d="M5 6h18v16H5ZM5 19l5.500-6 4 4.500 3-3L23 20"/><circle cx="18" cy="10.500" r="1.500"/>"#,
    Heart = r#"<path d="M14 23C5 17 4 12 6 9c2-3 6-2.500 8 1 2-3.500 6-4 8-1 2 3 1 8-8 14Z"/>"#,
    Warning = r#"<path d="M14 5 24 23H4ZM14 12v5"/><circle class="f" cx="14" cy="20" r="1"/>"#,
    Folder = r#"<path d="M4 8.500A1.500 1.500 0 0 1 5.500 7H11l2.500 3h9a1.500 1.500 0 0 1 1.500 1.500V20a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2Z"/>"#,
    Document = r#"<path d="M8 4h8l5 5v15H8ZM16 4v5h5M12 14h6M12 18.500h6"/>"#,
    Fingerprint = r#"<path d="M8 11a6.5 6.5 0 0 1 12 0"/><path d="M6 16c0-5 3.6-9 8-9s8 4 8 9"/><path d="M10 23c-.7-2-1-4-1-7a5 5 0 0 1 10 0c0 1.6-.6 2.4-1.6 2.4s-1.6-.8-1.6-2.4a1.8 1.8 0 0 0-3.6 0c0 3.2 1.3 5.8 3.8 7.5"/>"#,
}

impl Glyph {
    fn svg(self) -> String {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 28 28" width="28" height="28"><style>.f{{fill:#fff;stroke:none}}</style><g fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">{}</g></svg>"##,
            self.body()
        )
    }

    /// Draw it centred, `size` units wide.
    pub fn paint(
        self,
        painter: &egui::Painter,
        center: egui::Pos2,
        size: f32,
        color: egui::Color32,
    ) {
        let ctx = painter.ctx();
        let pixels = (size * ctx.pixels_per_point()).round().clamp(8.0, 512.0) as u32;
        let id = egui::Id::new(("kit-glyph", self, pixels));
        let texture = ctx
            .data(|data| data.get_temp::<egui::TextureHandle>(id))
            .unwrap_or_else(|| {
                let image = rasterize(&self.svg(), pixels);
                let texture =
                    ctx.load_texture(format!("{self:?}"), image, egui::TextureOptions::LINEAR);
                ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
                texture
            });
        painter.image(
            texture.id(),
            egui::Rect::from_center_size(center, egui::Vec2::splat(size)),
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            color,
        );
    }
}

/// Render bundled artwork, `pixels` wide and high.
pub fn rasterize(svg: &str, pixels: u32) -> egui::ColorImage {
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default()).expect("bundled artwork");
    let scale = pixels as f32 / tree.size().width();
    let mut canvas = tiny_skia::Pixmap::new(pixels, pixels).expect("a small picture");
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut canvas.as_mut(),
    );
    let size = [pixels as usize; 2];
    egui::ColorImage::from_rgba_premultiplied(size, canvas.data())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_draws_something_inside_its_box() {
        for glyph in Glyph::ALL {
            let image = rasterize(&glyph.svg(), 56);
            let filled = image.pixels.iter().filter(|pixel| pixel.a() > 128).count();
            assert!(filled > 40, "{glyph:?}");
            let edge = (0..56).flat_map(|at| [(at, 0), (at, 55), (0, at), (55, at)]);
            for (x, y) in edge {
                assert!(image[(x, y)].a() < 64, "{glyph:?} is cut off at {x} {y}");
            }
        }
    }
}
