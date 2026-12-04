//! Builds small, valid app packages for tests, in Android's binary format.
use crate::chunk::{
    STRING_POOL, TABLE, TABLE_PACKAGE, TABLE_TYPE, XML, XML_END, XML_RESOURCE_MAP, XML_START,
};
use std::io::{Cursor, Write};

fn chunk(kind: u16, header: &[u8], body: &[u8]) -> Vec<u8> {
    let mut data = kind.to_le_bytes().to_vec();
    data.extend(((8 + header.len()) as u16).to_le_bytes());
    data.extend(((8 + header.len() + body.len()) as u32).to_le_bytes());
    data.extend(header);
    data.extend(body);
    data
}

fn words(values: &[u32]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn strings(values: &[&str], utf8: bool) -> Vec<u8> {
    let (mut offsets, mut text) = (Vec::new(), Vec::new());
    for value in values {
        offsets.push(text.len() as u32);
        if utf8 {
            text.extend([value.chars().count() as u8, value.len() as u8]);
            text.extend(value.as_bytes());
            text.push(0);
        } else {
            let units: Vec<u16> = value.encode_utf16().collect();
            text.extend((units.len() as u16).to_le_bytes());
            text.extend(units.iter().flat_map(|unit| unit.to_le_bytes()));
            text.extend([0, 0]);
        }
    }
    text.resize(text.len().next_multiple_of(4), 0);
    let count = values.len() as u32;
    let start = 28 + count * 4;
    let flags = if utf8 { 1 << 8 } else { 0 };
    let header = words(&[count, 0, flags, start, 0]);
    chunk(STRING_POOL, &header, &[words(&offsets), text].concat())
}

/// The manifest's names; the first five are framework attributes.
const NAMES: [&str; 16] = [
    "label",
    "icon",
    "name",
    "versionCode",
    "minSdkVersion",
    "package",
    "manifest",
    "uses-sdk",
    "application",
    "activity",
    "intent-filter",
    "action",
    "category",
    "android.intent.action.MAIN",
    "android.intent.category.LAUNCHER",
    "",
];
const IDS: [u32; 5] = [
    0x0101_0001,
    0x0101_0002,
    0x0101_0003,
    0x0101_021b,
    0x0101_020c,
];

pub fn manifest(package: &str, activity: &str) -> Vec<u8> {
    let mut pool = NAMES.to_vec();
    pool.extend([package, activity]);
    let index = |name: &str| pool.iter().position(|known| *known == name).unwrap() as u32;
    let open = |name: &str, attributes: &[(&str, u8, u32)]| {
        let mut body = words(&[0xffff_ffff, index(name)]);
        body.extend(
            [20u16, 20, attributes.len() as u16, 0, 0, 0]
                .iter()
                .flat_map(|v| v.to_le_bytes()),
        );
        for (key, kind, data) in attributes {
            let raw = if *kind == 3 { *data } else { 0xffff_ffff };
            body.extend(words(&[0xffff_ffff, index(key), raw]));
            body.extend([8, 0, 0, *kind]);
            body.extend(data.to_le_bytes());
        }
        chunk(XML_START, &words(&[1, 0xffff_ffff]), &body)
    };
    let close = |name: &str| {
        chunk(
            XML_END,
            &words(&[1, 0xffff_ffff]),
            &words(&[0xffff_ffff, index(name)]),
        )
    };
    let text = |value: &str| (3u8, index(value));
    let named = |element: &str, value: &str| {
        let (kind, data) = text(value);
        [open(element, &[("name", kind, data)]), close(element)].concat()
    };
    let (kind, data) = text(package);
    let (activity_kind, activity_data) = text(activity);
    let body = [
        strings(&pool, false),
        chunk(XML_RESOURCE_MAP, &[], &words(&IDS)),
        open(
            "manifest",
            &[("versionCode", 0x10, 42), ("package", kind, data)],
        ),
        open("uses-sdk", &[("minSdkVersion", 0x10, 26)]),
        close("uses-sdk"),
        open(
            "application",
            &[("label", 1, 0x7f01_0000), ("icon", 1, 0x7f02_0000)],
        ),
        open("activity", &[("name", activity_kind, activity_data)]),
        open("intent-filter", &[]),
        named("action", "android.intent.action.MAIN"),
        named("category", "android.intent.category.LAUNCHER"),
        close("intent-filter"),
        close("activity"),
        close("application"),
        close("manifest"),
    ]
    .concat();
    chunk(XML, &[], &body)
}

pub enum Raw<'a> {
    Reference(u32),
    Number(u32),
    Float(f32),
    Text(&'a str),
}

/// Name, attributes (name, framework ID, value) and children.
pub struct Element<'a>(
    pub &'a str,
    pub Vec<(&'a str, u32, Raw<'a>)>,
    pub Vec<Element<'a>>,
);

