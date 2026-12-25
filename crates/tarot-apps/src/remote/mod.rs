//! A universal remote control, for phones with an infrared transmitter.
mod devices;
mod lirc;
mod signal;

use crate::kit::{self, App, Command, Glyph, Header, Identity, Row, Store, Tasks, Tone};
use devices::{Button, Device, Role};
use eframe::egui::{self, Vec2, vec2};
use lirc::Transmitter;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

pub static IDENTITY: Identity = Identity {
    id: "org.tarot.Remote",
    name: "Remote",
    icon: include_str!("../../assets/icons/remote.svg"),
};

const SAVED: &str = "remotes.json";
/// A held button repeats after this long.
const HOLD: f64 = 0.45;

#[derive(Clone, PartialEq)]
enum Page {
    Remote(usize),
    Kinds,
    Brands(String),
    Models(String, String),
    /// Trying the devices of one brand, one after the other.
    Try(String, String, usize),
    Rename(usize, String),
}

pub struct Remote {
    store: Store,
    mine: Vec<Device>,
    all: Option<Arc<Vec<Device>>>,
    loading: Tasks<Vec<Device>>,
    transmitter: Transmitter,
    failure: Arc<Mutex<Option<String>>>,
    pages: Vec<Page>,
    presses: u32,
    /// The button held down, and since when.
    held: Option<(String, f64)>,
    numbers: bool,
    removing: Option<usize>,
    filter: String,
}

impl Remote {
    pub fn new(ctx: &egui::Context) -> Self {
        let store = Store::data("remote");
        let failure = Arc::new(Mutex::new(None));
        let told = (failure.clone(), ctx.clone());
        let transmitter = Transmitter::new(move |sent| {
            if let Err(error) = sent {
                *told.0.lock().unwrap() = Some(format!("{error:#}"));
                told.1.request_repaint();
            }
        });
        let mine: Vec<Device> = store.load(SAVED);
        let pages = if mine.is_empty() {
            vec![Page::Kinds]
        } else {
            vec![Page::Remote(0)]
        };
        let mut remote = Self {
            store,
            mine,
            all: None,
            loading: Tasks::new(ctx),
            transmitter,
            failure,
            pages,
            presses: 0,
            held: None,
            numbers: false,
            removing: None,
            filter: String::new(),
        };
        remote.loading.spawn(devices::all);
        remote
    }

    fn save(&self, ctx: &egui::Context) {
        if let Err(error) = self.store.save(SAVED, &self.mine) {
            kit::notice(ctx, format!("{error:#}"));
        }
    }

    fn send(&mut self, button: &Button) {
        self.presses = self.presses.wrapping_add(1);
        self.transmitter.send(&button.signal, self.presses);
    }

    /// A key of the remote, or a gap where the device has no such button.
    #[allow(clippy::too_many_arguments)]
    fn key(
        &mut self,
        ui: &mut egui::Ui,
        device: &Device,
        role: Role,
        glyph: Option<Glyph>,
        label: &str,
        size: Vec2,
        repeats: bool,
    ) {
        let Some(button) = device.find(role).cloned() else {
            ui.add_space(size.x + ui.spacing().item_spacing.x);
            return;
        };
        let tone = if role == Role::Power {
            Tone::Stop
        } else {
            Tone::Dark
        };
        let response = kit::button_sized(ui, size, glyph, label, tone);
        kit::named(&response, &button.name);
        self.press(ui, &response, &button, repeats);
    }

    fn press(&mut self, ui: &egui::Ui, response: &egui::Response, button: &Button, repeats: bool) {
        let time = ui.input(|input| input.time);
        // An assistive program presses without a pointer to hold down.
        if tarot_ui::access::pressed(response) {
            self.send(button);
        }
        if response.is_pointer_button_down_on() {
            match &self.held {
                Some((name, _)) if *name == button.name => {}
                _ => {
                    self.held = Some((button.name.clone(), time));
                    self.send(button);
                }
            }
            let since = self.held.as_ref().map_or(time, |held| held.1);
            if repeats && time - since > HOLD {
                // Only when the last one is out: the queue must not outlast the finger.
                self.transmitter.send(&button.signal, self.presses);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(60));
        } else if self.held.as_ref().is_some_and(|held| held.0 == button.name) {
            self.held = None;
        }
    }

