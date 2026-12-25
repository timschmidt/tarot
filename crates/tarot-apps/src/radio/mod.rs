//! AM and FM radio, through the phone's radio service, on whichever bands its tuner has.
//! Headphones make the best antenna for FM.
use crate::{
    kit::{self, App, Command, Glyph, Header, Identity, Row, Store, Tone},
    player::output::{Pulse, Sink},
};
use eframe::egui::{self, vec2};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

pub static IDENTITY: Identity = Identity {
    id: "org.tarot.Radio",
    name: "Radio",
    icon: include_str!("../../assets/icons/radio.svg"),
};

/// The phone's radio service; a port names its own with TAROT_RADIO_SOCKET.
fn socket() -> String {
    std::env::var("TAROT_RADIO_SOCKET").unwrap_or_else(|_| "/run/jellystar-radio/socket".into())
}

const SAVED: &str = "kept.json";
const TUNED: &str = "tuning.json";

/// A band, in kilohertz.
#[derive(Clone, Debug, PartialEq)]
struct Band {
    name: String,
    low: u32,
    high: u32,
    step: u32,
}

impl Band {
    fn fm() -> Self {
        Self {
            name: "FM".into(),
            low: 87_500,
            high: 108_000,
            step: 100,
        }
    }

    /// FM in megahertz, AM in kilohertz, as radios show them.
    fn shown(&self, khz: u32) -> String {
        if self.high >= 30_000 {
            let mhz = format!("{:.2}", khz as f64 / 1000.0);
            let mhz = mhz.strip_suffix('0').unwrap_or(&mhz);
            format!("{mhz} MHz")
        } else {
            format!("{khz} kHz")
        }
    }

    /// Ten steps, as the big tuning keys go: 1 MHz on FM, 100 kHz on AM.
    fn big_step(&self) -> String {
        let shown = self.shown(self.step * 10);
        let number = shown.split(' ').next().unwrap_or_default();
        number.strip_suffix(".0").unwrap_or(number).to_owned()
    }
}

/// "BAND FM 76000 108000 100" lines, then "OK".
fn parse_bands(reply: &str) -> Option<Vec<Band>> {
    let mut bands = Vec::new();
    for line in reply.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["BAND", name, low, high, step] => {
                let (low, high, step) = (low.parse().ok()?, high.parse().ok()?, step.parse().ok()?);
                if name.len() <= 8 && low < high && step > 0 {
                    bands.push(Band {
                        name: (*name).to_owned(),
                        low,
                        high,
                        step,
                    });
                }
            }
            ["OK"] => return (!bands.is_empty()).then_some(bands),
            _ => return None,
        }
    }
    None
}

