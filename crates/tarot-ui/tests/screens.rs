//! The shell's screens with much on them, drawn without a display. Every theme, text size
//! and screen size must show all text, whole and readable. With `TAROT_SCREENS=DIR` the
//! pictures are kept there to be looked at.
use tarot_core::appearance::{Settings, TextSize};
use tarot_core::portal::{Question, Wish};
use tarot_core::{Command, Layout, ShellModel, SystemPage, View, WindowId};
use tarot_ui::{
    check::{Fault, PANELS, Stage, looks},
    theme,
};

struct Screen {
    name: &'static str,
    model: ShellModel,
    keyboard: bool,
}

fn application(id: &str, name: &str) -> tarot_core::Application {
    tarot_core::Application {
        id: format!("org.example.{id}.desktop"),
        name: name.into(),
        description: format!("Open {name}"),
        icon: None,
        keywords: vec![],
        unavailable: None,
    }
}

fn notification(
    id: u32,
    app: &str,
    summary: &str,
    body: &str,
) -> tarot_core::notifications::Notification {
    tarot_core::notifications::Notification {
        id,
        source: id,
        revision: 1,
        app_name: app.into(),
        summary: summary.into(),
        body: body.into(),
        actions: vec![tarot_core::notifications::Action {
            key: "default".into(),
            label: "Open".into(),
        }],
        urgent: false,
        live: true,
        orphaned: false,
    }
}

fn launch(id: &str, message: &str, pending: bool) -> tarot_core::launch::LaunchFeedback {
    tarot_core::launch::LaunchFeedback {
        generation: 1,
        application_id: id.into(),
        message: message.into(),
        pending,
        running: false,
        left: false,
        arguments: vec![],
    }
}