    fn remote_page(&mut self, ctx: &egui::Context, at: usize) {
        let Some(device) = self.mine.get(at).cloned() else {
            self.pages = vec![Page::Kinds];
            return;
        };
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(kit::roles().dark_page)
                    .inner_margin(10),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let gap = 8.0;
                        ui.spacing_mut().item_spacing = vec2(gap, gap);
                        let width = ui.available_width();
                        let third = (width - 2.0 * gap) / 3.0;
                        let size = vec2(third, 52.0);
                        let row = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
                            ui.horizontal(|ui| add(ui));
                        };
                        row(ui, &mut |ui| {
                            self.key(
                                ui,
                                &device,
                                Role::Power,
                                Some(Glyph::Power),
                                "Power",
                                size,
                                false,
                            );
                            self.key(
                                ui,
                                &device,
                                Role::Input,
                                Some(Glyph::Input),
                                "Input",
                                size,
                                false,
                            );
                            self.key(
                                ui,
                                &device,
                                Role::Mute,
                                Some(Glyph::Mute),
                                "Mute",
                                size,
                                false,
                            );
                        });
                        if self.numbers {
                            for line in [[1, 2, 3], [4, 5, 6], [7, 8, 9]] {
                                row(ui, &mut |ui| {
                                    for digit in line {
                                        self.key(
                                            ui,
                                            &device,
                                            Role::Digit(digit),
                                            None,
                                            &digit.to_string(),
                                            size,
                                            false,
                                        );
                                    }
                                });
                            }
                            row(ui, &mut |ui| {
                                self.key(ui, &device, Role::Back, None, "Back", size, false);
                                self.key(ui, &device, Role::Digit(0), None, "0", size, false);
                                self.key(ui, &device, Role::Ok, None, "OK", size, false);
                            });
                        } else {
                            for line in [
                                [
                                    (Role::Back, None, "Back"),
                                    (Role::Up, Some(Glyph::Up), "Up"),
                                    (Role::Home, Some(Glyph::Home), "Home"),
                                ],
                                [
                                    (Role::Left, Some(Glyph::Back), "Left"),
                                    (Role::Ok, None, "OK"),
                                    (Role::Right, Some(Glyph::Forward), "Right"),
                                ],
                                [
                                    (Role::Menu, None, "Menu"),
                                    (Role::Down, Some(Glyph::Down), "Down"),
                                    (Role::Info, None, "Info"),
                                ],
                            ] {
                                row(ui, &mut |ui| {
                                    for (role, glyph, label) in line {
                                        // Home repeats too: some devices look for it held
                                        // at power-on (Amlogic bootloaders enter USB
                                        // burning mode), and a held Home stays home.
                                        let repeats = glyph.is_some();
                                        self.key(ui, &device, role, glyph, label, size, repeats);
                                    }
                                });
                            }
                            let quarter = vec2((width - 3.0 * gap) / 4.0, 52.0);
                            row(ui, &mut |ui| {
                                self.key(
                                    ui,
                                    &device,
                                    Role::VolumeDown,
                                    None,
                                    "Vol −",
                                    quarter,
                                    true,
                                );
                                self.key(ui, &device, Role::VolumeUp, None, "Vol +", quarter, true);
                                self.key(
                                    ui,
                                    &device,
                                    Role::ChannelDown,
                                    None,
                                    "Ch −",
                                    quarter,
                                    true,
                                );
                                self.key(ui, &device, Role::ChannelUp, None, "Ch +", quarter, true);
                            });
                            let small = vec2((width - 4.0 * gap) / 5.0, 48.0);
                            let media = [
                                (Role::Previous, Glyph::Previous, "Previous"),
                                (Role::Rewind, Glyph::Rewind, "Rewind"),
                                (Role::Play, Glyph::Play, "Play"),
                                (Role::Pause, Glyph::Pause, "Pause"),
                                (Role::Forward, Glyph::Skip, "Forward"),
                                (Role::Next, Glyph::Next, "Next"),
                                (Role::Stop, Glyph::Stop, "Stop"),
                            ];
                            let present: Vec<_> = media
                                .into_iter()
                                .filter(|(role, ..)| device.find(*role).is_some())
                                .take(5)
                                .collect();
                            if !present.is_empty() {
                                row(ui, &mut |ui| {
                                    for (role, glyph, name) in &present {
                                        self.key(
                                            ui,
                                            &device,
                                            *role,
                                            Some(*glyph),
                                            name,
                                            small,
                                            false,
                                        );
                                    }
                                });
                            }
                        }
                        let others: Vec<Button> = device
                            .buttons
                            .iter()
                            .filter(|button| Role::of(&button.name).is_none())
                            .cloned()
                            .collect();
                        if !others.is_empty() {
                            ui.add_space(4.0);
                            let half = (width - gap) / 2.0;
                            for pair in others.chunks(2) {
                                ui.horizontal(|ui| {
                                    for button in pair {
                                        let response = kit::button_sized(
                                            ui,
                                            vec2(half, 44.0),
                                            None,
                                            &button.name,
                                            Tone::Dark,
                                        );
                                        self.press(ui, &response, button, false);
                                    }
                                });
                            }
                        }
                    });
            });
    }

    fn all(&self) -> Option<Arc<Vec<Device>>> {
        self.all.clone()
    }

    fn choose_kind(&mut self, ctx: &egui::Context) {
        let Some(all) = self.all() else {
            kit::page(ctx, |ui| {
                kit::empty(ui, Glyph::Wave, "Reading the list…", "")
            });
            return;
        };
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        for device in all.iter() {
            *kinds.entry(&device.kind).or_default() += 1;
        }
        let mut order: Vec<_> = kinds.into_iter().collect();
        // The common ones first.
        let first = [
            "TV",
            "Soundbar",
            "Receiver",
            "Projector",
            "Set-top box",
            "Air conditioner",
            "Fan",
            "Light",
        ];
        order.sort_by_key(|(kind, _)| {
            (
                first.iter().position(|common| common == kind).unwrap_or(99),
                *kind,
            )
        });
        kit::scroll(ctx, "kinds", |ui| {
            kit::inset(ui, |ui| {
                let text =
                    "Choose what to control. The phone sends from its top edge, like any remote.";
                ui.label(
                    egui::RichText::new(text)
                        .size(14.5)
                        .color(kit::roles().page_muted),
                );
            });
            for (kind, count) in order {
                if Row::new(kind)
                    .detail(&count.to_string())
                    .show(ui, kind)
                    .opened
                {
                    self.filter.clear();
                    self.pages.push(Page::Brands(kind.to_owned()));
                }
            }
        });
    }

    fn choose_brand(&mut self, ctx: &egui::Context, kind: &str) {
        let Some(all) = self.all() else { return };
        let mut brands: BTreeMap<String, (String, usize)> = BTreeMap::new();
        for device in all.iter().filter(|device| device.kind == kind) {
            brands
                .entry(device.brand.to_lowercase())
                .or_insert((device.brand.clone(), 0))
                .1 += 1;
        }
        egui::TopBottomPanel::top("filter")
            .frame(egui::Frame::NONE.fill(kit::roles().page))
            .show(ctx, |ui| {
                kit::inset(ui, |ui| {
                    kit::field(ui, &mut self.filter, "Brand", Some(Glyph::Search))
                });
            });
        let filter = self.filter.trim().to_lowercase();
        kit::scroll(ctx, kind, |ui| {
            for (brand, count) in brands
                .values()
                .filter(|(brand, _)| brand.to_lowercase().contains(&filter))
            {
                let models = if *count == 1 {
                    "1 model".into()
                } else {
                    format!("{count} models")
                };
                if Row::new(brand).detail(&models).show(ui, brand).opened {
                    self.pages
                        .push(Page::Try(kind.to_owned(), brand.clone(), 0));
                }
            }
        });
    }

    fn candidates(&self, kind: &str, brand: &str) -> Vec<Device> {
        let all = self.all().unwrap_or_default();
        let same =
            |device: &&Device| device.kind == kind && device.brand.eq_ignore_ascii_case(brand);
        let mut found: Vec<Device> = Vec::new();
        for device in all.iter().filter(same) {
            // Devices that answer the same power signal need only one try.
            let probe = device.probe().map(|button| &button.signal);
            if !found
                .iter()
                .any(|other| other.probe().map(|button| &button.signal) == probe)
            {
                found.push(device.clone());
            }
        }
        // The fullest remotes first: they are likelier to be the right one.
        found.sort_by_key(|device| std::cmp::Reverse(device.buttons.len()));
        found
    }

    fn add(&mut self, ctx: &egui::Context, device: Device) {
        let mut device = device;
        if !device
            .model
            .to_lowercase()
            .contains(&device.brand.to_lowercase())
        {
            device.model = format!("{} {}", device.brand, device.model);
        }
        self.mine.push(device);
        self.save(ctx);
        self.pages = vec![Page::Remote(self.mine.len() - 1)];
    }

    fn try_page(&mut self, ctx: &egui::Context, kind: &str, brand: &str, at: usize) {
        let candidates = self.candidates(kind, brand);
        let Some(device) = candidates.get(at).cloned() else {
            self.pages.pop();
            return;
        };
        let probe = device.probe().cloned();
        kit::scroll(ctx, (kind, brand), |ui| {
            kit::inset(ui, |ui| {
                ui.label(
                    egui::RichText::new(format!("Try {} of {}", at + 1, candidates.len()))
                        .size(19.0),
                );
                let name = probe
                    .as_ref()
                    .map_or(String::new(), |button| button.name.clone());
                let text = format!(
                    "Point the top of the phone at the {} and touch “{name}”. Did it answer?",
                    kind.to_lowercase()
                );
                ui.label(
                    egui::RichText::new(text)
                        .size(15.0)
                        .color(kit::roles().page_muted),
                );
                ui.add_space(8.0);
                if let Some(probe) = &probe {
                    let response = kit::button_sized(
                        ui,
                        vec2(ui.available_width(), 64.0),
                        Some(Glyph::Power),
                        &probe.name,
                        Tone::Stop,
                    );
                    self.press(ui, &response, probe, false);
                }
                ui.add_space(8.0);
                if kit::button(ui, "Yes, it answered", Tone::Go).clicked() {
                    self.add(ctx, device.clone());
                }
                let next = at + 1 < candidates.len();
                ui.add_enabled_ui(next, |ui| {
                    if kit::button(ui, "No, try the next", Tone::Plain).clicked() {
                        self.pages.pop();
                        self.pages
                            .push(Page::Try(kind.to_owned(), brand.to_owned(), at + 1));
                    }
                });
                if kit::button(ui, "Choose the model", Tone::Plain).clicked() {
                    self.pages
                        .push(Page::Models(kind.to_owned(), brand.to_owned()));
                }
            });
        });
    }

    fn choose_model(&mut self, ctx: &egui::Context, kind: &str, brand: &str) {
        let Some(all) = self.all() else { return };
        let models: Vec<Device> = all
            .iter()
            .filter(|device| device.kind == kind && device.brand.eq_ignore_ascii_case(brand))
            .cloned()
            .collect();
        kit::scroll(ctx, ("models", kind, brand), |ui| {
            for (at, device) in models.into_iter().enumerate() {
                let buttons = format!("{} buttons", device.buttons.len());
                if Row::new(&device.model).detail(&buttons).show(ui, at).opened {
                    self.add(ctx, device);
                }
            }
        });
    }
}

