//! Every app's pages, drawn without a display. With `TAROT_SCREENS=DIR` the pictures are
//! kept there to be looked at.
use crate::kit::{self, App};
use eframe::egui;
use std::{fs, path::Path, process::Command, time::Duration};
use tarot_core::{
    appearance::{Settings, TextSize},
    portal::Purpose,
};
use tarot_ui::{
    check::{PANELS, Stage, looks},
    theme,
};

/// The pages: a name, the app, and what is touched to get there.
const PAGES: &[(&str, &str, &[&str])] = &[
    ("alarms", "alarms", &[]),
    ("calculator", "calculator", &[]),
    ("camera", "camera", &[]),
    ("contacts", "contacts", &[]),
    ("fingerprints", "fingerprints", &[]),
    ("messages", "messages", &[]),
    ("music", "music", &[]),
    ("phone", "phone", &[]),
    ("podcasts", "podcasts", &[]),
    ("radio", "radio", &[]),
    ("remote", "remote", &[]),
    ("tags", "tags", &[]),
    ("alarm", "alarms", &["7:00"]),
    ("pomodoro", "alarms", &["Pomodoro"]),
    ("sum", "calculator", &["7", "×", "8", "=", "+", "9"]),
    ("contact", "contacts", &["Mara Ellis"]),
    ("contact-new", "contacts", &["Add a contact"]),
    ("messages-thread", "messages", &["Mara Ellis"]),
    ("messages-new", "messages", &["New message"]),
    ("messages-accounts", "messages", &["Chat accounts"]),
    ("phone-typed", "phone", &["5", "5", "5", "0", "1"]),
    ("phone-recent", "phone", &["Recent"]),
    ("choose", "choose", &[]),
    ("choose-places", "choose", &["Places"]),
    ("choose-save", "choose-save", &[]),
    ("choose-new-folder", "choose-save", &["New folder"]),
    ("podcasts-add", "podcasts", &["Add a show"]),
];

fn create(app: &str, ctx: &egui::Context) -> Box<dyn App> {
    match app {
        "alarms" => Box::new(crate::alarms::Alarms::new()),
        "calculator" => Box::<crate::calculator::Calculator>::default(),
        "camera" => Box::new(crate::camera::Camera::new(ctx)),
        "choose" => crate::choose::sample(ctx, Purpose::Open),
        "choose-save" => crate::choose::sample(ctx, Purpose::Save),
        "contacts" => Box::new(crate::contacts::Contacts::new(None, None)),
        "fingerprints" => Box::new(crate::fingerprints::Fingerprints::new(ctx)),
        "messages" => Box::new(crate::messages::Messages::new(ctx, None, None)),
        "music" => Box::new(crate::music::Music::new(ctx)),
        "phone" => Box::new(crate::phone::Phone::new(ctx, None)),
        "podcasts" => Box::new(crate::podcasts::Podcasts::new(ctx)),
        "radio" => Box::new(crate::radio::Radio::new()),
        "remote" => Box::new(crate::remote::Remote::new(ctx)),
        "tags" => Box::new(crate::tags::Tags::new(ctx)),
        _ => unreachable!("{app}"),
    }
}

/// Something in every app that keeps something.
fn fill(home: &Path) {
    let data = home.join("data");
    let write = |path: &str, text: &str| {
        let path = data.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "tarot-contacts/cards/mara.vcf",
        "BEGIN:VCARD\nFN:Mara Ellis\nTEL;TYPE=CELL:+1 555 010 9999\nEMAIL:mara@example.org\nEND:VCARD\n",
    );
    write(
        "tarot-contacts/cards/office.vcf",
        "BEGIN:VCARD\nFN:Harbour office\nTEL;TYPE=WORK:+1 555 010 1234\nEND:VCARD\n",
    );
    write(
        "tarot-messages/messages.jsonl",
        concat!(
            r#"{"peer":"+15550109999","text":"Tea at five? I will bring the letters.","at":"2026-09-30T10:00:00Z","outgoing":false}"#,
            "\n",
            r#"{"peer":"+15550109999","text":"On my way","at":"2026-09-30T10:05:00Z","outgoing":true}"#,
            "\n",
            r#"{"peer":"+15550109999","text":"Bring the key too","at":"2026-09-30T10:06:00Z","outgoing":true,"failed":true}"#,
            "\n",
            r#"{"peer":"+15550101234","text":"The harbour is closed today.","at":"2026-09-29T10:00:00Z","outgoing":false}"#,
            "\n",
        ),
    );
    write(
        "tarot-phone/calls.jsonl",
        concat!(
            r#"{"number":"+15550109999","incoming":true,"missed":true,"at":"2026-09-30T09:00:00Z","seconds":0}"#,
            "\n",
            r#"{"number":"+15550101234","incoming":false,"missed":false,"at":"2026-09-29T09:00:00Z","seconds":75}"#,
            "\n",
        ),
    );
    write(
        "tarot-alarms/alarms.json",
        concat!(
            r#"[{"id":1,"hour":7,"minute":0,"days":31,"label":"Work","enabled":true},"#,
            r#"{"id":2,"hour":9,"minute":30,"days":96,"label":"","enabled":false}]"#
        ),
    );
    write(
        "tarot-radio/kept.json",
        r#"[{"band":"FM","khz":94200,"name":"Harbour FM"}]"#,
    );
}

/// One app's window. It may still be waiting for its own background work.
struct Window {
    stage: Stage,
    app: Box<dyn App>,
    icon: egui::TextureHandle,
}