/// The tuner's bands, or None for a service that only knows FM in megahertz.
fn ask_bands() -> Option<Vec<Band>> {
    let stream = UnixStream::connect(socket()).ok()?;
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .ok()?;
    (&stream).write_all(b"bands\n").ok()?;
    let mut reply = String::new();
    BufReader::new(stream)
        .take(4096)
        .read_to_string(&mut reply)
        .ok()?;
    parse_bands(&reply)
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct Station {
    band: String,
    khz: u32,
    name: String,
}

/// The band last used, and where each band was left.
#[derive(Default, Deserialize, Serialize)]
struct Tuning {
    band: String,
    khz: BTreeMap<String, u32>,
}

#[derive(Default)]
struct Heard {
    playing: bool,
    signal: Option<i32>,
    station: String,
    text: String,
    error: Option<String>,
}

pub struct Radio {
    store: Store,
    bands: Vec<Band>,
    /// The service understands "listen <band> <kHz>".
    banded: bool,
    band: usize,
    khz: u32,
    tuning: Tuning,
    stations: Vec<Station>,
    heard: Arc<Mutex<Heard>>,
    stop: Arc<AtomicBool>,
}

/// The tuner's lines: "FM 101.10 MHz, RSSI -61" and "FM RDS <kind> <text>".
fn take_line(heard: &mut Heard, line: &str) {
    if let Some(rssi) = line.split("RSSI ").nth(1) {
        heard.signal = rssi.trim().parse().ok();
    } else if let Some(rds) = line.strip_prefix("FM RDS ") {
        let (kind, text) = rds.split_once(' ').unwrap_or((rds, ""));
        let text = text.trim().to_owned();
        if kind.to_lowercase().contains("text") {
            heard.text = text;
        } else {
            heard.station = text;
        }
    }
}

/// The service hung up: the tuner stopped, or another app took it.
fn ended(error: std::io::Error) -> anyhow::Error {
    if error.kind() == std::io::ErrorKind::UnexpectedEof {
        anyhow::anyhow!("The radio stopped")
    } else {
        error.into()
    }
}

fn listen(
    command: &str,
    heard: &Arc<Mutex<Heard>>,
    stop: &AtomicBool,
    ctx: &egui::Context,
) -> anyhow::Result<()> {
    let stream = UnixStream::connect(socket())
        .map_err(|_| anyhow::anyhow!("This phone's radio cannot be used yet."))?;
    (&stream).write_all(command.as_bytes())?;
    let mut reader = BufReader::new(stream);
    let mut answer = String::new();
    reader.read_line(&mut answer)?;
    if let Some(error) = answer.trim().strip_prefix("ERROR ") {
        anyhow::bail!("{error}");
    }
    let mut sink: Option<Box<dyn Sink>> = None;
    let mut data = Vec::new();
    while !stop.load(Relaxed) {
        let mut head = [0; 5];
        reader.read_exact(&mut head).map_err(ended)?;
        let length = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
        anyhow::ensure!(length <= 1 << 20, "The radio service sent nonsense");
        data.resize(length, 0);
        reader.read_exact(&mut data).map_err(ended)?;
        match head[0] {
            b'A' => {
                let sink = match &mut sink {
                    Some(sink) => sink,
                    none => none.insert(Pulse::open_at(IDENTITY.name, 32_000)?),
                };
                sink.write(&data[..data.len() - data.len() % 4])?;
                let mut heard = heard.lock().unwrap();
                if !heard.playing {
                    heard.playing = true;
                    ctx.request_repaint();
                }
            }
            b'T' => {
                take_line(&mut heard.lock().unwrap(), &String::from_utf8_lossy(&data));
                ctx.request_repaint();
            }
            _ => {}
        }
    }
    if let Some(mut sink) = sink {
        sink.discard();
    }
    Ok(())
}

impl Radio {
    pub fn new() -> Self {
        let store = Store::data("radio");
        let asked = ask_bands();
        let banded = asked.is_some();
        let bands = asked.unwrap_or_else(|| vec![Band::fm()]);
        let tuning: Tuning = store.load(TUNED);
        let band = bands
            .iter()
            .position(|band| band.name == tuning.band)
            .unwrap_or(0);
        let mut radio = Self {
            stations: store.load(SAVED),
            store,
            bands,
            banded,
            band,
            khz: 0,
            tuning,
            heard: Arc::default(),
            stop: Arc::new(AtomicBool::new(true)),
        };
        radio.choose_band(band);
        radio
    }

    fn current(&self) -> &Band {
        &self.bands[self.band]
    }

    fn choose_band(&mut self, band: usize) {
        self.band = band;
        let band = self.current().clone();
        let khz = self
            .tuning
            .khz
            .get(&band.name)
            .copied()
            .unwrap_or(match band.name.as_str() {
                "FM" => 101_100,
                _ => band.low,
            });
        self.khz = khz.clamp(band.low, band.high);
    }

    fn command(&self) -> String {
        if self.banded {
            format!("listen {} {}\n", self.current().name, self.khz)
        } else {
            format!("listen {:.1}\n", self.khz as f64 / 1000.0)
        }
    }

    fn playing(&self) -> bool {
        !self.stop.load(Relaxed)
    }

    fn start(&mut self, ctx: &egui::Context) {
        self.stop.store(true, Relaxed);
        let stop = Arc::new(AtomicBool::new(false));
        self.stop = stop.clone();
        *self.heard.lock().unwrap() = Heard::default();
        let (heard, ctx, command) = (self.heard.clone(), ctx.clone(), self.command());
        self.tuning.band = self.current().name.clone();
        self.tuning.khz.insert(self.tuning.band.clone(), self.khz);
        let _ = self.store.save(TUNED, &self.tuning);
        std::thread::spawn(move || {
            // The last one may still hold the tuner for a moment.
            let mut result = listen(&command, &heard, &stop, &ctx);
            for _ in 0..20 {
                match &result {
                    Err(error) if error.to_string().contains("in use") && !stop.load(Relaxed) => {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        result = listen(&command, &heard, &stop, &ctx);
                    }
                    _ => break,
                }
            }
            if let Err(error) = result
                && !stop.load(Relaxed)
            {
                heard.lock().unwrap().error = Some(format!("{error:#}"));
            }
            heard.lock().unwrap().playing = false;
            ctx.request_repaint();
        });
    }

    /// Move by steps, down when negative, and stay in the band.
    fn tune(&mut self, ctx: &egui::Context, steps: i64) {
        let band = self.current();
        let khz = self.khz as i64 + steps * band.step as i64;
        self.khz = khz.clamp(band.low as i64, band.high as i64) as u32;
        if self.playing() {
            self.start(ctx);
        }
    }
}

impl App for Radio {
    fn update(&mut self, ctx: &egui::Context, icon: egui::TextureId) {
        kit::header(
            ctx,
            icon,
            &Header {
                title: IDENTITY.name,
                ..Header::default()
            },
        );
        let band_name = self.current().name.clone();
        let here = |station: &Station| station.band == band_name && station.khz == self.khz;
        let saved = self.stations.iter().any(here);
        let commands = [Command::new(
            Glyph::Heart,
            if saved {
                "Forget this station"
            } else {
                "Keep this station"
            },
        )
        .lit(saved)];
        if kit::footer(ctx, &commands) == Some(0) {
            if saved {
                let (band, khz) = (band_name.clone(), self.khz);
                self.stations
                    .retain(|station| station.band != band || station.khz != khz);
            } else {
                let name = self.heard.lock().unwrap().station.clone();
                self.stations.push(Station {
                    band: band_name.clone(),
                    khz: self.khz,
                    name,
                });
                self.stations
                    .sort_by(|a, b| (&a.band, a.khz).cmp(&(&b.band, b.khz)));
            }
            if let Err(error) = self.store.save(SAVED, &self.stations) {
                kit::notice(ctx, format!("{error:#}"));
            }
        }
        let (station, text, signal, error, sounding) = {
            let heard = self.heard.lock().unwrap();
            (
                heard.station.clone(),
                heard.text.clone(),
                heard.signal,
                heard.error.clone(),
                heard.playing,
            )
        };
        let playing = self.playing();
        egui::TopBottomPanel::top("dial")
            .frame(
                egui::Frame::NONE
                    .fill(kit::roles().dark_page)
                    .inner_margin(14),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    // Bands to choose from, when the tuner has more than one.
                    if self.bands.len() > 1 {
                        ui.horizontal(|ui| {
                            for (at, band) in self.bands.clone().iter().enumerate() {
                                let tone = if at == self.band {
                                    Tone::Go
                                } else {
                                    Tone::Dark
                                };
                                let response =
                                    kit::button_sized(ui, vec2(64.0, 34.0), None, &band.name, tone);
                                kit::named(&response, &band.name);
                                if response.clicked() && at != self.band {
                                    self.choose_band(at);
                                    if self.playing() {
                                        self.start(ctx);
                                    }
                                }
                            }
                        });
                    }
                    let dial = self.current().shown(self.khz);
                    let shown = ui.label(
                        egui::RichText::new(&dial)
                            .size(40.0)
                            .color(kit::roles().text),
                    );
                    kit::readout(&shown, "Frequency", true);
                    let fm = self.current().name == "FM";
                    let under = match (&error, playing, sounding) {
                        (Some(error), _, _) => error.clone(),
                        (None, true, false) => "Tuning…".into(),
                        (None, true, true) if !station.is_empty() => station.clone(),
                        (None, true, true) => "Listening".into(),
                        (None, false, _) if fm => {
                            "Plug in headphones: they are the antenna.".into()
                        }
                        (None, false, _) => String::new(),
                    };
                    ui.label(
                        egui::RichText::new(under)
                            .size(17.0)
                            .color(kit::roles().secondary),
                    );
                    if playing && !text.is_empty() {
                        ui.label(
                            egui::RichText::new(&text)
                                .size(14.0)
                                .color(kit::roles().secondary),
                        );
                    }
                    if let Some(signal) = signal.filter(|_| playing) {
                        // The tuner says dBm: about -110 is nothing, -60 is strong.
                        let strength = ((signal + 110) as f32 / 50.0).clamp(0.0, 1.0);
                        ui.label(
                            egui::RichText::new(format!("Signal {:.0}%", strength * 100.0))
                                .size(13.0)
                                .color(kit::roles().secondary),
                        );
                    }
                    ui.add_space(8.0);
                    let width = (ui.available_width() - 4.0 * 8.0) / 5.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let size = vec2(width, 52.0);
                        let key = |ui: &mut egui::Ui, glyph, name: &str, tone| {
                            let response = kit::button_sized(
                                ui,
                                size,
                                glyph,
                                if glyph.is_some() { "" } else { name },
                                tone,
                            );
                            kit::named(&response, name);
                            response.clicked()
                        };
                        let big = self.current().big_step();
                        if key(ui, None, &format!("−{big}"), Tone::Dark) {
                            self.tune(ctx, -10);
                        }
                        if key(ui, Some(Glyph::Back), "Down a step", Tone::Dark) {
                            self.tune(ctx, -1);
                        }
                        let (glyph, name) = if playing {
                            (Glyph::Stop, "Stop")
                        } else {
                            (Glyph::Play, "Listen")
                        };
                        if key(ui, Some(glyph), name, Tone::Go) {
                            if playing {
                                self.stop.store(true, Relaxed);
                            } else {
                                self.start(ctx);
                            }
                        }
                        if key(ui, Some(Glyph::Forward), "Up a step", Tone::Dark) {
                            self.tune(ctx, 1);
                        }
                        if key(ui, None, &format!("+{big}"), Tone::Dark) {
                            self.tune(ctx, 10);
                        }
                    });
                });
            });
        let stations = self.stations.clone();
        kit::scroll(ctx, "stations", |ui| {
            kit::section(ui, "Kept stations");
            if stations.is_empty() {
                kit::inset(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Keep a station with the heart below.")
                            .color(kit::roles().page_muted),
                    )
                });
            }
            for station in stations {
                // Stations of a band the tuner lacks stay kept, but are not shown.
                let Some(band) = self.bands.iter().position(|band| band.name == station.band)
                else {
                    continue;
                };
                let current = band == self.band && station.khz == self.khz;
                let title = self.bands[band].shown(station.khz);
                if Row::new(&title)
                    .subtitle(&station.name)
                    .marked(current)
                    .show(ui, (&station.band, station.khz))
                    .opened
                {
                    self.band = band;
                    self.khz = station.khz;
                    self.start(ctx);
                }
            }
        });
    }

    fn closing(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_are_read_and_shown() {
        let bands = parse_bands("BAND FM 76000 108000 100\nBAND AM 530 1710 10\nOK\n").unwrap();
        assert_eq!(bands.len(), 2);
        assert_eq!(bands[0].shown(101_100), "101.1 MHz");
        assert_eq!(bands[0].shown(87_550), "87.55 MHz");
        assert_eq!(
            (bands[0].big_step().as_str(), bands[1].big_step().as_str()),
            ("1", "100")
        );
        assert_eq!(bands[1].shown(1010), "1010 kHz");
        assert_eq!(
            parse_bands("ERROR Say listen and a frequency in MHz\n"),
            None
        );
        assert_eq!(parse_bands("OK\n"), None);
        assert_eq!(parse_bands("BAND FM 108000 76000 100\nOK\n"), None);
    }

    #[test]
    fn the_tuners_lines_are_understood() {
        let mut heard = Heard::default();
        take_line(&mut heard, "FM 101.10 MHz, RSSI -61");
        take_line(&mut heard, "FM RDS station WXYZ FM");
        take_line(&mut heard, "FM RDS text Now: the long way home");
        assert_eq!(heard.signal, Some(-61));
        assert_eq!(
            (heard.station.as_str(), heard.text.as_str()),
            ("WXYZ FM", "Now: the long way home")
        );
    }
}
