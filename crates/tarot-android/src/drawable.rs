//! Launcher icons that Android draws from shapes, as SVG.
//!
//! Most apps have no bitmap icon any more. They have an adaptive icon: a
//! background and a foreground on a 108-unit canvas, of which the launcher shows
//! the middle 72 in a shape of its own. Vector drawings use SVG's path syntax.
use crate::{
    apk::{MAX_ICON, read_entry},
    chunk::Value,
    table::Table,
    xml::{Attribute, Event, events},
};
use std::{
    fmt::Write,
    io::{Read, Seek},
};
use zip::ZipArchive;

// Framework attributes; names in a package can be stripped.
const DRAWABLE: u32 = 0x0101_0199;
const VIEWPORT_WIDTH: u32 = 0x0101_0402;
const VIEWPORT_HEIGHT: u32 = 0x0101_0403;
const ROTATION: u32 = 0x0101_0326;
const PIVOT_X: u32 = 0x0101_01b5;
const PIVOT_Y: u32 = 0x0101_01b6;
const SCALE_X: u32 = 0x0101_0324;
const SCALE_Y: u32 = 0x0101_0325;
const TRANSLATE_X: u32 = 0x0101_045a;
const TRANSLATE_Y: u32 = 0x0101_045b;
const FILL_COLOR: u32 = 0x0101_0404;
const PATH_DATA: u32 = 0x0101_0405;
const STROKE_COLOR: u32 = 0x0101_0406;
const STROKE_WIDTH: u32 = 0x0101_0407;
const STROKE_CAP: u32 = 0x0101_040b;
const STROKE_JOIN: u32 = 0x0101_040c;
const STROKE_ALPHA: u32 = 0x0101_04cb;
const FILL_ALPHA: u32 = 0x0101_04cc;
const FILL_TYPE: u32 = 0x0101_051e;
const START_COLOR: u32 = 0x0101_019d;
const COLOR: u32 = 0x0101_01a5;

const CANVAS: f32 = 108.0;
/// Tarot's icon loader refuses larger or busier files.
const MAX_SVG: usize = 512 * 1024;
const MAX_PATHS: usize = 2000;

pub struct Drawings<'a, 'b, R> {
    pub zip: &'a mut ZipArchive<R>,
    pub table: &'a Table<'b>,
    paths: usize,
}

impl<'a, 'b, R: Read + Seek> Drawings<'a, 'b, R> {
    pub fn new(zip: &'a mut ZipArchive<R>, table: &'a Table<'b>) -> Self {
        Self {
            zip,
            table,
            paths: 0,
        }
    }

