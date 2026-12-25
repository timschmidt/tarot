use super::{tree::Tree, *};
use egui::{Pos2, Vec2};
use std::time::Duration;
use tarot_core::{
    Application, Command, Layout, ShellModel, SystemPage, View, WindowId,
    menu::Action as Menu,
    notifications::{self, Incoming, Store},
    portal::{Answer, Wish},
};

const SIZE: Vec2 = Vec2::new(320.0, 569.0);

fn layout(model: &ShellModel) -> Layout {
    Layout {
        width: SIZE.x,
        height: SIZE.y,
        notification_height: 0.0,
        keyboard_height: if model.credential_keyboard_visible()
            || model.shell_text_focus && model.view == View::Launcher
        {
            240.0
        } else {
            0.0
        },
    }
}

fn frame(
    ctx: &egui::Context,
    model: &ShellModel,
    events: Vec<egui::Event>,
) -> (Vec<Command>, Tree) {
    let mut commands = Vec::new();
    ctx.enable_accesskit();
    crate::prepare_pointer_input(ctx, &events);
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, SIZE)),
        events,
        focused: true,
        ..Default::default()
    };
    let output = ctx.run(input, |ctx| {
        commands = crate::show(ctx, model, layout(model));
    });
    let update = output.platform_output.accesskit_update;
    (commands, Tree::new(update.expect("a description")))
}

fn settled(ctx: &egui::Context, model: &ShellModel) -> Tree {
    for _ in 0..3 {
        frame(ctx, model, vec![]);
    }
    frame(ctx, model, vec![]).1
}

/// Press a control by name and carry out what the shell makes of it.
fn press(ctx: &egui::Context, model: &mut ShellModel, name: &str) -> Vec<Command> {
    let control = settled(ctx, model).get(name);
    assert!(control.presses(), "{name:?} cannot be pressed");
    let (commands, _) = frame(ctx, model, vec![control.press()]);
    for command in commands.clone() {
        model.apply(command);
    }
    commands
}

fn model() -> ShellModel {
    let mut model = ShellModel::default();
    model.clock_label = "9:41".into();
    model.date_label = "Thursday, December 24".into();
    for (id, name) in [("a.desktop", "Notes"), ("b.desktop", "Maps")] {
        model.applications.push(Application {
            id: id.into(),
            name: name.into(),
            description: format!("About {name}"),
            icon: None,
            keywords: vec![],
            unavailable: None,
        });
    }
    model.favorites.applications.push("a.desktop".into());
    model.add_window(WindowId(1), "Letter".into(), "editor".into());
    model.add_window(WindowId(2), "Photo".into(), "viewer".into());
    let mut store = Store::default();
    let incoming = Incoming {
        app_name: "Mail".into(),
        summary: "Lunch?".into(),
        body: "At the usual place".into(),
        actions: vec![
            notifications::Action {
                key: "default".into(),
                label: "Open".into(),
            },
            notifications::Action {
                key: "reply".into(),
                label: "Reply".into(),
            },
        ],
        urgency: 1,
        expire_ms: 0,
        resident: true,
        transient: false,
    };
    store.notify(":1.1", 0, incoming, Duration::ZERO).unwrap();
    model.notifications = store.snapshot();
    model.notifications.settings_available = true;
    model.power.enabled = true;
    model.power.brightness.can_set = true;
    model.power.brightness.maximum = 100;
    model.power.brightness.actual = Some(50);
    model
}

