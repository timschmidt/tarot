//! The shell's screens with much on them, drawn without a display. Every theme, text size
//! and screen size must show all text, whole and readable. With `TAROT_SCREENS=DIR` the
//! pictures are kept there to be looked at.
use tarot_core::{Command, Layout, ShellModel, SystemPage, View, WindowId};
use tarot_ui::check::Stage;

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

fn screens() -> Vec<Screen> {
    let mut screens = Vec::new();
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
    ] {
        add(
            name,
            vec![Command::Menu(menu.clone()), Command::SystemPage(page)],
            &keep,
        );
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
    model.apply(Command::Menu(tarot_core::menu::Action::ToggleActivity));
    screens.push(Screen {
        name: "app-menu",
        model,
        keyboard: false,
    });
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

#[test]
fn pictures() {
    let Some(folder) = std::env::var_os("TAROT_SCREENS").map(std::path::PathBuf::from) else {
        return;
    };
    for (device, width, height, scale) in [("jelly", 480, 854, 1.5), ("pinephone", 720, 1440, 2.0)]
    {
        let folder = folder.join(device);
        std::fs::create_dir_all(&folder).unwrap();
        for screen in screens() {
            let mut stage = Stage::new(width, height, scale);
            let layout = layout(&stage, &screen);
            stage.show(|ctx| {
                tarot_ui::show(ctx, &screen.model, layout);
            });
            stage.save(&folder.join(format!("{}.png", screen.name)));
        }
        for (name, terminal, numeric) in [
            ("keyboard", false, false),
            ("keyboard-numbers", false, true),
            ("keyboard-terminal", true, false),
        ] {
            let mut stage = Stage::new(width, height / 2, scale);
            keyboard(&mut stage, terminal, numeric);
            stage.save(&folder.join(format!("{name}.png")));
        }
    }
}