impl Window {
    fn open(app: &str, [width, height]: [u32; 2], scale: f32) -> Self {
        let stage = Stage::new(width, height, scale);
        kit::prepare(&stage.ctx);
        let icon = stage.ctx.load_texture(
            "icon",
            egui::ColorImage::filled([8, 8], egui::Color32::GRAY),
            egui::TextureOptions::LINEAR,
        );
        let app = create(app, &stage.ctx);
        let mut window = Self { stage, app, icon };
        for _ in 0..3 {
            window.settle();
            std::thread::sleep(Duration::from_millis(60));
        }
        window.settle();
        window
    }

    fn frame(&mut self, events: Vec<egui::Event>) {
        let (app, icon) = (&mut self.app, self.icon.id());
        self.stage.frame(events, |ctx| {
            app.update(ctx, icon);
            kit::widgets::show_notice(ctx);
            kit::report::write(ctx);
        });
    }

    fn settle(&mut self) {
        for _ in 0..4 {
            self.frame(Vec::new());
        }
    }

    fn controls() -> Vec<(String, egui::Pos2)> {
        let report = std::env::var_os("TAROT_APPS_REPORT").unwrap();
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(report).unwrap_or_default()).unwrap_or_default();
        let number = |value: &serde_json::Value| value.as_f64().unwrap_or_default() as f32;
        report
            .as_array()
            .into_iter()
            .flatten()
            .map(|control| {
                (
                    control["name"].as_str().unwrap_or_default().to_owned(),
                    egui::pos2(number(&control["x"]), number(&control["y"])),
                )
            })
            .collect()
    }

    fn touch(&mut self, name: &str) {
        let controls = Self::controls();
        let Some((_, pos)) = controls.iter().find(|control| control.0 == name) else {
            panic!("no {name} among {controls:?}");
        };
        let button = |pressed| egui::Event::PointerButton {
            pos: *pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.frame(vec![egui::Event::PointerMoved(*pos), button(true)]);
        self.frame(vec![button(false), egui::Event::PointerGone]);
        self.settle();
    }
}

/// Run a test below again on its own, with a home that is not anybody's.
fn alone(test: &str) {
    let home = tempfile::tempdir().unwrap();
    fill(home.path());
    let path = |name: &str| home.path().join(name);
    let nowhere = "unix:path=/nonexistent";
    let done = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("screens::{test}"),
            "--ignored",
            "--nocapture",
        ])
        .env("HOME", home.path())
        .env("XDG_DATA_HOME", path("data"))
        .env("XDG_CACHE_HOME", path("cache"))
        .env("XDG_CONFIG_HOME", path("config"))
        .env("XDG_RUNTIME_DIR", home.path())
        .env("TAROT_APPS_REPORT", path("controls.json"))
        .env("DBUS_SESSION_BUS_ADDRESS", nowhere)
        .env("DBUS_SYSTEM_BUS_ADDRESS", nowhere)
        .env("PULSE_SERVER", "unix:/nonexistent")
        .status()
        .unwrap();
    assert!(done.success());
}

/// What the shell leaves of a panel for an app.
fn window([width, height]: [u32; 2], scale: f32) -> [u32; 2] {
    [width, height - (62.0 * scale) as u32]
}

fn page((_, app, touches): &(&str, &str, &[&str])) -> Window {
    theme::set(Settings::default());
    let (_, size, scale) = PANELS[1];
    let mut page = Window::open(app, window(size, scale), scale);
    for touch in *touches {
        page.touch(touch);
    }
    page
}

#[test]
#[ignore = "run by the tests below"]
fn check() {
    let mut faults = Vec::new();
    for named in PAGES {
        let name = named.0;
        let mut page = page(named);
        for text in TextSize::ALL {
            // Themes change colours only.
            theme::set(Settings {
                text,
                ..Default::default()
            });
            kit::prepare(&page.stage.ctx);
            for (panel, size, scale) in PANELS {
                let [width, height] = window(size, scale);
                page.stage.resize(width, height, scale);
                page.settle();
                for fault in page.stage.misplaced() {
                    faults.push(format!("{panel} {name} {text:?}: {fault:?}"));
                }
            }
        }
        for look in looks() {
            theme::set(look);
            kit::prepare(&page.stage.ctx);
            let (_, size, scale) = PANELS[1];
            let [width, height] = window(size, scale);
            page.stage.resize(width, height, scale);
            page.settle();
            for fault in page.stage.faint() {
                // The page behind a dialog is dimmed on purpose; the dialog is not.
                let dialog = ["New folder", "Folder name", "Make it", "Cancel "];
                if name == "choose-new-folder"
                    && !dialog
                        .iter()
                        .any(|words| format!("{fault:?}").contains(words))
                {
                    continue;
                }
                faults.push(format!("{name} {look:?}: {fault:?}"));
            }
        }
    }
    assert!(faults.is_empty(), "{}: {faults:#?}", faults.len());
}

#[test]
fn text_fits_every_panel_and_can_be_read_in_every_theme() {
    alone("check");
}

#[test]
#[ignore = "run by the test below"]
fn draw() {
    let folder = std::path::PathBuf::from(std::env::var_os("TAROT_SCREENS").unwrap());
    for named in PAGES {
        let mut page = page(named);
        if std::env::var_os("TAROT_SCREENS_CONTROLS").is_some() {
            let names: Vec<_> = Window::controls().into_iter().map(|c| c.0).collect();
            println!("{}: {names:?}", named.0);
        }
        // In the look that the settings file at `TAROT_SETTINGS` has.
        let _ = theme::follow::start();
        kit::prepare(&page.stage.ctx);
        page.settle();
        page.stage
            .save(&folder.join(format!("app-{}.png", named.0)));
    }
}

#[test]
fn pictures() {
    if std::env::var_os("TAROT_SCREENS").is_some() {
        alone("draw");
    }
}
