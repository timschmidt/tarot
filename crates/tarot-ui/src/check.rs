//! For tests: draw a view without a display, look at the picture, and find text that is
//! cut off, lies over other text or can hardly be read.
use egui::{Color32, Pos2, Rect, Shape, TextureId, Vec2, pos2, vec2};
use std::collections::HashMap;

/// A screen of this many pixels, which draws what a view gives egui.
pub struct Stage {
    pub ctx: egui::Context,
    size: [u32; 2],
    scale: f32,
    time: f64,
    textures: HashMap<TextureId, egui::ColorImage>,
    shapes: Vec<egui::epaint::ClippedShape>,
}

/// One line of text as it was drawn.
#[derive(Clone, Debug)]
pub struct Line {
    pub text: String,
    pub color: Color32,
    /// The ink, not the line's full height.
    pub ink: Rect,
    pub clip: Rect,
    pub size: f32,
    /// It ends in "…" for want of space.
    pub elided: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    Cut(String),
    Overlap(String, String),
    /// The contrast with what is behind it.
    Faint(String, f32),
}

impl Stage {
    pub fn new(width: u32, height: u32, scale: f32) -> Self {
        Self {
            ctx: egui::Context::default(),
            size: [width, height],
            scale,
            time: 0.0,
            textures: HashMap::new(),
            shapes: Vec::new(),
        }
    }

    /// The screen in the units a view is laid out in.
    pub fn units(&self) -> Vec2 {
        vec2(self.size[0] as f32, self.size[1] as f32) / self.scale
    }

    /// Run the view until fonts, sizes and short animations have settled.
    pub fn show(&mut self, mut view: impl FnMut(&egui::Context)) {
        for _ in 0..4 {
            self.frame(Vec::new(), &mut view);
        }
    }

