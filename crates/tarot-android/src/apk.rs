//! What Tarot needs to know about an app package before Android has seen it.
use crate::{
    chunk::Value,
    drawable::Drawings,
    table::{ANY_DENSITY, Candidate, Table},
    xml::{Attribute, Event, events},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::io::{Cursor, Read, Seek};
use zip::ZipArchive;

// Attribute names are framework resources; their text can be stripped.
const LABEL: u32 = 0x0101_0001;
const ICON: u32 = 0x0101_0002;
const NAME: u32 = 0x0101_0003;
const ENABLED: u32 = 0x0101_000e;
const MIN_SDK: u32 = 0x0101_020c;
const VERSION_CODE: u32 = 0x0101_021b;

const MAX_MANIFEST: u64 = 4 << 20;
const MAX_TABLE: u64 = 64 << 20;
pub(crate) const MAX_ICON: u64 = 2 << 20;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Info {
    pub package: String,
    /// The activity a launcher would open, with its package spelled out.
    pub activity: String,
    pub label: String,
    pub version_code: u32,
    pub min_sdk: u32,
    /// Native code, such as `arm64-v8a`. An app without any runs everywhere.
    pub abis: Vec<String>,
}

impl Info {
    /// The app's activity for a shell. Package and activity were checked to hold
    /// nothing a shell would act on, except `$` in the name of an inner class.
    pub fn quoted_component(&self) -> String {
        format!("{}/{}", self.package, self.activity).replace('$', "\\$")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Icon {
    Png(Vec<u8>),
    Svg(String),
}

#[derive(Debug)]
pub struct Apk {
    pub info: Info,
    pub icon: Option<Icon>,
}

/// `org.example.app`: at least two identifiers joined by dots. It is used in
/// paths, container names and Android's shell.
pub fn valid_package(name: &str) -> bool {
    name.len() <= 200
        && name.contains('.')
        && name.split('.').all(|part| {
            part.starts_with(|first: char| first.is_ascii_alphabetic())
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        })
}

fn valid_activity(name: &str) -> bool {
    name.len() <= 300
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'$'))
}

pub(crate) fn read_entry<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    name: &str,
    limit: u64,
) -> Result<Vec<u8>> {
    let entry = zip
        .by_name(name)
        .with_context(|| format!("no {name} in the package"))?;
    let mut data = Vec::new();
    entry.take(limit + 1).read_to_end(&mut data)?;
    ensure!(data.len() as u64 <= limit, "{name} is too large");
    Ok(data)
}

#[derive(Default)]
struct Manifest {
    package: String,
    version_code: u32,
    min_sdk: u32,
    label: Option<(Value, Option<String>)>,
    icon: Option<Value>,
    activity: Option<String>,
}

fn attribute(attributes: &[Attribute], id: u32) -> Option<&Attribute> {
    attributes.iter().find(|attribute| attribute.id == id)
}

fn number(attributes: &[Attribute], id: u32) -> u32 {
    match attribute(attributes, id).map(|attribute| (attribute.value, &attribute.text)) {
        Some((Value::Other(number), _)) => number,
        Some((_, Some(text))) => text.parse().unwrap_or(0),
        _ => 0,
    }
}

impl Manifest {
    fn parse(data: &[u8]) -> Result<Self> {
        let mut manifest = Self::default();
        let mut path: Vec<String> = Vec::new();
        let mut activity: Option<String> = None;
        let (mut main, mut launcher) = (false, false);
        for event in events(data)? {
            let (element, attributes) = match event {
                Event::Start(element, attributes) => (element, attributes),
                Event::End => {
                    match path.pop().as_deref() {
                        Some("intent-filter")
                            if main && launcher && manifest.activity.is_none() =>
                        {
                            manifest.activity = activity.clone();
                        }
                        Some("activity" | "activity-alias") => activity = None,
                        _ => {}
                    }
                    continue;
                }
            };
            let name = || attribute(&attributes, NAME).and_then(|name| name.text.as_deref());
            match (path.len(), element.as_str()) {
                (0, "manifest") => {
                    manifest.version_code = number(&attributes, VERSION_CODE);
                    manifest.package = attributes
                        .iter()
                        .find(|attribute| attribute.id == 0 && attribute.name == "package")
                        .and_then(|attribute| attribute.text.clone())
                        .unwrap_or_default();
                }
                (1, "uses-sdk") => manifest.min_sdk = number(&attributes, MIN_SDK),
                (1, "application") => {
                    manifest.label = attribute(&attributes, LABEL)
                        .map(|label| (label.value, label.text.clone()));
                    manifest.icon = attribute(&attributes, ICON).map(|icon| icon.value);
                }
                (2, "activity" | "activity-alias") => {
                    let enabled = attribute(&attributes, ENABLED)
                        .is_none_or(|enabled| enabled.value != Value::Other(0));
                    activity = name().filter(|_| enabled).map(str::to_owned);
                }
                (3, "intent-filter") => (main, launcher) = (false, false),
                (4, "action") => main |= name() == Some("android.intent.action.MAIN"),
                (4, "category") => {
                    launcher |= name() == Some("android.intent.category.LAUNCHER");
                }
                _ => {}
            }
            ensure!(path.len() < 64, "manifest nested too deeply");
            path.push(element);
        }
        Ok(manifest)
    }
}