/// The shell in every state that has controls of its own.
fn states() -> Vec<(String, ShellModel)> {
    let mut states: Vec<(String, ShellModel)> = Vec::new();
    let mut add = |name: &str, change: &dyn Fn(&mut ShellModel)| {
        let mut model = model();
        change(&mut model);
        states.push((name.into(), model));
    };
    add("app", &|_| {});
    add("cards", &|m| {
        m.apply(Command::Overview);
    });
    add("home", &|m| {
        m.remove_window(WindowId(1));
        m.remove_window(WindowId(2));
    });
    add("launcher", &|m| {
        m.apply(Command::Launcher);
    });
    add("search", &|m| {
        m.apply(Command::Launcher);
        m.apply(Command::LauncherAction(
            tarot_core::launcher::Action::Search(true),
        ));
        m.apply(Command::ShellTextFocus(true));
    });
    add("just type", &|m| {
        m.apply(Command::Overview);
        m.apply(Command::JustType(tarot_core::search::Action::Open));
        m.apply(Command::SearchApplications("ma".into()));
    });
    add("favorites", &|m| {
        m.apply(Command::Launcher);
        m.apply(Command::EditFavorites(true));
    });
    add("notifications", &|m| {
        m.apply(Command::NotificationsOpen(true));
    });
    add("rail", &|m| {
        m.notifications.banner = None;
    });
    add("activity menu", &|m| {
        m.apply(Command::Menu(Menu::ToggleActivity));
    });
    for page in [
        SystemPage::Device,
        SystemPage::Power,
        SystemPage::Wifi,
        SystemPage::Bluetooth,
        SystemPage::Audio,
        SystemPage::ButtonsLights,
    ] {
        add(&format!("{page:?}"), &|m| {
            m.apply(Command::Menu(Menu::ToggleDevice));
            m.system_page = page;
        });
    }
    add("stack", &|m| {
        m.apply(Command::Stack {
            card: WindowId(1),
            with: WindowId(2),
        });
        m.apply(Command::Overview);
    });
    add("launch message", &|m| {
        m.launch_feedback = Some(launch(false))
    });
    for (name, pending) in [("opening", true), ("did not open", false)] {
        add(name, &|m| {
            m.view = View::Home;
            m.launch_feedback = Some(launch(pending));
        });
    }
    add("people", &people);
    add("volume key", &|m| {
        m.volume_feedback = Some(tarot_core::audio::KeyFeedback {
            percent: Some(40),
            muted: false,
            pending: false,
            failed: false,
        });
    });
    add("sound devices", &|m| {
        let device = |id, label: &str| tarot_core::audio::Output {
            id,
            label: label.into(),
            percent: 30,
            default: true,
            ..Default::default()
        };
        m.audio.enabled = true;
        m.audio.available = true;
        m.audio.outputs = vec![device(1, "Speaker"), device(2, "Headset")];
        m.audio.inputs = vec![device(3, "Microphone")];
        m.apply(Command::Menu(Menu::ToggleDevice));
        m.system_page = SystemPage::Audio;
    });
    add("networks", &|m| {
        use tarot_core::network::{Network, PasswordKind, Permission, Profile, Security};
        let network = |id, label: &str, saved: bool| Network {
            id,
            label: label.into(),
            strength: 70,
            security: Security::Personal,
            connected: false,
            profiles: if saved {
                vec![Profile {
                    id,
                    label: label.into(),
                }]
            } else {
                vec![]
            },
            password_kind: Some(PasswordKind::Psk),
        };
        m.apply(Command::Menu(Menu::ToggleDevice));
        m.apply(Command::SystemPage(SystemPage::Wifi));
        m.sync_network(tarot_core::network::Snapshot {
            enabled: true,
            available: true,
            radio: true,
            hardware: true,
            control_permission: Permission::Yes,
            create_permission: Permission::Yes,
            networks: vec![network(1, "Home", true), network(2, "Cafe", false)],
            ..Default::default()
        });
    });
    for (name, wish) in questions() {
        add(name, &|m| ask(m, wish.clone()));
    }
    add("Wi-Fi password", &wifi_password);
    add("Bluetooth PIN", &bluetooth_pin);
    add("authentication", &|m| authentication(m, false));
    states
}

