//! Covers, photos and portraits: decoded on other threads, kept small, few at a time.
use super::Tasks;
use eframe::egui;
use std::collections::HashMap;

const KEPT: usize = 60;
/// Nobody needs a cover larger than this to see it on a phone.
const LARGEST_FILE: usize = 40 << 20;

struct Entry {
    /// `None` while it loads, and for good if there is no such picture.
    texture: Option<egui::TextureHandle>,
    used: u64,
}

pub struct Pictures {
    tasks: Tasks<(String, Option<egui::ColorImage>)>,
    entries: HashMap<String, Entry>,
    side: u32,
}

impl Pictures {
    /// Pictures are fitted into a square of `side` pixels.
    pub fn new(ctx: &egui::Context, side: u32) -> Self {
        Self {
            tasks: Tasks::new(ctx),
            entries: HashMap::new(),
            side,
        }
    }

    /// Take finished pictures in. Call once per frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Some((key, image)) = self.tasks.poll() {
            if let (Some(entry), Some(image)) = (self.entries.get_mut(&key), image) {
                entry.texture = Some(ctx.load_texture(&key, image, egui::TextureOptions::LINEAR));
            }
        }
        if self.entries.len() > KEPT {
            let mut ages: Vec<u64> = self.entries.values().map(|entry| entry.used).collect();
            ages.sort_unstable();
            let oldest = ages[ages.len() - KEPT * 3 / 4];
            self.entries.retain(|_, entry| entry.used >= oldest);
        }
    }

    /// The picture, or nothing yet. `read` gets its file's contents on another thread.
    pub fn get(
        &mut self,
        ctx: &egui::Context,
        key: &str,
        read: impl FnOnce() -> Option<Vec<u8>> + Send + 'static,
    ) -> Option<&egui::TextureHandle> {
        let used = ctx.cumulative_frame_nr();
        if !self.entries.contains_key(key) {
            let (name, side) = (key.to_owned(), self.side);
            self.tasks.spawn(move || {
                let started = std::time::Instant::now();
                let picture = read().and_then(|file| decode(&file, side));
                if picture.is_none() {
                    eprintln!("Cannot show the picture {name}");
                } else if started.elapsed().as_secs() >= 1 {
                    eprintln!(
                        "Showing {name} took {:.1} s",
                        started.elapsed().as_secs_f32()
                    );
                }
                (name, picture)
            });
            let entry = Entry {
                texture: None,
                used,
            };
            self.entries.insert(key.to_owned(), entry);
        }
        let entry = self.entries.get_mut(key)?;
        entry.used = used;
        entry.texture.as_ref()
    }

    /// Read it again next time, after its file changed.
    pub fn forget(&mut self, key: &str) {
        self.entries.remove(key);
    }
}

/// Decode a JPEG, PNG or WebP file from anywhere, the right way up.
pub fn decode(file: &[u8], side: u32) -> Option<egui::ColorImage> {
    use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
    if file.len() > LARGEST_FILE {
        return None;
    }
    let mut reader = ImageReader::new(std::io::Cursor::new(file))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(512 << 20);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if image.width() > side || image.height() > side {
        image = image.thumbnail(side, side);
    }
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    let image = image.into_rgba8();
    let size = [image.width() as usize, image.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, &image))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs TAROT_PICTURE"]
    fn a_given_picture_decodes() {
        let file = std::fs::read(std::env::var("TAROT_PICTURE").unwrap()).unwrap();
        let picture = decode(&file, 1600);
        assert!(picture.is_some());
    }

    #[test]
    fn pictures_are_fitted_and_other_files_refused() {
        let mut file = Vec::new();
        image::RgbImage::from_pixel(400, 100, image::Rgb([200, 10, 10]))
            .write_to(
                &mut std::io::Cursor::new(&mut file),
                image::ImageFormat::Png,
            )
            .unwrap();
        let picture = decode(&file, 200).unwrap();
        assert_eq!(picture.size, [200, 50]);
        assert!(decode(&file[..60], 200).is_none());
        assert!(decode(b"not a picture", 200).is_none());
    }
}