/// English or the app's default language, then whatever comes first.
fn text_for_label(candidates: Vec<Candidate>) -> Option<String> {
    let rank = |candidate: &Candidate| match &candidate.language {
        b"en" => 0,
        [0, 0] => 1,
        _ => 2,
    };
    candidates
        .into_iter()
        .min_by_key(rank)
        .map(|found| found.value)
}

/// The sharpest bitmap, or else a drawing.
fn icon<R: Read + Seek>(
    zip: &mut ZipArchive<R>,
    table: Option<&Table<'_>>,
    files: Vec<Candidate>,
) -> Option<Icon> {
    let drawings: Vec<String> = files.iter().map(|file| file.value.clone()).collect();
    if let Some(png) = icon_png(zip, files) {
        return Some(Icon::Png(png));
    }
    let mut reader = Drawings::new(zip, table?);
    let mut drawings = drawings.into_iter().take(16);
    drawings.find_map(|file| reader.icon(&file)).map(Icon::Svg)
}

fn icon_png<R: Read + Seek>(zip: &mut ZipArchive<R>, mut files: Vec<Candidate>) -> Option<Vec<u8>> {
    files.retain(|file| file.density != ANY_DENSITY);
    files.sort_by_key(|file| std::cmp::Reverse(file.density));
    files.into_iter().take(16).find_map(|file| {
        let data = read_entry(zip, &file.value, MAX_ICON).ok()?;
        if data.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(data)
        } else if data.get(8..12) == Some(b"WEBP") {
            webp_to_png(&data).ok()
        } else {
            None
        }
    })
}

fn webp_to_png(data: &[u8]) -> Result<Vec<u8>> {
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(data))?;
    let (width, height) = decoder.dimensions();
    ensure!(width <= 1024 && height <= 1024, "icon too large");
    let mut pixels = vec![0; decoder.output_buffer_size().context("icon too large")?];
    decoder.read_image(&mut pixels)?;
    let mut output = Vec::new();
    let mut encoder = png::Encoder::new(&mut output, width, height);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_color(if decoder.has_alpha() {
        png::ColorType::Rgba
    } else {
        png::ColorType::Rgb
    });
    encoder.write_header()?.write_image_data(&pixels)?;
    Ok(output)
}

