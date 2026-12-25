//! Photos and videos with the phone's cameras.
mod service;

use crate::kit::{self, App, Glyph, Header, Identity, Pictures, Tasks, store};
use eframe::egui::{self, Color32, Rect, Sense, Vec2, pos2};
use std::{
    io::{Read, Write},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::Instant,
};
use tarot_ui::access;

pub static IDENTITY: Identity = Identity {
    id: "org.tarot.Camera",
    name: "Camera",
    icon: include_str!("../../../../docs/Tarot_Design_Packet/icons/camera.svg"),
};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Photo,
    Video,
}

enum Heard {
    Frame(egui::ColorImage),
    Stopped(Option<String>),
    Saved(Result<PathBuf, String>),
}

pub struct Camera {
    tasks: Tasks<Heard>,
    preview: Option<egui::TextureHandle>,
    /// Set to end the preview or the recording.
    stop: Arc<AtomicBool>,
    streaming: bool,
    rear: bool,
    flash: bool,
    mode: Mode,
    busy: Option<&'static str>,
    recording: Option<Instant>,
    last: Option<PathBuf>,
    pictures: Pictures,
    viewing: Option<usize>,
    error: Option<String>,
}

fn folder(key: &str, fallback: &str) -> PathBuf {
    store::user_folder(key, fallback).join("Camera")
}

fn name(prefix: &str, kind: &str) -> String {
    let now = jiff::Zoned::now();
    format!("{prefix}_{}.{kind}", now.strftime("%Y%m%d_%H%M%S"))
}

/// The sensors lie on their sides; the front one also shows a mirror image.
fn orientation(rear: bool) -> (u8, bool) {
    if rear { (1, false) } else { (3, true) }
}

impl Camera {
    pub fn new(ctx: &egui::Context) -> Self {
        let mut camera = Self {
            tasks: Tasks::new(ctx),
            preview: None,
            stop: Arc::new(AtomicBool::new(false)),
            streaming: false,
            rear: true,
            flash: false,
            mode: Mode::Photo,
            busy: None,
            recording: None,
            last: None,
            pictures: Pictures::new(ctx, 1600),
            viewing: None,
            error: None,
        };
        camera.last = camera.shots().into_iter().next();
        if service::present() {
            camera.start_preview();
        } else {
            camera.error = Some("This phone's cameras cannot be used yet.".into());
        }
        camera
    }

