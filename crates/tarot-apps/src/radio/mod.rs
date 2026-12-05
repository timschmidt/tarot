//! FM radio, through the phone's radio service. Headphones make the best antenna.
use crate::{
    kit::{self, App, Command, Glyph, Header, Identity, Row, Store, Tone},
    player::output::{Pulse, Sink},
};
use eframe::egui::{self, vec2};
use std::{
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

const SOCKET: &str = "/run/jellystar-radio/socket";
const LOWEST: f32 = 87.5;
const HIGHEST: f32 = 108.0;
const SAVED: &str = "stations.json";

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
    /// Tenths of a megahertz, so that equal ones are equal.
    tenths: u32,
    stations: Vec<(u32, String)>,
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

fn listen(
    tenths: u32,
    heard: &Arc<Mutex<Heard>>,
    stop: &AtomicBool,
    ctx: &egui::Context,
) -> anyhow::Result<()> {
    let stream = UnixStream::connect(SOCKET)
        .map_err(|_| anyhow::anyhow!("This phone's radio cannot be used yet."))?;
    (&stream).write_all(format!("listen {}.{}\n", tenths / 10, tenths % 10).as_bytes())?;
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
        reader.read_exact(&mut head)?;
        let length = u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize;
        anyhow::ensure!(length <= 1 << 20, "The radio service sent nonsense");
        data.resize(length, 0);
        reader.read_exact(&mut data)?;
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
        let tenths = store.load::<Option<u32>>("tuned.json").unwrap_or(1011);
        Self {
            stations: store.load(SAVED),
            store,
            tenths,
            heard: Arc::default(),
            stop: Arc::new(AtomicBool::new(true)),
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
        let (heard, ctx, tenths) = (self.heard.clone(), ctx.clone(), self.tenths);
        let _ = self.store.save("tuned.json", &Some(tenths));
        std::thread::spawn(move || {
            // The last one may still hold the tuner for a moment.
            let mut result = listen(tenths, &heard, &stop, &ctx);
            for _ in 0..20 {
                match &result {
                    Err(error) if error.to_string().contains("in use") && !stop.load(Relaxed) => {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        result = listen(tenths, &heard, &stop, &ctx);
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

    fn tune(&mut self, ctx: &egui::Context, tenths: u32) {
        self.tenths = tenths.clamp((LOWEST * 10.0) as u32, (HIGHEST * 10.0) as u32);
        if self.playing() {
            self.start(ctx);
        }
    }

    fn mhz(tenths: u32) -> String {
        format!("{}.{}", tenths / 10, tenths % 10)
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
        let saved = self
            .stations
            .iter()
            .any(|(tenths, _)| *tenths == self.tenths);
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
                self.stations.retain(|(tenths, _)| *tenths != self.tenths);
            } else {
                let name = self.heard.lock().unwrap().station.clone();
                self.stations.push((self.tenths, name));
                self.stations.sort();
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
            .frame(egui::Frame::NONE.fill(kit::DARK_PAGE).inner_margin(14))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(format!("{} MHz", Self::mhz(self.tenths)))
                            .size(40.0)
                            .color(kit::ON_DARK),
                    );
                    let under = match (&error, playing, sounding) {
                        (Some(error), _, _) => error.clone(),
                        (None, true, false) => "Tuning…".into(),
                        (None, true, true) if !station.is_empty() => station.clone(),
                        (None, true, true) => "Listening".into(),
                        (None, false, _) => "Plug in headphones: they are the antenna.".into(),
                    };
                    ui.label(
                        egui::RichText::new(under)
                            .size(17.0)
                            .color(tarot_ui::theme::SECONDARY),
                    );
                    if playing && !text.is_empty() {
                        ui.label(
                            egui::RichText::new(&text)
                                .size(14.0)
                                .color(tarot_ui::theme::SECONDARY),
                        );
                    }
                    if let Some(signal) = signal.filter(|_| playing) {
                        // The tuner says dBm: about -110 is nothing, -60 is strong.
                        let strength = ((signal + 110) as f32 / 50.0).clamp(0.0, 1.0);
                        ui.label(
                            egui::RichText::new(format!("Signal {:.0}%", strength * 100.0))
                                .size(13.0)
                                .color(tarot_ui::theme::SECONDARY),
                        );
                    }
                    ui.add_space(8.0);
                    let width = (ui.available_width() - 4.0 * 8.0) / 5.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let size = vec2(width, 52.0);
                        let mut key = |ui: &mut egui::Ui, glyph, name: &str, tone| {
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
                        if key(ui, None, "−1", Tone::Dark) {
                            self.tune(ctx, self.tenths.saturating_sub(10));
                        }
                        if key(ui, Some(Glyph::Back), "Down 0.1", Tone::Dark) {
                            self.tune(ctx, self.tenths.saturating_sub(1));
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
                        if key(ui, Some(Glyph::Forward), "Up 0.1", Tone::Dark) {
                            self.tune(ctx, self.tenths + 1);
                        }
                        if key(ui, None, "+1", Tone::Dark) {
                            self.tune(ctx, self.tenths + 10);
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
                            .color(kit::MUTED),
                    )
                });
            }
            for (tenths, name) in stations {
                let current = tenths == self.tenths;
                let title = format!("{} MHz", Self::mhz(tenths));
                if Row::new(&title)
                    .subtitle(&name)
                    .marked(current)
                    .show(ui, tenths)
                    .opened
                {
                    self.tenths = tenths;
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