impl Apk {
    pub fn read(source: impl Read + Seek) -> Result<Self> {
        let mut zip = ZipArchive::new(source).context("not an Android package")?;
        let manifest = read_entry(&mut zip, "AndroidManifest.xml", MAX_MANIFEST)?;
        let manifest = Manifest::parse(&manifest).context("unreadable manifest")?;
        let package = manifest.package;
        ensure!(valid_package(&package), "invalid package name {package:?}");
        let activity = match manifest.activity {
            Some(name) if name.starts_with('.') => format!("{package}{name}"),
            Some(name) if name.contains('.') => name,
            Some(name) => format!("{package}.{name}"),
            None => bail!("{package} has nothing to open from a launcher"),
        };
        ensure!(valid_activity(&activity), "invalid activity {activity:?}");

        // An app can do without resources; a broken table only costs its looks.
        let table = read_entry(&mut zip, "resources.arsc", MAX_TABLE).unwrap_or_default();
        let table = Table::parse(&table).ok();
        let resolve = |value: Value| match (value, &table) {
            (Value::Reference(id), Some(table)) => table.strings(id).unwrap_or_default(),
            _ => Vec::new(),
        };
        let label = manifest
            .label
            .and_then(|(value, text)| text.or_else(|| text_for_label(resolve(value))))
            .map(|label| {
                let clean = label.split_whitespace().collect::<Vec<_>>().join(" ");
                clean.chars().filter(|c| !c.is_control()).take(80).collect()
            })
            .filter(|label: &String| !label.is_empty())
            .unwrap_or_else(|| package.clone());
        let icon = manifest
            .icon
            .and_then(|value| icon(&mut zip, table.as_ref(), resolve(value)));
        let mut abis: Vec<String> = zip
            .file_names()
            .filter_map(|name| {
                Some(
                    name.ok()?
                        .strip_prefix("lib/")?
                        .split_once('/')?
                        .0
                        .to_owned(),
                )
            })
            .collect();
        abis.sort();
        abis.dedup();
        Ok(Self {
            info: Info {
                package,
                activity,
                label,
                version_code: manifest.version_code,
                min_sdk: manifest.min_sdk,
                abis,
            },
            icon,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;

    #[test]
    fn only_ordinary_package_names_are_accepted() {
        for name in ["org.fdroid.fdroid", "a.b", "com.example_1.App2"] {
            assert!(valid_package(name), "{name}");
        }
        for name in [
            "", "app", "a..b", ".a.b", "a.b.", "a.1b", "a.b/c", "a.b;id", "a.b c", "a.é",
        ] {
            assert!(!valid_package(name), "{name}");
        }
        assert!(!valid_package(&format!("a.{}", "b".repeat(200))));
    }

    #[test]
    fn anything_but_a_package_is_refused_with_a_reason() {
        assert!(Apk::read(Cursor::new(b"not a zip file".as_slice())).is_err());
        let mut empty = zip::ZipWriter::new(Cursor::new(Vec::new()));
        empty
            .start_file("classes.dex", zip::write::SimpleFileOptions::default())
            .unwrap();
        let bytes = empty.finish().unwrap().into_inner();
        let error = Apk::read(Cursor::new(bytes)).unwrap_err();
        assert!(error.to_string().contains("AndroidManifest.xml"), "{error}");
    }

    fn labels() -> Vec<u8> {
        fixture::table(&[
            (1, b"de", 0, "Rechner"),
            (1, b"en", 0, "  Pocket\n calculator "),
            (1, &[0, 0], 0, "Calculator"),
            (2, &[0, 0], 160, "res/small.png"),
            (2, &[0, 0], 640, "res/large.png"),
            (2, &[0, 0], ANY_DENSITY, "res/vector.xml"),
        ])
    }

    #[test]
    fn a_package_is_described_from_its_manifest_and_best_resources() {
        let (manifest, table) = (fixture::manifest("org.example.calc", ".Main"), labels());
        let large = fixture::png();
        let apk = Apk::read(Cursor::new(fixture::package(&[
            ("AndroidManifest.xml", &manifest),
            ("resources.arsc", &table),
            ("res/small.png", b"\x89PNG\r\n\x1a\nsmall"),
            ("res/large.png", &large),
            ("res/vector.xml", b"\x03\0"),
            ("lib/x86_64/libc.so", b""),
            ("lib/arm64-v8a/libc.so", b""),
        ])))
        .unwrap();
        assert_eq!(
            apk.info,
            Info {
                package: "org.example.calc".into(),
                activity: "org.example.calc.Main".into(),
                label: "Pocket calculator".into(),
                version_code: 42,
                min_sdk: 26,
                abis: vec!["arm64-v8a".into(), "x86_64".into()],
            }
        );
        assert_eq!(apk.icon, Some(Icon::Png(large)));
    }

    #[test]
    fn damaged_resources_cost_the_label_and_icon_but_not_the_app() {
        let manifest = fixture::manifest("org.example.calc", "org.example.Other");
        let mut table = labels();
        for damage in [0, 1, 40, table.len() / 2, table.len() - 1] {
            table.truncate(table.len() - damage.min(table.len()));
            let apk = Apk::read(Cursor::new(fixture::package(&[
                ("AndroidManifest.xml", &manifest),
                ("resources.arsc", &table),
            ])))
            .unwrap();
            assert_eq!(apk.info.activity, "org.example.Other");
            assert!(!apk.info.label.is_empty());
            assert_eq!(apk.icon, None);
        }
    }

    #[test]
    fn names_that_could_leave_their_place_are_refused() {
        for (package, activity) in [
            ("../../etc", ".Main"),
            ("org.example.a;reboot", ".Main"),
            ("org.example.calc", "a.b';reboot;'"),
            ("org.example.calc", "a.b c"),
        ] {
            let manifest = fixture::manifest(package, activity);
            let bytes = fixture::package(&[("AndroidManifest.xml", &manifest)]);
            assert!(
                Apk::read(Cursor::new(bytes)).is_err(),
                "{package} {activity}"
            );
        }
    }

    /// Run with `TAROT_FUZZ_SEEDS=fuzz/seeds/apk` to refresh the fuzzer's start.
    #[test]
    fn fuzz_seed_is_current() {
        let (manifest, table) = (fixture::manifest("org.example.calc", ".Main"), labels());
        let drawing = crate::drawable::tests::vector("M2,2L22,2z");
        let lengths = [manifest.len(), table.len()].map(|length| (length as u16).to_le_bytes());
        let seed = [lengths.as_flattened(), &manifest, &table, &drawing].concat();
        if let Some(directory) = std::env::var_os("TAROT_FUZZ_SEEDS") {
            std::fs::write(std::path::Path::new(&directory).join("package"), &seed).unwrap();
        }
        let saved = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fuzz/seeds/apk/package");
        // The packaged source does not carry the fuzzing directory.
        if let Ok(saved) = std::fs::read(saved) {
            assert_eq!(saved, seed);
        }
    }
}