fn base() -> ShellModel {
    let mut model = ShellModel::default();
    model.clock_label = "12:48".into();
    model.date_label = "Wednesday, September 30".into();
    model.calendar_day = Some(30);
    model.lock_available = true;
    model.keyboard_available = true;
    model.applications = [
        ("calls", "Phone"),
        ("contacts", "Contacts"),
        ("geary", "Mail"),
        ("calendar", "Calendar"),
        ("firefox", "Web Browser"),
        ("chatty", "Messages"),
        ("camera", "Camera"),
        ("photos", "Photos and Videos"),
        ("music", "Music"),
        ("clocks", "Clocks"),
        ("settings", "Settings"),
        ("nautilus", "Files"),
        ("console", "Terminal"),
        ("maps", "Maps"),
        ("weather", "Weather"),
        ("reader", "Document Reader"),
    ]
    .into_iter()
    .map(|(id, name)| application(id, name))
    .collect();
    model.applications.last_mut().unwrap().unavailable = Some("Not installed".into());
    model.favorites.applications = ["calls", "geary", "firefox"]
        .map(|id| format!("org.example.{id}.desktop"))
        .to_vec();
    model.favorites_saved = true;
    let power = &mut model.power;
    power.enabled = true;
    power.battery.available = true;
    power.battery.present = true;
    power.battery.percent = Some(64);
    power.battery.state = tarot_core::power::ChargeState::Discharging;
    power.battery.external_power = Some(false);
    power.brightness.maximum = 100;
    power.brightness.actual = Some(60);
    power.brightness.can_set = true;
    model.sensors.enabled = true;
    model.sensors.available = true;
    model.sensors.has_accelerometer = true;
    model.airplane.available = true;
    let display = &mut model.display;
    display.idle_configurable = true;
    display.panel_power_available = true;
    display.settings_available = true;
    display.settings_saved = true;
    display.sleep_available = true;
    display.sleep_policy.available = true;
    display.sleep_policy.enabled = Some(false);
    display.boot.available = true;
    display.boot.current = Some(tarot_core::display::BootDestination::Tarot);
    model.notifications.available = true;
    model.notifications.settings_available = true;
    model.notifications.settings_saved = true;
    model.launcher.available = true;
    model.launcher.saved = true;
    model.buttons_lights.capabilities = tarot_core::buttons_lights::Capabilities {
        programmable_key: true,
        flashlight: true,
        notification_light: true,
        lamps: vec![("lampbelt".into(), "Lamp belt".into())],
        missing: vec!["Side light".into()],
    };
    model.android.available = true;
    model.android.settings_available = true;
    model.android.settings_saved = true;
    let network = &mut model.network;
    network.enabled = true;
    network.available = true;
    network.radio = true;
    network.hardware = true;
    network.state = tarot_core::network::State::Connected;
    network.scan_permission = tarot_core::network::Permission::Yes;
    network.control_permission = tarot_core::network::Permission::Yes;
    network.radio_permission = tarot_core::network::Permission::Yes;
    network.create_permission = tarot_core::network::Permission::Yes;
    network.networks = [
        ("Harbour House", 82, true),
        ("Library public network", 41, false),
    ]
    .into_iter()
    .zip(1..)
    .map(
        |((label, strength, connected), id)| tarot_core::network::Network {
            id,
            label: label.into(),
            strength,
            security: tarot_core::network::Security::Personal,
            connected,
            profiles: if connected {
                vec![tarot_core::network::Profile {
                    id: 7,
                    label: label.into(),
                }]
            } else {
                vec![]
            },
            password_kind: Some(tarot_core::network::PasswordKind::Psk),
        },
    )
    .collect();
    network.active_profile = Some(7);
    let audio = &mut model.audio;
    audio.enabled = true;
    audio.available = true;
    let device = |id, label: &str| tarot_core::audio::Output {
        id,
        label: label.into(),
        percent: 55,
        muted: false,
        default: true,
        ports: ["Speaker", "Headphones"]
            .into_iter()
            .zip(1..)
            .map(|(label, id)| tarot_core::audio::Port {
                id,
                label: label.into(),
                available: tarot_core::audio::Availability::Yes,
                active: id == 1,
            })
            .collect(),
    };
    audio.outputs = vec![device(1, "Built-in Audio")];
    audio.inputs = vec![device(2, "Built-in Microphone")];
    let bluetooth = &mut model.bluetooth;
    bluetooth.enabled = true;
    bluetooth.available = true;
    bluetooth.agent_available = true;
    bluetooth.selected_adapter = Some(1);
    bluetooth.adapters = vec![tarot_core::bluetooth::Adapter {
        id: 1,
        label: "Phone".into(),
        powered: true,
        discovering: false,
        discoverable: false,
    }];
    bluetooth.devices = [("Kitchen speaker", true), ("Keyboard K380", false)]
        .into_iter()
        .zip(1..)
        .map(|((label, paired), id)| tarot_core::bluetooth::Device {
            id,
            label: label.into(),
            paired,
            trusted: paired,
            connected: paired,
            blocked: false,
        })
        .collect();
    model
}

fn with_cards(mut model: ShellModel) -> ShellModel {
    for (id, title) in [
        (1, "Letters to the harbour office"),
        (2, "Terminal"),
        (3, "Weather"),
    ] {
        model.add_window(WindowId(id), title.into(), format!("org.example.{id}"));
    }
    model
}

fn phone_apps(model: &mut ShellModel) {
    use tarot_core::people;
    for (id, name) in [
        (people::PHONE, "Phone"),
        (people::MESSAGES, "Messages"),
        (people::CONTACTS, "Contacts"),
    ] {
        let mut app = application(id, name);
        app.id = id.into();
        model.applications.push(app);
    }
}

fn found() -> tarot_core::people::Found {
    use tarot_core::people::{Conversation, Found, Person, Thread};
    let person = |card: &str, name: &str| Person {
        card: card.into(),
        name: name.into(),
        number: "+15550109999".into(),
        detail: "Mobile · +1 555 010 9999".into(),
    };
    Found {
        people: vec![
            person("1", "Mara Ellis"),
            person("2", "Maralinde Featherstonehaugh-Cholmondeley"),
        ],
        conversations: vec![Conversation {
            thread: Thread {
                service: "sms".into(),
                account: String::new(),
                peer: "+15550109999".into(),
            },
            name: "Mara Ellis".into(),
            text: "The orchid needs water on Friday, and the fern does not".into(),
        }],
    }
}