    pub fn frame(&mut self, events: Vec<egui::Event>, mut view: impl FnMut(&egui::Context)) {
        self.time += 0.5;
        let mut input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.units())),
            time: Some(self.time),
            focused: true,
            events,
            ..Default::default()
        };
        input
            .viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(self.scale);
        let output = self.ctx.run(input, |ctx| view(ctx));
        for (id, delta) in output.textures_delta.set {
            let egui::ImageData::Color(image) = delta.image;
            match delta.pos {
                None => {
                    self.textures.insert(id, (*image).clone());
                }
                Some([left, top]) => {
                    let whole = self.textures.get_mut(&id).expect("a texture to change");
                    for y in 0..image.size[1] {
                        for x in 0..image.size[0] {
                            whole[(left + x, top + y)] = image[(x, y)];
                        }
                    }
                }
            }
        }
        self.shapes = output.shapes;
    }

    pub fn picture(&self) -> egui::ColorImage {
        self.draw(self.shapes.clone())
    }

    fn draw(&self, shapes: Vec<egui::epaint::ClippedShape>) -> egui::ColorImage {
        let size = [self.size[0] as usize, self.size[1] as usize];
        let mut picture = egui::ColorImage::filled(size, Color32::BLACK);
        for part in self.ctx.tessellate(shapes, self.scale) {
            let egui::epaint::Primitive::Mesh(mesh) = part.primitive else {
                continue;
            };
            let Some(texture) = self.textures.get(&mesh.texture_id) else {
                continue;
            };
            let clip = Rect::from_min_max(
                (part.clip_rect.min * self.scale).round(),
                (part.clip_rect.max * self.scale).round(),
            )
            .intersect(Rect::from_min_size(
                Pos2::ZERO,
                vec2(size[0] as f32, size[1] as f32),
            ));
            for corners in mesh.indices.chunks_exact(3) {
                let corners = [corners[0], corners[1], corners[2]].map(|i| {
                    let vertex = mesh.vertices[i as usize];
                    (vertex.pos * self.scale, vertex.uv, vertex.color)
                });
                triangle(&mut picture, clip, texture, corners);
            }
        }
        picture
    }

    pub fn save(&self, path: &std::path::Path) {
        let picture = self.picture();
        let file = std::fs::File::create(path).expect("a place for the picture");
        let mut encoder = png::Encoder::new(file, self.size[0], self.size[1]);
        encoder.set_color(png::ColorType::Rgba);
        let bytes: Vec<u8> = picture.pixels.iter().flat_map(|p| p.to_array()).collect();
        encoder
            .write_header()
            .and_then(|mut writer| writer.write_image_data(&bytes))
            .expect("the picture is written");
    }

    /// Every line of text that is not covered by something opaque drawn later.
    pub fn lines(&self) -> Vec<Line> {
        let screen = Rect::from_min_size(Pos2::ZERO, self.units());
        let mut lines = Vec::new();
        for clipped in &self.shapes {
            collect(
                &clipped.shape,
                clipped.clip_rect.intersect(screen),
                &mut lines,
            );
        }
        lines
    }

    /// `faint` is the least contrast for ordinary text; large text may have less.
    pub fn faults(&self, faint: f32) -> Vec<Fault> {
        let lines = self.lines();
        let mut faults = Vec::new();
        for line in &lines {
            let seen = line.ink.intersect(line.clip);
            let sideways = line.ink.width() - seen.width() > 1.5;
            // A list may end in the middle of a line; a small box must not cut one.
            let small = line.clip.height() < line.ink.height().max(line.size) * 1.6;
            if sideways || (small && line.ink.height() - seen.height() > 1.5) {
                faults.push(Fault::Cut(line.text.clone()));
            }
        }
        for (at, line) in lines.iter().enumerate() {
            for other in &lines[at + 1..] {
                let shared = line
                    .ink
                    .intersect(line.clip)
                    .intersect(other.ink.intersect(other.clip));
                if shared.width() > 1.0 && shared.height() > 1.0 {
                    faults.push(Fault::Overlap(line.text.clone(), other.text.clone()));
                }
            }
        }
        let bare = self.draw(
            self.shapes
                .iter()
                .map(|clipped| egui::epaint::ClippedShape {
                    clip_rect: clipped.clip_rect,
                    shape: without_text(&clipped.shape),
                })
                .collect(),
        );
        for line in &lines {
            let seen = line.ink.intersect(line.clip);
            let worst = self.worst(&bare, seen, line.color);
            let least = if line.size >= 24.0 { 3.0_f32 } else { 4.5 }.min(faint);
            if worst < least {
                faults.push(Fault::Faint(line.text.clone(), worst));
            }
        }
        faults
    }

    /// The contrast with the most unlucky tenth of what is behind the text.
    fn worst(&self, picture: &egui::ColorImage, area: Rect, color: Color32) -> f32 {
        let mut found = Vec::new();
        for y in (area.top() * self.scale) as usize..(area.bottom() * self.scale) as usize {
            for x in (area.left() * self.scale) as usize..(area.right() * self.scale) as usize {
                if x < picture.size[0] && y < picture.size[1] {
                    let behind = picture[(x, y)];
                    found.push(super::theme::contrast(over(color, behind), behind));
                }
            }
        }
        found.sort_by(f32::total_cmp);
        found.get(found.len() / 10).copied().unwrap_or(21.0)
    }
}

fn over(front: Color32, back: Color32) -> Color32 {
    let rest = 1.0 - f32::from(front.a()) / 255.0;
    let mix = |front: u8, back: u8| (f32::from(front) + f32::from(back) * rest).min(255.0) as u8;
    Color32::from_rgb(
        mix(front.r(), back.r()),
        mix(front.g(), back.g()),
        mix(front.b(), back.b()),
    )
}

fn without_text(shape: &Shape) -> Shape {
    match shape {
        Shape::Text(_) => Shape::Noop,
        Shape::Vec(shapes) => Shape::Vec(shapes.iter().map(without_text).collect()),
        other => other.clone(),
    }
}

fn collect(shape: &Shape, clip: Rect, lines: &mut Vec<Line>) {
    let mut covered = |area: Rect| {
        let area = area.intersect(clip);
        lines.retain(|line: &Line| {
            !area
                .expand(0.5)
                .contains_rect(line.ink.intersect(line.clip))
        });
    };
    match shape {
        Shape::Vec(shapes) => {
            for shape in shapes {
                collect(shape, clip, lines);
            }
        }
        Shape::Rect(rect) if rect.fill.is_opaque() => covered(rect.rect),
        Shape::Mesh(mesh)
            if !mesh.vertices.is_empty() && mesh.vertices.iter().all(|v| v.color.is_opaque()) =>
        {
            covered(mesh.calc_bounds());
        }
        Shape::Text(text) => {
            for row in &text.galley.rows {
                let words = row.text();
                let ink = row
                    .visuals
                    .mesh_bounds
                    .translate(text.pos.to_vec2() + row.pos.to_vec2());
                if words.trim().is_empty() || !ink.is_positive() || !clip.intersects(ink) {
                    continue;
                }
                let format = &text.galley.job.sections[0].format;
                let color = text
                    .override_text_color
                    .unwrap_or(if format.color == Color32::PLACEHOLDER {
                        text.fallback_color
                    } else {
                        format.color
                    })
                    .gamma_multiply(text.opacity_factor);
                if color.a() < 8 {
                    continue;
                }
                lines.push(Line {
                    text: words,
                    color,
                    ink,
                    clip,
                    size: format.font_id.size,
                    elided: text.galley.elided,
                });
            }
        }
        _ => {}
    }
}