    /// An icon file as a complete SVG document.
    pub fn icon(&mut self, file: &str) -> Option<String> {
        let events = self.events(file)?;
        let Some(Event::Start(root, _)) = events.first() else {
            return None;
        };
        let (view, body) = if root == "adaptive-icon" {
            let mut layers = String::new();
            for event in &events {
                let Event::Start(element, attributes) = event else {
                    continue;
                };
                // The other layer, "monochrome", is for tinted icons.
                if matches!(element.as_str(), "background" | "foreground") {
                    let layer = find(attributes, DRAWABLE).and_then(|value| self.layer(value));
                    layers.push_str(&layer.unwrap_or_default());
                }
            }
            let shape = "<clipPath id=\"shape\"><rect x=\"18\" y=\"18\" width=\"72\" \
                         height=\"72\" rx=\"16\"/></clipPath>";
            let layers = (!layers.is_empty()).then_some(layers)?;
            (
                "18 18 72 72",
                format!("{shape}<g clip-path=\"url(#shape)\">{layers}</g>"),
            )
        } else {
            ("0 0 108 108", self.vector(&events)?)
        };
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{view}\" width=\"72\" \
             height=\"72\">{body}</svg>\n"
        );
        (self.paths <= MAX_PATHS && svg.len() <= MAX_SVG).then_some(svg)
    }

    fn events(&mut self, file: &str) -> Option<Vec<Event>> {
        if !file.ends_with(".xml") {
            return None;
        }
        events(&read_entry(self.zip, file, MAX_ICON).ok()?).ok()
    }

    /// A colour over the whole canvas, or a drawing scaled to it.
    fn layer(&mut self, value: Value) -> Option<String> {
        if let Some(color) = self.color(value) {
            let paint = paint("fill", color, 1.0);
            return Some(format!("<rect width=\"108\" height=\"108\"{paint}/>"));
        }
        let Value::Reference(id) = value else {
            return None;
        };
        let files = self.table.strings(id).ok()?;
        files.into_iter().take(8).find_map(|file| {
            let events = self.events(&file.value)?;
            self.vector(&events)
        })
    }

    /// A colour, a reference to one, or the first colour of a gradient.
    fn color(&mut self, value: Value) -> Option<u32> {
        let id = match value {
            Value::Other(color) => return Some(color),
            Value::Reference(id) => id,
            Value::String(_) => return None,
        };
        if let Some(color) = self.table.number(id).ok()? {
            return Some(color);
        }
        let file = self.table.strings(id).ok()?.into_iter().next()?;
        let events = self.events(&file.value)?;
        let colored = match events.first()? {
            Event::Start(root, _) => matches!(root.as_str(), "gradient" | "selector" | "shape"),
            Event::End => false,
        };
        events
            .iter()
            .filter(|_| colored)
            .find_map(|event| match event {
                Event::Start(_, attributes) => {
                    [START_COLOR, COLOR]
                        .into_iter()
                        .find_map(|key| match find(attributes, key)? {
                            Value::Other(color) => Some(color),
                            Value::Reference(id) => self.table.number(id).ok()?,
                            Value::String(_) => None,
                        })
                }
                Event::End => None,
            })
    }

    fn vector(&mut self, events: &[Event]) -> Option<String> {
        let Some(Event::Start(root, attributes)) = events.first() else {
            return None;
        };
        let width = number(attributes, VIEWPORT_WIDTH, 0.0);
        let height = number(attributes, VIEWPORT_HEIGHT, 0.0);
        if root != "vector" || !(width > 0.0 && height > 0.0) {
            return None;
        }
        let mut svg = format!(
            "<g transform=\"scale({} {})\">",
            CANVAS / width,
            CANVAS / height
        );
        // Whether each open element opened a group.
        let mut open = Vec::new();
        for event in &events[1..] {
            match event {
                Event::Start(element, attributes) if element == "group" => {
                    svg.push_str(&group(attributes));
                    open.push(true);
                }
                Event::Start(element, attributes) => {
                    if element == "path" {
                        self.paths += 1;
                        if self.paths > MAX_PATHS || svg.len() > MAX_SVG {
                            return None;
                        }
                        svg.push_str(&self.path(attributes).unwrap_or_default());
                    }
                    open.push(false);
                }
                Event::End => {
                    if open.pop() == Some(true) {
                        svg.push_str("</g>");
                    }
                }
            }
        }
        for _ in open.into_iter().filter(|group| *group) {
            svg.push_str("</g>");
        }
        svg.push_str("</g>");
        Some(svg)
    }

    fn path(&mut self, attributes: &[Attribute]) -> Option<String> {
        let data = attributes.iter().find(|found| found.id == PATH_DATA)?;
        let data = data.text.as_deref()?;
        let drawable = |c: char| c.is_ascii_alphanumeric() || " ,.+-\n\t".contains(c);
        if !data.chars().all(drawable) {
            return None;
        }
        let mut svg = format!("<path d=\"{data}\"");
        match find(attributes, FILL_COLOR).and_then(|value| self.color(value)) {
            Some(color) => {
                svg.push_str(&paint("fill", color, number(attributes, FILL_ALPHA, 1.0)));
            }
            None => svg.push_str(" fill=\"none\""),
        }
        if matches!(find(attributes, FILL_TYPE), Some(Value::Other(1))) {
            svg.push_str(" fill-rule=\"evenodd\"");
        }
        if let Some(color) = find(attributes, STROKE_COLOR).and_then(|value| self.color(value)) {
            let choice = |id, names: [&'static str; 3]| match find(attributes, id) {
                Some(Value::Other(index)) => names.get(index as usize).copied(),
                _ => None,
            };
            let cap = choice(STROKE_CAP, ["butt", "round", "square"]).unwrap_or("butt");
            let join = choice(STROKE_JOIN, ["miter", "round", "bevel"]).unwrap_or("miter");
            svg.push_str(&paint(
                "stroke",
                color,
                number(attributes, STROKE_ALPHA, 1.0),
            ));
            let width = number(attributes, STROKE_WIDTH, 0.0);
            let _ = write!(
                svg,
                " stroke-width=\"{width}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\""
            );
        }
        svg.push_str("/>");
        Some(svg)
    }
}

fn find(attributes: &[Attribute], id: u32) -> Option<Value> {
    let found = attributes.iter().find(|attribute| attribute.id == id)?;
    Some(found.value)
}

/// A number, which is stored as a float, or as an integer if it is written so.
fn number(attributes: &[Attribute], id: u32, default: f32) -> f32 {
    let Some(Value::Other(bits)) = find(attributes, id) else {
        return default;
    };
    let float = f32::from_bits(bits);
    let number = if float.is_subnormal() || !float.is_finite() {
        bits as i32 as f32
    } else {
        float
    };
    number.clamp(-1e6, 1e6)
}

/// Android's order: scale and rotate around the pivot, then move.
fn group(attributes: &[Attribute]) -> String {
    let get = |id, default| number(attributes, id, default);
    let (x, y) = (get(PIVOT_X, 0.0), get(PIVOT_Y, 0.0));
    format!(
        "<g transform=\"translate({} {}) rotate({}) scale({} {}) translate({} {})\">",
        get(TRANSLATE_X, 0.0) + x,
        get(TRANSLATE_Y, 0.0) + y,
        get(ROTATION, 0.0),
        get(SCALE_X, 1.0),
        get(SCALE_Y, 1.0),
        -x,
        -y,
    )
}