/// As a program sends it, over GTK's protocol or KDE's.
fn own_menu() -> tarot_core::app_menu::State {
    use tarot_core::app_menu::{Kind, Node, Stamp, State, Status};
    let node = |id, label: &str, enabled, checked, kind| Node {
        id,
        label: label.into(),
        enabled,
        checked,
        kind,
    };
    State {
        owner: Some(WindowId(1)),
        stamp: Stamp {
            source: 1,
            revision: 1,
        },
        status: Status::Available,
        nodes: vec![
            node(1, "File", true, false, Kind::Submenu(vec![])),
            node(2, "Show the toolbar", true, true, Kind::Action),
            node(3, "Undo", false, false, Kind::Action),
            node(
                4,
                "Compare with the newest saved version of this document",
                true,
                false,
                Kind::Action,
            ),
        ],
    }
}

fn screens() -> Vec<Screen> {
    let mut screens = Vec::new();
    let mut screens_of_people = Vec::new();
    let mut add = |name, commands: Vec<Command>, change: &dyn Fn(&mut ShellModel)| {
        let mut model = base();
        change(&mut model);
        let keyboard = commands
            .iter()
            .any(|c| matches!(c, Command::ShellTextFocus(true)));
        for command in commands {
            model.apply(command);
        }
        screens.push(Screen {
            name,
            model,
            keyboard,
        });
    };
    let keep = |_: &mut ShellModel| {};
    let notices = |model: &mut ShellModel| {
        model.notifications.items = vec![
            notification(
                1,
                "Messages",
                "Mara Ellis",
                "Tea at five? I will bring the letters.",
            ),
            notification(
                2,
                "Calendar",
                "Harbour walk with the neighbours at seven",
                "",
            ),
        ];
    };
    let menu = tarot_core::menu::Action::ToggleDevice;
    add("home", vec![], &keep);
    add("launcher", vec![Command::Launcher], &keep);
    add(
        "favorites",
        vec![Command::Launcher, Command::EditFavorites(true)],
        &keep,
    );
    add("notice-rail", vec![], &notices);
    add("notice-banner", vec![], &|model| {
        notices(model);
        model.notifications.banner = Some((1, 1));
    });
    add(
        "dashboard",
        vec![Command::NotificationsOpen(true)],
        &|model| {
            notices(model);
            model.media.available = true;
            model.media.players = vec![tarot_core::media::Player {
                id: 1,
                identity: "Music".into(),
                title: "The long way round the bay in winter".into(),
                artist: "Harbour Choir".into(),
                status: tarot_core::media::Status::Playing,
                can_pause: true,
                can_go_next: true,
                ..Default::default()
            }];
        },
    );
    add(
        "dashboard-empty",
        vec![Command::NotificationsOpen(true)],
        &keep,
    );
    add(
        "search",
        vec![
            Command::JustType(tarot_core::search::Action::Open),
            Command::SearchApplications("m".into()),
            Command::ShellTextFocus(true),
        ],
        &notices,
    );
    add(
        "search-long",
        vec![
            Command::JustType(tarot_core::search::Action::Open),
            Command::SearchApplications("wi".into()),
        ],
        &keep,
    );
    let typed = |text: &str| {
        vec![
            Command::JustType(tarot_core::search::Action::Open),
            Command::SearchApplications(text.into()),
        ]
    };
    for (name, text) in [("search-people", "mara"), ("search-number", "555 010 9999")] {
        let mut model = base();
        phone_apps(&mut model);
        for command in typed(text) {
            model.apply(command);
        }
        if name == "search-people" {
            model.search.found = found();
        }
        screens_of_people.push(Screen {
            name,
            model,
            keyboard: false,
        });
    }
    add("launcher-empty", vec![Command::Launcher], &|model| {
        model.applications.clear();
    });
    add("menu-device", vec![Command::Menu(menu.clone())], &keep);
    add(
        "menu-activity",
        vec![Command::Menu(tarot_core::menu::Action::ToggleActivity)],
        &keep,
    );
    add("volume", vec![], &|model| {
        model.volume_feedback = Some(tarot_core::audio::KeyFeedback {
            percent: Some(40),
            muted: false,
            pending: false,
            failed: false,
        });
        model.launch_feedback = Some(launch("a", "Document Reader could not be started", false));
    });
    add("launch-pending", vec![], &|model| {
        model.launch_feedback = Some(launch("org.example.geary.desktop", "", true));
    });
    add("launch-failed", vec![], &|model| {
        model.launch_feedback = Some(launch(
            "org.example.firefox.desktop",
            "Its program is missing: /usr/lib/example/web-browser",
            false,
        ));
    });
    for (name, page) in [
        ("menu-power", SystemPage::Power),
        ("menu-wifi", SystemPage::Wifi),
        ("menu-audio", SystemPage::Audio),
        ("menu-bluetooth", SystemPage::Bluetooth),
        ("menu-android", SystemPage::Android),
        ("menu-buttons", SystemPage::ButtonsLights),
        ("menu-appearance", SystemPage::Appearance),
    ] {
        add(
            name,
            vec![Command::Menu(menu.clone()), Command::SystemPage(page)],
            &keep,
        );
    }
    let asks = [
        ("question-picture", Wish::Screenshot),
        (
            "question-access",
            Wish::Access {
                title: "Allow Document Reader to use the camera?".into(),
                subtitle: "It wants to take photos and to scan letters.".into(),
                body: "This can be changed later.".into(),
                allow: "Grant access".into(),
                deny: "Deny access".into(),
            },
        ),
        (
            "question-open",
            Wish::OpenWith {
                what: "The harbour office's opening hours.pdf".into(),
                apps: base()
                    .applications
                    .iter()
                    .take(3)
                    .map(|app| app.id.trim_end_matches(".desktop").to_owned())
                    .collect(),
                last: None,
            },
        ),
    ];
    for (id, (name, wish)) in (1..).zip(asks) {
        let mut model = with_cards(base());
        model.show_question(Question {
            id,
            app_id: "org.example.DocumentReader".into(),
            wish,
        });
        assert!(model.portal.question.is_some());
        screens.push(Screen {
            name,
            model,
            keyboard: false,
        });
    }
    let mut model = with_cards(base());
    model.apply(Command::Overview);
    screens.push(Screen {
        name: "overview",
        model,
        keyboard: false,
    });
    let mut model = with_cards(base());
    model.apply(Command::Activate(WindowId(1)));
    assert!(matches!(model.view, View::App(_)));
    screens.push(Screen {
        name: "app",
        model: model.clone(),
        keyboard: false,
    });
    let mut own = model.clone();
    own.update_app_menu(own_menu());
    model.apply(Command::Menu(tarot_core::menu::Action::ToggleActivity));
    screens.push(Screen {
        name: "app-menu",
        model,
        keyboard: false,
    });
    own.apply(Command::Menu(tarot_core::menu::Action::ToggleActivity));
    assert!(own.app_menu_current());
    screens.push(Screen {
        name: "app-own-menu",
        model: own,
        keyboard: false,
    });
    screens.extend(screens_of_people);
    screens
}