type Corner = (Pos2, Pos2, Color32);

fn triangle(
    picture: &mut egui::ColorImage,
    clip: Rect,
    texture: &egui::ColorImage,
    corners: [Corner; 3],
) {
    let [a, b, c] = corners.map(|corner| corner.0);
    let area = (b - a).x * (c - a).y - (b - a).y * (c - a).x;
    if area.abs() < 1e-6 {
        return;
    }
    let bounds = Rect::from_points(&[a, b, c]).intersect(clip);
    if !bounds.is_positive() {
        return;
    }
    let plain = corners
        .iter()
        .all(|corner| corner.1 == corners[0].1)
        .then(|| sample(texture, corners[0].1));
    // Each edge belongs to one of the two triangles that share it.
    let inside = |weight: f32, from: Pos2, to: Pos2| {
        let edge = (to - from) * area.signum();
        weight > 0.0 || (weight == 0.0 && (edge.y < 0.0 || (edge.y == 0.0 && edge.x > 0.0)))
    };
    for y in bounds.top().floor() as usize..bounds.bottom().ceil() as usize {
        for x in bounds.left().floor() as usize..bounds.right().ceil() as usize {
            let at = pos2(x as f32 + 0.5, y as f32 + 0.5);
            if !clip.contains(at) || x >= picture.size[0] || y >= picture.size[1] {
                continue;
            }
            let weigh = |from: Pos2, to: Pos2| {
                ((to - from).x * (at - from).y - (to - from).y * (at - from).x) / area
            };
            let weights = [weigh(b, c), weigh(c, a), weigh(a, b)];
            if !(inside(weights[0], b, c) && inside(weights[1], c, a) && inside(weights[2], a, b)) {
                continue;
            }
            let texel = plain.unwrap_or_else(|| {
                let uv = (0..3).fold(Vec2::ZERO, |sum, i| {
                    sum + corners[i].1.to_vec2() * weights[i]
                });
                sample(texture, uv.to_pos2())
            });
            let mut source = [0.0_f32; 4];
            for (channel, value) in source.iter_mut().enumerate() {
                let color: f32 = (0..3)
                    .map(|i| f32::from(corners[i].2.to_array()[channel]) * weights[i])
                    .sum();
                *value = color * texel[channel] / 255.0;
            }
            let back = picture[(x, y)].to_array();
            let rest = 1.0 - source[3] / 255.0;
            let mixed = |i: usize| (source[i] + f32::from(back[i]) * rest).round().min(255.0) as u8;
            picture[(x, y)] = Color32::from_rgb(mixed(0), mixed(1), mixed(2));
        }
    }
}

fn sample(texture: &egui::ColorImage, uv: Pos2) -> [f32; 4] {
    let [width, height] = texture.size;
    let x = (uv.x * width as f32 - 0.5).clamp(0.0, width as f32 - 1.0);
    let y = (uv.y * height as f32 - 0.5).clamp(0.0, height as f32 - 1.0);
    let (left, top) = (x as usize, y as usize);
    let (right, bottom) = ((left + 1).min(width - 1), (top + 1).min(height - 1));
    let (dx, dy) = (x - left as f32, y - top as f32);
    let get = |x, y| texture[(x, y)].to_array().map(f32::from);
    let corners = [
        get(left, top),
        get(right, top),
        get(left, bottom),
        get(right, bottom),
    ];
    std::array::from_fn(|i| {
        let above = corners[0][i] * (1.0 - dx) + corners[1][i] * dx;
        let below = corners[2][i] * (1.0 - dx) + corners[3][i] * dx;
        above * (1.0 - dy) + below * dy
    })
}