impl App for Remote {
    fn update(&mut self, ctx: &egui::Context, icon: egui::TextureId) {
        if let Some(all) = self.loading.poll() {
            self.all = Some(Arc::new(all));
        }
        if let Some(failure) = self.failure.lock().unwrap().take() {
            kit::notice(ctx, failure);
        }
        let page = self.pages.last().cloned();
        let title = match &page {
            Some(Page::Remote(at)) => self
                .mine
                .get(*at)
                .map_or(String::new(), |device| device.model.clone()),
            Some(Page::Kinds) | None => "Add a remote".into(),
            Some(Page::Brands(kind)) => kind.clone(),
            Some(Page::Models(_, brand) | Page::Try(_, brand, _)) => brand.clone(),
            Some(Page::Rename(..)) => "Rename".into(),
        };
        let on_remote = matches!(page, Some(Page::Remote(_)));
        let header = Header {
            title: &title,
            back: self.pages.len() > 1 || (!on_remote && !self.mine.is_empty()),
            action: on_remote.then_some("Rename"),
        };
        let touched = kit::header(ctx, icon, &header);
        if touched.back {
            self.pages.pop();
            if self.pages.is_empty() {
                self.pages.push(Page::Remote(0));
            }
        }
        if let (true, Some(Page::Remote(at))) = (touched.action, &page) {
            self.pages
                .push(Page::Rename(*at, self.mine[*at].model.clone()));
        }
        if let Some(Page::Remote(at)) = page {
            let commands = [
                Command::new(Glyph::List, "Other remotes").enabled(self.mine.len() > 1),
                Command::new(Glyph::Keypad, "Numbers").lit(self.numbers),
                Command::new(Glyph::Plus, "Add a remote"),
                Command::new(Glyph::Trash, "Remove this remote"),
            ];
            match kit::footer(ctx, &commands) {
                Some(0) => self.pages = vec![Page::Remote((at + 1) % self.mine.len())],
                Some(1) => self.numbers = !self.numbers,
                Some(2) => self.pages.push(Page::Kinds),
                Some(3) => self.removing = Some(at),
                _ => {}
            }
        }
        match page.clone() {
            Some(Page::Remote(at)) => self.remote_page(ctx, at),
            Some(Page::Kinds) | None => self.choose_kind(ctx),
            Some(Page::Brands(kind)) => self.choose_brand(ctx, &kind),
            Some(Page::Models(kind, brand)) => self.choose_model(ctx, &kind, &brand),
            Some(Page::Try(kind, brand, at)) => self.try_page(ctx, &kind, &brand, at),
            Some(Page::Rename(at, mut name)) => {
                kit::page(ctx, |ui| {
                    kit::inset(ui, |ui| {
                        kit::field(ui, &mut name, "Name", None);
                        if kit::button(ui, "Save", Tone::Go).clicked() && !name.trim().is_empty() {
                            self.mine[at].model = name.trim().to_owned();
                            self.save(ctx);
                            self.pages.pop();
                        }
                    });
                });
                if let Some(Page::Rename(_, kept)) = self.pages.last_mut() {
                    *kept = name;
                }
            }
        }
        if let Some(at) = self.removing {
            let name = self
                .mine
                .get(at)
                .map_or(String::new(), |device| device.model.clone());
            match kit::confirm(ctx, &format!("Remove {name}?"), "", "Remove") {
                Some(true) => {
                    self.mine.remove(at);
                    self.save(ctx);
                    self.removing = None;
                    self.pages = vec![if self.mine.is_empty() {
                        Page::Kinds
                    } else {
                        Page::Remote(0)
                    }];
                }
                Some(false) => self.removing = None,
                None => {}
            }
        }
    }
}
