//! What the portal program, the compositor and the dialogs say to each other.
//!
//! The compositor starts the portal program and gives it one end of a private socket.
//! Only questions and facts travel over it: the person answers in the shell, and the
//! compositor alone takes pictures of the screen.
use crate::{Command, Effect, ShellModel, SystemPage, View, WindowId};
use serde::{Deserialize, Serialize};

/// The environment variable that names the inherited socket.
pub const SOCKET: &str = "TAROT_PORTAL_FD";
/// One message is one packet of at most this many bytes.
pub const PACKET: usize = 32 * 1024;
/// The app id of the dialogs that Tarot shows for other apps.
pub const DIALOG: &str = "org.tarot.Dialog";
/// Apps that can hold off idle locking at once.
pub const IDLE_APPS: usize = 32;

/// From the portal program to the compositor.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ToShell {
    /// Ask the person.
    Ask(Question),
    /// The app no longer waits for this answer.
    Withdraw { id: u64 },
    /// All apps that ask that the screen stays on while they are looked at.
    Idle { apps: Vec<String> },
}

/// From the compositor to the portal program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ToPortal {
    Locked(bool),
    Look(Look),
    Answer { id: u64, answer: Answer },
}

/// What apps are told of the chosen theme and text size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Look {
    pub accent: [u8; 3],
    pub text_percent: u16,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            accent: crate::design::NOCTURNE_ACCENT_COLOR,
            text_percent: 100,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Allowed,
    /// The picture that was asked for, as a `file:` link.
    Picture(String),
    /// The app to open something with.
    App(String),
    /// The person said no, or turned to something else.
    Denied,
    /// It could not be asked or done, for example because the session is locked.
    Refused(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub id: u64,
    /// As the sandbox knows the app. Empty if nobody does.
    pub app_id: String,
    pub wish: Wish,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Wish {
    /// One picture of the whole screen.
    Screenshot,
    /// The portal's own question, such as whether an app may use the camera.
    Access {
        title: String,
        subtitle: String,
        body: String,
        allow: String,
        deny: String,
    },
    /// Choose an app that opens this file or link.
    OpenWith {
        what: String,
        /// Ids of desktop entries, without `.desktop`.
        apps: Vec<String>,
        last: Option<String>,
    },
}

/// Text from outside: one plain paragraph of bounded length.
fn plain(text: &str, limit: usize) -> String {
    let mut plain = String::new();
    for word in text.split(|c: char| c.is_whitespace() || c.is_control()) {
        if !word.is_empty() {
            if !plain.is_empty() {
                plain.push(' ');
            }
            plain.push_str(word);
        }
    }
    match plain.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &plain[..end]),
        None => plain,
    }
}

impl Question {
    /// The question as it may be shown.
    pub fn cleaned(mut self) -> Self {
        self.app_id = plain(&self.app_id, 128);
        match &mut self.wish {
            Wish::Screenshot => {}
            Wish::OpenWith { what, apps, last } => {
                *what = plain(what, 200);
                apps.retain(|app| !app.is_empty() && app.len() <= 128);
                apps.truncate(64);
                last.take_if(|last| !apps.contains(last));
            }
            Wish::Access {
                title,
                subtitle,
                body,
                allow,
                deny,
            } => {
                for (text, limit, fallback) in [
                    (title, 120, "Allow this?"),
                    (subtitle, 400, ""),
                    (body, 600, ""),
                    (allow, 24, "Allow"),
                    (deny, 24, "Don’t allow"),
                ] {
                    *text = plain(text, limit);
                    if text.is_empty() {
                        *text = fallback.into();
                    }
                }
            }
        }
        self
    }
    /// The answers a person can give to it. Everything else is a no.
    fn takes(&self, answer: &Answer) -> bool {
        match (&self.wish, answer) {
            (Wish::OpenWith { apps, .. }, Answer::App(app)) => apps.contains(app),
            (Wish::Screenshot | Wish::Access { .. }, Answer::Allowed) => true,
            (_, answer) => *answer == Answer::Denied,
        }
    }
}

/// The question in the shell's own menu panel.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub question: Option<Question>,
    /// The app's name, from its desktop entry.
    pub name: String,
    /// False once it is answered: the closing panel still shows it.
    pub open: bool,
}

impl Shown {
    /// Anything but the person's yes is a no.
    pub fn cancel(&mut self) -> Option<Effect> {
        let id = self.question.as_ref().filter(|_| self.open)?.id;
        self.open = false;
        Some(Effect::PortalAnswer {
            id,
            answer: Answer::Denied,
        })
    }
}