fn layout(stage: &Stage, screen: &Screen) -> Layout {
    let units = stage.units();
    Layout {
        width: units.x,
        height: units.y,
        keyboard_height: if screen.keyboard {
            220.0_f32.min(units.y * 0.45)
        } else {
            0.0
        },
        notification_height: 0.0,
    }
}

fn keyboard(stage: &mut Stage, terminal: bool, numeric: bool) {
    let mut keys = tarot_ui::keyboard::KeyboardUi::default();
    let mut controls = tarot_ui::keyboard::terminal::Controls::default();
    stage.show(|ctx| {
        if terminal {
            keys.show_terminal(ctx, &mut controls);
        } else {
            keys.show(ctx, numeric, false);
        }
    });
}

/// Every screen in turn, laid out for this panel.
fn each(size: [u32; 2], scale: f32, mut look: impl FnMut(&str, &Stage)) {
    // As in a session: one screen follows the other in the same program.
    let mut stage = Stage::new(size[0], size[1], scale);
    for screen in screens() {
        let layout = layout(&stage, &screen);
        stage.show(|ctx| {
            tarot_ui::show(ctx, &screen.model, layout);
        });
        // A screen without what it is here for would pass every check.
        let wanted = match screen.name {
            "search-people" => "+1 555 010 9999",
            "search-number" => "Open Messages with this number",
            "app-own-menu" => "Undo",
            _ => "",
        };
        let there = |line: &tarot_ui::check::Line| line.text.contains(wanted);
        assert!(stage.lines().iter().any(there), "{}: {wanted}", screen.name);
        look(screen.name, &stage);
    }
    for (name, message) in [
        ("start", None),
        ("start-again", Some("Starting the lock screen again…")),
    ] {
        let mut stage = Stage::new(size[0], size[1], scale);
        let units = stage.units();
        stage.show(|ctx| tarot_ui::identity::show(ctx, units, message));
        look(name, &stage);
    }
    for (name, terminal, numeric) in [
        ("keyboard", false, false),
        ("keyboard-numbers", false, true),
        ("keyboard-terminal", true, false),
    ] {
        let height = if terminal { 288.0 } else { 240.0 };
        let mut stage = Stage::new(size[0], (height * scale) as u32, scale);
        keyboard(&mut stage, terminal, numeric);
        look(name, &stage);
    }
}