fn launch(pending: bool) -> tarot_core::launch::LaunchFeedback {
    tarot_core::launch::LaunchFeedback {
        generation: 1,
        application_id: "a.desktop".into(),
        message: "It ended with an error.".into(),
        pending,
        running: false,
        left: false,
        arguments: vec![],
    }
}

fn people(m: &mut ShellModel) {
    use tarot_core::people;
    for id in [people::PHONE, people::MESSAGES, people::CONTACTS] {
        m.applications.push(Application {
            id: id.into(),
            name: id.into(),
            description: String::new(),
            icon: None,
            keywords: vec![],
            unavailable: None,
        });
    }
    m.apply(Command::Overview);
    m.apply(Command::JustType(tarot_core::search::Action::Open));
    m.apply(Command::SearchApplications("ada".into()));
    m.search.found = people::Found {
        people: vec![people::Person {
            card: "1".into(),
            name: "Ada".into(),
            number: "5550109999".into(),
            detail: "Mobile · 555 010 9999".into(),
        }],
        conversations: vec![people::Conversation {
            thread: people::Thread {
                service: "sms".into(),
                account: String::new(),
                peer: "5550109999".into(),
            },
            name: "Ada".into(),
            text: "See you at noon".into(),
        }],
    };
}

#[test]
fn a_start_and_people_are_described() {
    let ctx = egui::Context::default();
    let mut m = model();
    m.view = View::Home;
    m.launch_feedback = Some(launch(true));
    let news = settled(&ctx, &m).get("Opening Notes");
    assert_eq!(news.node.live(), Some(Live::Polite));
    m.launch_feedback = Some(launch(false));
    let tree = settled(&ctx, &m);
    let said = "Notes did not open. It ended with an error.";
    assert!(tree.find(said).is_some(), "{tree}");
    let commands = press(&ctx, &mut m, "Try again");
    assert!(commands.contains(&Command::RetryLaunch), "{commands:?}");

    let mut m = model();
    people(&mut m);
    let ctx = egui::Context::default();
    let commands = press(&ctx, &mut m, "Write to Ada");
    assert!(
        commands.iter().any(|c| matches!(c, Command::JustType(_))),
        "{commands:?}"
    );
}