impl ShellModel {
    /// An app's name by its id without `.desktop`, or that id.
    pub fn app_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.applications
            .iter()
            .find(|app| app.id.strip_suffix(".desktop").unwrap_or(&app.id) == id)
            .map_or(id, |app| &app.name)
    }

    /// Put a question before the person. Whatever else was open gives way.
    pub fn show_question(&mut self, question: Question) -> Vec<Effect> {
        let name = self.app_name(&question.app_id).to_owned();
        let mut effects = self.cancel_platform_input();
        effects.extend(self.apply(Command::SystemPage(SystemPage::Question)));
        effects.extend(self.apply(Command::SystemMenuOpen(true)));
        self.portal = Shown {
            name,
            question: Some(question),
            open: true,
        };
        effects
    }

    pub(crate) fn answer_question(&mut self, id: u64, answer: Answer) -> Vec<Effect> {
        let shown = &mut self.portal;
        let asked = shown.question.as_ref().filter(|_| shown.open);
        if !asked.is_some_and(|asked| asked.id == id && asked.takes(&answer)) {
            return Vec::new();
        }
        shown.open = false;
        let mut effects = vec![Effect::PortalAnswer { id, answer }];
        effects.extend(self.apply(Command::SystemMenuOpen(false)));
        effects
    }

    /// A dialog joins the card of the app on the screen, and gives way to it again
    /// when it closes.
    pub fn stack_dialog(&mut self, dialog: WindowId) {
        let View::App(app) = self.view else {
            return;
        };
        let at = |id| self.cards.iter().position(|card| card.id == id);
        if let (Some(from), Some(_)) = (at(dialog), at(app))
            && dialog != app
            && self.cards[from].app_id == DIALOG
        {
            let mut card = self.cards.remove(from);
            let under = self.cards.iter().position(|card| card.id == app);
            let under = under.expect("only the dialog was taken out");
            card.stack = self.cards[under].stack;
            self.cards.insert(under + 1, card);
            self.covered = Some((dialog, app));
        }
    }

    /// The app gave up. Nothing is answered.
    pub fn withdraw_question(&mut self, id: u64) -> Vec<Effect> {
        let mut effects = self.answer_question(id, Answer::Denied);
        effects.retain(|effect| !matches!(effect, Effect::PortalAnswer { .. }));
        effects
    }
}

/// Which file a chooser is for. Travels to the dialog on its standard input.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    #[default]
    Open,
    /// One name in a folder; an existing file is replaced after a question.
    Save,
    Folder,
    /// A folder for several files with given names.
    SaveInto,
}

/// A kind of file, as the asking app describes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filter {
    pub name: String,
    /// Such as `*.png`.
    pub patterns: Vec<String>,
    /// Such as `image/*`.
    pub types: Vec<String>,
}

/// Something else the app wants to know with the file: a choice, or yes and no.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Extra {
    pub id: String,
    pub label: String,
    /// Ids and labels. Without any, it is `true` or `false`.
    pub options: Vec<(String, String)>,
    pub chosen: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRequest {
    pub purpose: Purpose,
    pub app: String,
    pub title: String,
    pub accept: String,
    pub multiple: bool,
    pub filters: Vec<Filter>,
    pub filter: usize,
    pub extras: Vec<Extra>,
    /// Bytes, because a file name need not be text.
    pub folder: Option<Vec<u8>>,
    pub name: String,
}