    fn which(&self) -> &'static str {
        if self.rear { "rear" } else { "front" }
    }

    fn start_preview(&mut self) {
        self.stop = Arc::new(AtomicBool::new(false));
        self.streaming = true;
        let (stop, reporter, camera) = (self.stop.clone(), self.tasks.reporter(), self.which());
        let (turns, mirror) = orientation(self.rear);
        std::thread::spawn(move || {
            let result = (|| {
                let mut preview = service::Preview::open(camera)?;
                let mut skipped = 0;
                while !stop.load(Relaxed) {
                    let frame = preview.frame()?;
                    // Every other frame is enough for a finder, and saves the battery.
                    skipped += 1;
                    if skipped % 2 == 0
                        && !reporter.send(Heard::Frame(service::picture(frame, turns, mirror)))
                    {
                        break;
                    }
                }
                anyhow::Ok(())
            })();
            reporter.send(Heard::Stopped(
                result.err().map(|error| format!("{error:#}")),
            ));
        });
    }

    fn stop_preview(&mut self) {
        self.stop.store(true, Relaxed);
        self.streaming = false;
    }

    fn take_photo(&mut self) {
        self.stop_preview();
        self.busy = Some("Taking the photo…");
        let (camera, flash, reporter) =
            (self.which(), self.flash && self.rear, self.tasks.reporter());
        std::thread::spawn(move || {
            let saved = (|| {
                let mut picture = service::still(camera, flash)?;
                // The sensors lie on their sides: rear turned right, front turned left.
                service::set_orientation(&mut picture, if camera == "rear" { 6 } else { 8 });
                let folder = folder("XDG_PICTURES_DIR", "Pictures");
                std::fs::create_dir_all(&folder)?;
                let path = folder.join(name("IMG", "jpg"));
                store::write_whole(&path, &picture)?;
                anyhow::Ok(path)
            })();
            reporter.send(Heard::Saved(saved.map_err(|error| format!("{error:#}"))));
        });
    }

    fn record(&mut self) {
        if self.recording.is_some() {
            self.stop.store(true, Relaxed);
            self.busy = Some("Saving the video…");
            return;
        }
        self.stop_preview();
        self.stop = Arc::new(AtomicBool::new(false));
        self.recording = Some(Instant::now());
        let (camera, stop, reporter) = (self.which(), self.stop.clone(), self.tasks.reporter());
        std::thread::spawn(move || {
            let saved = (|| {
                let folder = folder("XDG_VIDEOS_DIR", "Videos");
                std::fs::create_dir_all(&folder)?;
                let path = folder.join(name("VID", "mp4"));
                let mut stream = service::record(camera)?;
                let mut file = std::fs::File::create(&path)?;
                let mut buffer = vec![0; 1 << 16];
                while !stop.load(Relaxed) {
                    let length = stream.read(&mut buffer)?;
                    if length == 0 {
                        break;
                    }
                    file.write_all(&buffer[..length])?;
                }
                file.sync_all()?;
                anyhow::Ok(path)
            })();
            reporter.send(Heard::Saved(saved.map_err(|error| format!("{error:#}"))));
        });
    }

    /// Photos and videos, newest first.
    fn shots(&self) -> Vec<PathBuf> {
        let mut shots: Vec<PathBuf> = [
            folder("XDG_PICTURES_DIR", "Pictures"),
            folder("XDG_VIDEOS_DIR", "Videos"),
        ]
        .iter()
        .flat_map(|folder| std::fs::read_dir(folder).into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|kind| kind == "jpg" || kind == "mp4")
        })
        .collect();
        shots.sort_by_key(|path| {
            std::cmp::Reverse(path.file_name().map(|name| {
                name.to_string_lossy()
                    .split_once('_')
                    .map(|(_, rest)| rest.to_owned())
                    .unwrap_or_default()
            }))
        });
        shots
    }

    fn listen(&mut self, ctx: &egui::Context) {
        let mut newest = None;
        while let Some(heard) = self.tasks.poll() {
            match heard {
                Heard::Frame(image) => newest = Some(image),
                Heard::Stopped(error) => {
                    if self.streaming
                        && let Some(error) = error
                    {
                        self.error = Some(error);
                        self.streaming = false;
                    }
                }
                Heard::Saved(result) => {
                    self.busy = None;
                    self.recording = None;
                    match result {
                        Ok(path) => self.last = Some(path),
                        Err(error) => kit::notice(ctx, error),
                    }
                    self.start_preview();
                }
            }
        }
        if let Some(image) = newest {
            match &mut self.preview {
                Some(texture) => texture.set(image, egui::TextureOptions::LINEAR),
                None => {
                    self.preview =
                        Some(ctx.load_texture("finder", image, egui::TextureOptions::LINEAR))
                }
            }
        }
    }

    fn viewer(&mut self, ctx: &egui::Context, at: usize) {
        let shots = self.shots();
        let Some(path) = shots.get(at).cloned() else {
            self.viewing = None;
            return;
        };
        let video = path.extension().is_some_and(|kind| kind == "mp4");
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::BLACK))
            .show(ctx, |ui| {
                let area = ui.max_rect();
                let response = ui.interact(area, ui.id().with("photo"), Sense::click_and_drag());
                kit::named(&response, if video { "Play the video" } else { "Photo" });
                if video {
                    Glyph::Video.paint(ui.painter(), area.center(), 80.0, Color32::GRAY);
                    if response.clicked() {
                        let _ = std::process::Command::new("xdg-open").arg(&path).spawn();
                    }
                } else {
                    let key = path.to_string_lossy().into_owned();
                    let file = path.clone();
                    if let Some(picture) = self
                        .pictures
                        .get(ctx, &key, move || std::fs::read(file).ok())
                    {
                        let size = picture.size_vec2();
                        let fit = (area.width() / size.x).min(area.height() / size.y);
                        let shown = Rect::from_center_size(area.center(), size * fit);
                        ui.painter().image(
                            picture.id(),
                            shown,
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                }
                if response.drag_stopped() {
                    let moved = response.drag_delta().x + ui.input(|input| input.pointer.delta().x);
                    let total = ui
                        .input(|input| {
                            input
                                .pointer
                                .press_origin()
                                .zip(input.pointer.interact_pos())
                                .map(|(a, b)| b.x - a.x)
                        })
                        .unwrap_or(moved);
                    if total < -40.0 && at + 1 < shots.len() {
                        self.viewing = Some(at + 1);
                    } else if total > 40.0 && at > 0 {
                        self.viewing = Some(at - 1);
                    }
                }
            });
        let commands = [
            kit::Command::new(Glyph::Back, "Newer").enabled(at > 0),
            kit::Command::new(Glyph::Trash, "Delete"),
            kit::Command::new(Glyph::Forward, "Older").enabled(at + 1 < shots.len()),
        ];
        match kit::footer(ctx, &commands) {
            Some(0) => self.viewing = Some(at - 1),
            Some(1) => {
                if std::fs::remove_file(&path).is_ok() {
                    self.last = self.shots().into_iter().next();
                    self.viewing = if self.shots().is_empty() {
                        None
                    } else {
                        Some(at.min(self.shots().len() - 1))
                    };
                }
            }
            Some(2) => self.viewing = Some(at + 1),
            _ => {}
        }
    }

    fn finder(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::BLACK))
            .show(ctx, |ui| {
                let area = ui.max_rect();
                let controls = 120.0;
                let view = Rect::from_min_max(area.min, pos2(area.max.x, area.max.y - controls));
                if let Some(error) = &self.error {
                    access::news(ui, "state", view, error);
                    ui.put(view.shrink(16.0), |ui: &mut egui::Ui| {
                        let error = egui::RichText::new(error)
                            .size(16.0)
                            .color(Color32::LIGHT_GRAY);
                        tarot_ui::theme::centered(ui, ui.available_size(), error, 6)
                    });
                } else if let (Some(preview), true) = (&self.preview, self.streaming) {
                    let size = preview.size_vec2();
                    let fit = (view.width() / size.x).min(view.height() / size.y);
                    let shown = Rect::from_center_size(view.center(), size * fit);
                    ui.painter().image(
                        preview.id(),
                        shown,
                        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    let text = self.busy.unwrap_or(if self.recording.is_some() {
                        "Recording"
                    } else {
                        "Starting the camera…"
                    });
                    access::news(ui, "state", view, text);
                    ui.painter().text(
                        view.center(),
                        egui::Align2::CENTER_CENTER,
                        text,
                        egui::FontId::proportional(18.0),
                        Color32::LIGHT_GRAY,
                    );
                }
                if let Some(since) = self.recording {
                    ctx.request_repaint_after(std::time::Duration::from_millis(500));
                    let time = kit::clock(since.elapsed().as_secs_f64());
                    ui.painter().circle_filled(
                        pos2(view.center().x - 34.0, view.top() + 24.0),
                        6.0,
                        Color32::RED,
                    );
                    ui.painter().text(
                        pos2(view.center().x - 22.0, view.top() + 24.0),
                        egui::Align2::LEFT_CENTER,
                        time,
                        egui::FontId::proportional(18.0),
                        Color32::WHITE,
                    );
                }
                // The row of controls.
                let bar = Rect::from_min_max(pos2(area.min.x, view.max.y), area.max);
                let center = bar.center();
                let ready = self.busy.is_none() && self.error.is_none();
                let shutter = Rect::from_center_size(center, Vec2::splat(72.0));
                let response = ui.interact(
                    shutter,
                    ui.id().with("shutter"),
                    if ready {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                kit::named(
                    &response,
                    if self.mode == Mode::Photo {
                        "Take a photo"
                    } else if self.recording.is_some() {
                        "Stop"
                    } else {
                        "Record"
                    },
                );
                ui.painter()
                    .circle_stroke(center, 34.0, (4.0, Color32::WHITE));
                let (glyph, color) = match (self.mode, self.recording.is_some()) {
                    (Mode::Photo, _) => (Glyph::Shutter, Color32::WHITE),
                    (Mode::Video, false) => (Glyph::Record, Color32::from_rgb(220, 60, 50)),
                    (Mode::Video, true) => (Glyph::Stop, Color32::from_rgb(220, 60, 50)),
                };
                glyph.paint(
                    ui.painter(),
                    center,
                    if response.is_pointer_button_down_on() {
                        50.0
                    } else {
                        58.0
                    },
                    if ready { color } else { Color32::DARK_GRAY },
                );
                if response.clicked() {
                    match self.mode {
                        Mode::Photo => self.take_photo(),
                        Mode::Video => self.record(),
                    }
                }
                // The last shot, to look at.
                let thumb =
                    Rect::from_center_size(pos2(bar.left() + 48.0, center.y), Vec2::splat(52.0));
                if let Some(last) = self.last.clone() {
                    let key = last.to_string_lossy().into_owned();
                    let video = last.extension().is_some_and(|kind| kind == "mp4");
                    let picture = if video {
                        None
                    } else {
                        self.pictures
                            .get(ctx, &key, move || std::fs::read(last).ok())
                    };
                    kit::picture_or_glyph(ui.painter(), thumb, 8, picture, Glyph::Video);
                    let response = ui.interact(thumb, ui.id().with("last"), Sense::click());
                    kit::named(&response, "Photos");
                    if response.clicked() && self.recording.is_none() {
                        self.viewing = Some(0);
                    }
                }
                // Front or back, and the flash.
                let turn = Rect::from_center_size(
                    pos2(bar.right() - 48.0, center.y - 22.0),
                    Vec2::splat(40.0),
                );
                let flash = Rect::from_center_size(
                    pos2(bar.right() - 48.0, center.y + 24.0),
                    Vec2::splat(40.0),
                );
                let idle = ready && self.recording.is_none();
                let turned = ui.interact(turn, ui.id().with("turn"), Sense::click());
                kit::named(&turned, "Switch camera");
                Glyph::Turn.paint(
                    ui.painter(),
                    turn.center(),
                    30.0,
                    if idle {
                        Color32::WHITE
                    } else {
                        Color32::DARK_GRAY
                    },
                );
                if turned.clicked() && idle {
                    self.stop_preview();
                    self.rear = !self.rear;
                    self.preview = None;
                    self.start_preview();
                }
                if self.rear && self.mode == Mode::Photo {
                    let flashed = ui.interact(flash, ui.id().with("flash"), Sense::click());
                    kit::named(&flashed, "Flash");
                    access::describe(&flashed, |node| node.set_toggled(self.flash.into()));
                    Glyph::Flash.paint(
                        ui.painter(),
                        flash.center(),
                        28.0,
                        if self.flash {
                            Color32::from_rgb(250, 215, 90)
                        } else {
                            Color32::GRAY
                        },
                    );
                    if flashed.clicked() {
                        self.flash = !self.flash;
                    }
                }
            });
    }
}

impl App for Camera {
    fn update(&mut self, ctx: &egui::Context, icon: egui::TextureId) {
        self.pictures.poll(ctx);
        self.listen(ctx);
        let header = Header {
            title: if self.viewing.is_some() {
                "Photos"
            } else {
                IDENTITY.name
            },
            back: self.viewing.is_some(),
            ..Header::default()
        };
        if kit::header(ctx, icon, &header).back {
            self.viewing = None;
        }
        if let Some(at) = self.viewing {
            self.viewer(ctx, at);
            return;
        }
        if self.recording.is_none() && self.busy.is_none() {
            egui::TopBottomPanel::top("modes")
                .exact_height(40.0)
                .frame(egui::Frame::NONE.fill(Color32::BLACK))
                .show(ctx, |ui| {
                    kit::tabs_inline(
                        ui,
                        &[(Mode::Photo, "Photo"), (Mode::Video, "Video")],
                        &mut self.mode,
                    );
                });
        }
        self.finder(ctx);
    }

    fn closing(&mut self) {
        self.stop.store(true, Relaxed);
    }
}