impl<'a> Element<'a> {
    fn attributes(&self, found: &mut Vec<(&'a str, u32)>) {
        for (name, id, _) in &self.1 {
            if !found.contains(&(name, *id)) {
                found.push((name, *id));
            }
        }
        self.2.iter().for_each(|child| child.attributes(found));
    }
    fn texts(&self, found: &mut Vec<&'a str>) {
        found.push(self.0);
        for (_, _, value) in &self.1 {
            if let Raw::Text(text) = value {
                found.push(text);
            }
        }
        self.2.iter().for_each(|child| child.texts(found));
    }
    fn write(&self, pool: &[&str], body: &mut Vec<u8>) {
        let index = |name: &str| pool.iter().position(|known| *known == name).unwrap() as u32;
        let mut start = words(&[0xffff_ffff, index(self.0)]);
        for value in [20u16, 20, self.1.len() as u16, 0, 0, 0] {
            start.extend(value.to_le_bytes());
        }
        for (name, _, value) in &self.1 {
            let (kind, data) = match value {
                Raw::Reference(id) => (1u8, *id),
                Raw::Text(text) => (3, index(text)),
                Raw::Float(number) => (4, number.to_bits()),
                Raw::Number(number) => (0x10, *number),
            };
            let raw = if kind == 3 { data } else { 0xffff_ffff };
            start.extend(words(&[0xffff_ffff, index(name), raw]));
            start.extend([8, 0, 0, kind]);
            start.extend(data.to_le_bytes());
        }
        let header = words(&[1, 0xffff_ffff]);
        body.extend(chunk(XML_START, &header, &start));
        self.2.iter().for_each(|child| child.write(pool, body));
        body.extend(chunk(
            XML_END,
            &header,
            &words(&[0xffff_ffff, index(self.0)]),
        ));
    }
}

/// A compiled XML file. Attribute names come first, in the order of their IDs.
pub fn xml(root: &Element<'_>) -> Vec<u8> {
    let (mut attributes, mut texts) = (Vec::new(), Vec::new());
    root.attributes(&mut attributes);
    root.texts(&mut texts);
    let mut pool: Vec<&str> = attributes.iter().map(|(name, _)| *name).collect();
    pool.extend(texts);
    let ids: Vec<u32> = attributes.iter().map(|(_, id)| *id).collect();
    let mut body = strings(&pool, true);
    body.extend(chunk(XML_RESOURCE_MAP, &[], &words(&ids)));
    root.write(&pool, &mut body);
    chunk(XML, &[], &body)
}

/// One string per configuration: resource type, language, density, value.
/// `#` starts a colour.
pub fn table(values: &[(u8, &[u8; 2], u16, &str)]) -> Vec<u8> {
    let pool: Vec<&str> = values.iter().map(|value| value.3).collect();
    let mut types = Vec::new();
    for (index, (kind, language, density, value)) in values.iter().enumerate() {
        let (value_kind, data) = match value.strip_prefix('#') {
            Some(color) => (0x1c, u32::from_str_radix(color, 16).unwrap()),
            None => (3, index as u32),
        };
        let mut config = vec![0; 28];
        config[0] = 28;
        config[8..10].copy_from_slice(*language);
        config[14..16].copy_from_slice(&density.to_le_bytes());
        let mut header = vec![*kind, 0, 0, 0];
        header.extend(words(&[1, 20 + 28 + 4]));
        header.extend(config);
        let mut body = words(&[0]);
        body.extend([8, 0, 0, 0, 0, 0, 0, 0, 8, 0, 0, value_kind]);
        body.extend(data.to_le_bytes());
        types.push(chunk(TABLE_TYPE, &header, &body));
    }
    let mut header = words(&[0x7f]);
    header.resize(280, 0);
    let package = chunk(TABLE_PACKAGE, &header, &types.concat());
    chunk(
        TABLE,
        &words(&[1]),
        &[strings(&pool, true), package].concat(),
    )
}

pub fn package(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

pub fn png() -> Vec<u8> {
    let mut data = Vec::new();
    let mut encoder = png::Encoder::new(&mut data, 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&[90; 16])
        .unwrap();
    data
}