#[test]
fn text_fits_every_panel_at_every_size() {
    let mut faults = Vec::new();
    for text in TextSize::ALL {
        // Themes change colours only.
        theme::set(Settings {
            text,
            ..Default::default()
        });
        for (panel, size, scale) in PANELS {
            each(size, scale, |screen, stage| {
                // Rows of keys end where they start: at the same small margin.
                if let Some(line) = stage.lines().into_iter().find(|line| {
                    screen.starts_with("keyboard") && line.ink.right() > stage.units().x - 4.0
                }) {
                    faults.push(format!("{panel} {screen} {text:?}: outside {line:?}"));
                }
                for fault in stage.misplaced() {
                    faults.push(format!("{panel} {screen} {text:?}: {fault:?}"));
                }
            });
        }
    }
    assert!(faults.is_empty(), "{}: {faults:#?}", faults.len());
}

#[test]
fn text_can_be_read_in_every_theme() {
    let mut faults = Vec::new();
    for look in looks() {
        theme::set(look);
        let (_, size, scale) = PANELS[1];
        each(size, scale, |screen, stage| {
            for fault in stage.faint() {
                // A command that does not work now is asked for 3, as in the roles' own test.
                if matches!(&fault, Fault::Faint(text, found) if text == "Undo" && *found >= 3.0) {
                    continue;
                }
                faults.push(format!("{screen} {look:?}: {fault:?}"));
            }
        });
    }
    assert!(faults.is_empty(), "{}: {faults:#?}", faults.len());
}

/// In the look that the settings file at `TAROT_SETTINGS` has.
#[test]
fn pictures() {
    let Some(folder) = std::env::var_os("TAROT_SCREENS").map(std::path::PathBuf::from) else {
        return;
    };
    let _ = theme::follow::start();
    let (_, size, scale) = PANELS[1];
    each(size, scale, |screen, stage| {
        stage.save(&folder.join(format!("{screen}.png")));
    });
}