fn questions() -> [(&'static str, Wish); 3] {
    [
        ("picture question", Wish::Screenshot),
        (
            "app question",
            Wish::Access {
                title: "Allow Notes to use the camera?".into(),
                subtitle: "It wants to take photos.".into(),
                body: String::new(),
                allow: "Grant access".into(),
                deny: "Deny access".into(),
            },
        ),
        (
            "open with",
            Wish::OpenWith {
                what: "list.txt".into(),
                apps: vec!["a".into(), "b".into()],
                last: None,
            },
        ),
    ]
}

fn ask(m: &mut ShellModel, wish: Wish) {
    m.show_question(tarot_core::portal::Question {
        id: 4,
        app_id: "a".into(),
        wish,
    });
}

/// An app's question can be answered, and no sooner than a finger could.
#[test]
fn a_question_is_answered_by_the_person_only() {
    for ((_, wish), (name, answer)) in questions().into_iter().zip([
        ("Take the picture", Answer::Allowed),
        ("Grant access", Answer::Allowed),
        ("Maps", Answer::App("b".into())),
    ]) {
        let ctx = egui::Context::default();
        let mut m = model();
        ask(&mut m, wish);
        let hasty = settled(&ctx, &m).get(name);
        let (commands, _) = frame(&ctx, &m, vec![hasty.press()]);
        let answers = |c: &[Command]| c.iter().any(|c| matches!(c, Command::PortalAnswer { .. }));
        assert!(!answers(&commands), "{name}: {commands:?}");
        for _ in 0..60 {
            frame(&ctx, &m, vec![]);
        }
        let commands = press(&ctx, &mut m, name);
        assert!(
            commands.contains(&Command::PortalAnswer { id: 4, answer }),
            "{commands:?}"
        );
    }
}

const SECRET: &str = "hunter2";

fn wifi_password(m: &mut ShellModel) {
    use tarot_core::network::{PasswordKind, Secret, SecretPrompt, Snapshot};
    m.sync_network(Snapshot {
        available: true,
        secret_prompt: Some(SecretPrompt {
            id: 1,
            label: "Home".into(),
            kind: PasswordKind::Psk,
        }),
        ..Default::default()
    });
    m.apply(Command::CredentialText(Secret::new(SECRET.into())));
}

fn bluetooth_pin(m: &mut ShellModel) {
    use tarot_core::bluetooth::{Prompt, PromptKind, Snapshot};
    m.apply(Command::Menu(Menu::ToggleDevice));
    m.apply(Command::SystemPage(SystemPage::Bluetooth));
    m.sync_bluetooth(Snapshot {
        available: true,
        prompt: Some(Prompt {
            id: 1,
            device: 1,
            label: "Headset".into(),
            kind: PromptKind::Pin,
            code: None,
            entered: 0,
            service: None,
        }),
        ..Default::default()
    });
    m.bluetooth_ui.input = tarot_core::network::Secret::new(SECRET.into());
}

fn authentication(m: &mut ShellModel, echo: bool) {
    use tarot_core::authorization::{Challenge, Phase, Request, Response, Snapshot};
    m.sync_authorization(
        Snapshot {
            enabled: true,
            available: true,
            can_prompt: true,
            request: Some(Request {
                id: 1,
                action: "org.example.change".into(),
                message: "Change a setting".into(),
                identities: vec![],
                selected: Some(1000),
                phase: Phase::Question(Challenge {
                    id: 1,
                    prompt: "Password:".into(),
                    echo,
                }),
                info: None,
            }),
            ..Default::default()
        },
        true,
    );
    m.authorization.input = Response::new(SECRET.into()).unwrap();
}

#[test]
fn a_password_is_described_only_by_its_length() {
    let changes: [&dyn Fn(&mut ShellModel); 3] = [&wifi_password, &bluetooth_pin, &|m| {
        authentication(m, false)
    }];
    for (change, name) in changes
        .into_iter()
        .zip(["Password", "PIN or passkey", "Password:"])
    {
        let mut model = model();
        change(&mut model);
        let tree = settled(&egui::Context::default(), &model);
        let mut fields = tree.controls().into_iter().map(|c| c.node);
        let field = fields.find(|n| n.role() == Role::PasswordInput).unwrap();
        assert_eq!(field.label(), Some(name));
        assert_eq!(field.description(), Some("7 characters"));
        assert!(!tree.raw().contains(SECRET), "{tree}");
    }
    // An answer that is shown on the screen may be read out as well.
    let mut model = model();
    authentication(&mut model, true);
    let tree = settled(&egui::Context::default(), &model);
    let mut fields = tree.controls().into_iter().map(|c| c.node);
    assert!(fields.any(|n| n.description() == Some(SECRET)), "{tree}");
}

#[test]
fn a_press_does_what_a_touch_does() {
    let has = |commands: &[Command], wanted: &Command| commands.contains(wanted);
    let ctx = egui::Context::default();
    let mut m = model();

    // From an app to its cards, and to another card.
    press(&ctx, &mut m, "Show cards");
    assert_eq!(m.view, View::Overview);
    let commands = press(&ctx, &mut m, "Open Letter");
    assert!(has(&commands, &Command::Activate(WindowId(1))));
    assert_eq!(m.view, View::App(WindowId(1)));

    // An app from the Launcher, however far down.
    press(&ctx, &mut m, "Show cards");
    press(&ctx, &mut m, "Quick Launch: Apps");
    assert_eq!(m.view, View::Launcher);
    let commands = press(&ctx, &mut m, "Open Maps");
    assert!(has(&commands, &Command::Launch("b.desktop".into())));

    // A row of the device menu, and its slider.
    press(&ctx, &mut m, "Device menu");
    assert!(m.system_menu_open);
    let slider = settled(&ctx, &m).get("Brightness");
    let (commands, _) = frame(&ctx, &m, vec![slider.set(80.0)]);
    assert!(
        commands.iter().any(|c| matches!(
            c,
            Command::Menu(Menu::Choose {
                target: tarot_core::menu::Target::Brightness { percent: 80, .. },
                ..
            })
        )),
        "{commands:?}"
    );
    press(&ctx, &mut m, "Wi-Fi");
    assert_eq!(m.system_page, SystemPage::Wifi);
    press(&ctx, &mut m, "Close menu");

    // A notification's actions.
    m.system_menu_open = false;
    m.apply(Command::NotificationsOpen(true));
    press(&ctx, &mut m, "Mail: Lunch?");
    let commands = press(&ctx, &mut m, "Reply");
    assert!(
        commands.iter().any(|c| matches!(
            c,
            Command::Notification(tarot_core::notifications::UiAction::Invoke { key, .. })
                if key == "reply"
        )),
        "{commands:?}"
    );

    // A setting.
    press(&ctx, &mut m, "Settings");
    let commands = press(&ctx, &mut m, "Do not disturb");
    assert!(
        commands.iter().any(|c| matches!(
            c,
            Command::Notification(tarot_core::notifications::UiAction::Settings { dnd: true, .. })
        )),
        "{commands:?}"
    );
}

#[test]
fn a_banner_says_no_more_than_it_shows() {
    let mut m = model();
    let banner = settled(&egui::Context::default(), &m).get("Mail: Lunch?");
    assert_eq!(banner.node.live(), Some(Live::Polite));
    m.notifications.hide_previews = true;
    let tree = settled(&egui::Context::default(), &m);
    assert!(tree.find("Mail: New notification").is_some(), "{tree}");
    assert!(!tree.raw().contains("Lunch?"), "{tree}");
}

#[test]
fn applications_out_of_sight_are_described() {
    let mut m = model();
    for n in 0..90 {
        m.applications.push(Application {
            id: format!("{n}.desktop"),
            name: format!("Tool {n}"),
            description: String::new(),
            icon: None,
            keywords: vec![],
            unavailable: None,
        });
    }
    m.apply(Command::Launcher);
    let ctx = egui::Context::default();
    let commands = press(&ctx, &mut m, "Open Tool 89");
    assert!(commands.contains(&Command::Launch("89.desktop".into())));
    m.launch_feedback = None;
    m.apply(Command::Overview);
    m.apply(Command::JustType(tarot_core::search::Action::Open));
    m.apply(Command::SearchApplications("tool".into()));
    settled(&ctx, &m).get("Open Tool 89");
}

#[test]
fn nothing_is_described_to_nobody() {
    let ctx = egui::Context::default();
    let output = ctx.run(Default::default(), |ctx| {
        assert!(!on(ctx));
        crate::show(ctx, &model(), layout(&model()));
    });
    assert!(output.platform_output.accesskit_update.is_none());
}

#[test]
fn everything_that_can_be_pressed_has_a_name() {
    let mut nameless = Vec::new();
    for (state, model) in states() {
        let tree = settled(&egui::Context::default(), &model);
        println!("--- {state}\n{tree}");
        for control in tree.controls() {
            // Panels take presses so as to stop them there; scroll bars are for fingers.
            let bounds = control.node.bounds().unwrap_or_default();
            let furniture = control.node.role() == Role::Unknown
                && (!control.node.children().is_empty() || bounds.width() < 12.0);
            if !furniture
                && control.node.supports_action(Action::Click)
                && control.name().trim().is_empty()
                // An empty text field has its name all the same.
                && control.node.label().is_none_or(str::is_empty)
            {
                nameless.push(format!("{state}: {:?}", control.node));
            }
        }
    }
    assert!(nameless.is_empty(), "{nameless:#?}");
}