/// `color` is ARGB.
fn paint(kind: &str, color: u32, alpha: f32) -> String {
    let opacity = (color >> 24) as f32 / 255.0 * alpha.clamp(0.0, 1.0);
    let rgb = color & 0xff_ffff;
    let mut text = format!(" {kind}=\"#{rgb:06x}\"");
    if opacity < 1.0 {
        let _ = write!(text, " {kind}-opacity=\"{opacity:.3}\"");
    }
    text
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::{
        apk::{Apk, Icon},
        fixture::{self, Element, Raw},
    };
    use std::io::Cursor;

    const BACKGROUND: u32 = 0x7f03_0000;
    const FOREGROUND: u32 = 0x7f04_0000;

    fn adaptive() -> Vec<u8> {
        let layer = |name, id| {
            Element(
                name,
                vec![("drawable", super::DRAWABLE, Raw::Reference(id))],
                vec![],
            )
        };
        fixture::xml(&Element(
            "adaptive-icon",
            vec![],
            vec![
                layer("background", BACKGROUND),
                layer("foreground", FOREGROUND),
                layer("monochrome", FOREGROUND),
            ],
        ))
    }

    pub(crate) fn vector(data: &str) -> Vec<u8> {
        let path = Element(
            "path",
            vec![
                ("fillColor", super::FILL_COLOR, Raw::Number(0x80ff_ffff)),
                ("pathData", super::PATH_DATA, Raw::Text(data)),
                (
                    "strokeColor",
                    super::STROKE_COLOR,
                    Raw::Reference(BACKGROUND),
                ),
                ("strokeWidth", super::STROKE_WIDTH, Raw::Float(2.5)),
                ("strokeLineCap", super::STROKE_CAP, Raw::Number(1)),
            ],
            vec![],
        );
        let group = Element(
            "group",
            vec![
                ("scaleX", super::SCALE_X, Raw::Float(0.5)),
                ("pivotX", super::PIVOT_X, Raw::Float(12.0)),
                ("translateY", super::TRANSLATE_Y, Raw::Number(3)),
            ],
            vec![path],
        );
        fixture::xml(&Element(
            "vector",
            vec![
                ("viewportWidth", super::VIEWPORT_WIDTH, Raw::Float(24.0)),
                ("viewportHeight", super::VIEWPORT_HEIGHT, Raw::Float(24.0)),
            ],
            vec![group],
        ))
    }

    fn icon(drawing: &[u8]) -> Option<Icon> {
        let manifest = fixture::manifest("org.example.calc", ".Main");
        let table = fixture::table(&[
            (1, &[0, 0], 0, "Calc"),
            (2, &[0, 0], 0xfffe, "res/icon.xml"),
            (3, &[0, 0], 0, "#ff1976d2"),
            (4, &[0, 0], 0, "res/front.xml"),
        ]);
        let package = fixture::package(&[
            ("AndroidManifest.xml", &manifest),
            ("resources.arsc", &table),
            ("res/icon.xml", &adaptive()),
            ("res/front.xml", drawing),
        ]);
        Apk::read(Cursor::new(package)).unwrap().icon
    }

    #[test]
    fn an_adaptive_icon_becomes_its_background_and_drawing() {
        let Some(Icon::Svg(svg)) = icon(&vector("M2,2L22,2z")) else {
            panic!("no icon")
        };
        assert!(
            svg.contains("<rect width=\"108\" height=\"108\" fill=\"#1976d2\"/>"),
            "{svg}"
        );
        assert!(svg.contains("scale(4.5 4.5)"), "{svg}");
        assert!(
            svg.contains("translate(12 3) rotate(0) scale(0.5 1) translate(-12 -0)"),
            "{svg}"
        );
        assert!(
            svg.contains("d=\"M2,2L22,2z\" fill=\"#ffffff\" fill-opacity=\"0.502\""),
            "{svg}"
        );
        assert!(svg.contains("stroke=\"#1976d2\" stroke-width=\"2.5\" stroke-linecap=\"round\""));
        assert_eq!(svg.matches("<path").count(), 1, "monochrome is not drawn");
        assert_eq!(svg.matches("<g ").count(), svg.matches("</g>").count());
    }

    #[test]
    fn a_path_cannot_add_markup() {
        let Some(Icon::Svg(svg)) = icon(&vector("M0 0\"/><image href=\"file:///etc/passwd\"/>"))
        else {
            panic!("the background remains")
        };
        assert!(!svg.contains("<image") && !svg.contains("<path"), "{svg}");
    }

    #[test]
    fn an_unreadable_drawing_leaves_the_background() {
        assert!(matches!(icon(b"\x89PNG"), Some(Icon::Svg(svg)) if !svg.contains("<path")));
    }
}