/// Nothing at all means that the person closed the dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileAnswer {
    pub paths: Vec<Vec<u8>>,
    pub filter: usize,
    pub extras: Vec<(String, String)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Application;

    fn question(id: u64) -> Question {
        Question {
            id,
            app_id: "org.example.Notes".into(),
            wish: Wish::Screenshot,
        }
    }

    fn model() -> ShellModel {
        ShellModel {
            applications: vec![Application {
                id: "org.example.Notes.desktop".into(),
                name: "Notes".into(),
                description: String::new(),
                icon: None,
                keywords: Vec::new(),
                unavailable: None,
            }],
            ..Default::default()
        }
    }

    fn denied(id: u64) -> Effect {
        Effect::PortalAnswer {
            id,
            answer: Answer::Denied,
        }
    }

    #[test]
    fn the_person_answers_once_and_the_panel_closes() {
        let mut model = model();
        model.show_question(question(1));
        assert!(model.system_menu_open && model.system_page == SystemPage::Question);
        assert_eq!(model.portal.name, "Notes");
        let answer = |id, answer| Command::PortalAnswer { id, answer };
        for wrong in [
            answer(2, Answer::Allowed),
            answer(1, Answer::App("org.example.Notes".into())),
            answer(1, Answer::Picture("file:///etc/passwd".into())),
        ] {
            assert!(model.apply(wrong).is_empty() && model.portal.open);
        }
        let yes = answer(1, Answer::Allowed);
        let effects = model.apply(yes.clone());
        assert!(effects.contains(&Effect::PortalAnswer {
            id: 1,
            answer: Answer::Allowed
        }));
        assert!(!model.system_menu_open && !model.portal.open);
        assert!(model.apply(yes).is_empty(), "A second tap answers nothing");
    }

    #[test]
    fn only_an_offered_app_can_be_chosen() {
        let mut model = model();
        model.show_question(Question {
            wish: Wish::OpenWith {
                what: "list.txt".into(),
                apps: vec!["org.example.Notes".into()],
                last: None,
            },
            ..question(1)
        });
        let choose = |app: &str| Command::PortalAnswer {
            id: 1,
            answer: Answer::App(app.into()),
        };
        assert!(model.apply(choose("org.example.Other")).is_empty());
        assert!(!model.apply(choose("org.example.Notes")).is_empty());
    }

    #[test]
    fn turning_to_anything_else_is_a_no() {
        for command in [
            Command::Home,
            Command::Overview,
            Command::Launcher,
            Command::Activate(WindowId(1)),
            Command::NotificationsOpen(true),
            Command::SystemMenuOpen(false),
            Command::SystemPage(SystemPage::Wifi),
            Command::SystemPage(SystemPage::Power),
            Command::Menu(crate::menu::Action::Back),
            Command::Menu(crate::menu::Action::Dismiss),
        ] {
            let mut model = model();
            model.add_window(WindowId(1), "One".into(), "one".into());
            model.show_question(question(7));
            let effects = model.apply(command.clone());
            assert!(effects.contains(&denied(7)), "{command:?}");
            assert!(!model.portal.open, "{command:?}");
        }
    }

    #[test]
    fn a_dialog_joins_its_app_and_gives_way_to_it() {
        let mut model = ShellModel::default();
        for id in 1..=4 {
            model.add_window(WindowId(id), format!("{id}"), "app".into());
        }
        model.cards[1].stack = model.cards[0].stack;
        model.apply(Command::Activate(WindowId(2)));
        model.add_window_in_background(WindowId(9), "Open".into(), DIALOG.into());
        model.stack_dialog(WindowId(9));
        model.apply(Command::Activate(WindowId(9)));
        let order: Vec<_> = model.cards.iter().map(|card| card.id.0).collect();
        assert_eq!(order, [1, 2, 9, 3, 4]);
        assert_eq!(model.cards[2].stack, model.cards[1].stack);
        model.remove_window(WindowId(9));
        assert_eq!(model.view, View::App(WindowId(2)));
        // Other windows stay where they are.
        model.add_window_in_background(WindowId(5), "Five".into(), "app".into());
        model.stack_dialog(WindowId(5));
        assert_eq!(model.cards.last().unwrap().id, WindowId(5));
    }

    #[test]
    fn a_withdrawn_question_closes_without_an_answer() {
        let mut model = model();
        model.add_window(WindowId(1), "One".into(), "one".into());
        model.show_question(question(3));
        assert!(model.withdraw_question(2).is_empty());
        let effects = model.withdraw_question(3);
        assert_eq!(effects, [Effect::Focus(Some(WindowId(1)))]);
        assert!(!model.system_menu_open && model.view == View::App(WindowId(1)));
    }

    #[test]
    fn a_password_question_replaces_an_apps_question() {
        let mut model = model();
        model.show_question(question(5));
        assert!(model.cancel_platform_input().contains(&denied(5)));
    }

    #[test]
    fn text_from_apps_is_short_and_plain() {
        let asked = Question {
            id: 1,
            app_id: "a\nb".into(),
            wish: Wish::Access {
                title: "x".repeat(500),
                subtitle: "one\u{0}\n\n two".into(),
                body: String::new(),
                allow: String::new(),
                deny: "No".into(),
            },
        }
        .cleaned();
        assert_eq!(asked.app_id, "a b");
        let Wish::Access {
            title,
            subtitle,
            allow,
            ..
        } = asked.wish
        else {
            panic!("the wish changed")
        };
        assert_eq!(title.chars().count(), 121);
        assert_eq!((subtitle.as_str(), allow.as_str()), ("one two", "Allow"));
    }

    #[test]
    fn unknown_messages_are_refused() {
        let sent = serde_json::to_string(&ToShell::Ask(question(1))).unwrap();
        assert_eq!(
            serde_json::from_str::<ToShell>(&sent).unwrap(),
            ToShell::Ask(question(1))
        );
        for wrong in [
            r#"{"capture":{}}"#,
            r#"{"withdraw":{"id":1,"now":true}}"#,
            r#"{"ask":{"id":1}}"#,
        ] {
            assert!(serde_json::from_str::<ToShell>(wrong).is_err(), "{wrong}");
        }
    }
}
