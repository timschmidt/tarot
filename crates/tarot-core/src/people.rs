//! People and conversations that Just Type finds. A worker reads the address book and the
//! messages; only the few results for the words typed now are held here.
use crate::{Application, search};
use serde::{Deserialize, Serialize};

pub const PHONE: &str = "org.tarot.Phone.desktop";
pub const MESSAGES: &str = "org.tarot.Messages.desktop";
pub const CONTACTS: &str = "org.tarot.Contacts.desktop";
pub const MAX_NUMBERS: usize = 12;
pub const MAX_CONVERSATIONS: usize = 8;

/// One number of a person in the address book.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Person {
    /// The card it is on, so that two people may share a number.
    pub card: String,
    pub name: String,
    /// As it is dialed.
    pub number: String,
    /// The kind of number, and the number in groups: "Mobile · 555 010 9999".
    pub detail: String,
}

/// Which conversation in Messages.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Thread {
    pub service: String,
    pub account: String,
    pub peer: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Conversation {
    pub thread: Thread,
    pub name: String,
    /// The newest message with the words in it, from near the words on.
    pub text: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub people: Vec<Person>,
    pub conversations: Vec<Conversation>,
}

impl Found {
    /// Keep what the new words still match. The rest follows from the worker.
    pub fn narrow(&mut self, query: &str) {
        let words = search::words(query);
        if words.is_empty() {
            *self = Self::default();
            return;
        }
        self.people
            .retain(|p| search::matches(&words, [&p.name, &p.detail, &p.number]));
        self.conversations
            .retain(|c| search::matches(&words, [&c.name, &c.text]));
    }
}

/// A telephone number somebody typed, as it is dialed. Short numbers such as 112 count.
pub fn typed_number(query: &str) -> Option<String> {
    let mut number = String::new();
    for (at, character) in query.trim().chars().enumerate() {
        match character {
            '0'..='9' | '*' | '#' => number.push(character),
            '+' if at == 0 => number.push('+'),
            ' ' | '-' | '.' | '(' | ')' | '/' => {}
            _ => return None,
        }
    }
    let digits = number.chars().filter(char::is_ascii_digit).count();
    (3..=20).contains(&digits).then_some(number)
}

/// Whether text is short enough to be somebody's name or number.
pub fn may_be_name(query: &str) -> bool {
    let query = query.trim();
    !query.is_empty() && query.chars().count() <= 60 && search::website(query).is_none()
}

pub fn installed(applications: &[Application], id: &str) -> bool {
    applications
        .iter()
        .any(|app| app.id == id && app.unavailable.is_none())
}

/// What a result starts: an application and what it is told.
pub fn launch(target: &search::Target, query: &str) -> Option<(&'static str, Vec<String>)> {
    use search::Target;
    Some(match target {
        Target::Call { number, .. } => (PHONE, vec![format!("tel:{number}")]),
        Target::Text { number, .. } => (MESSAGES, vec![format!("sms:{number}")]),
        Target::Conversation(thread) => (
            MESSAGES,
            vec![
                "--conversation".into(),
                thread.service.clone(),
                thread.account.clone(),
                thread.peer.clone(),
            ],
        ),
        Target::NewMessage => {
            let body: String =
                url::form_urlencoded::byte_serialize(query.trim().as_bytes()).collect();
            (MESSAGES, vec![format!("sms:?body={body}")])
        }
        Target::NewContact => (CONTACTS, vec!["--new".into(), query.trim().into()]),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Command, Effect, ShellModel,
        search::{Action, Target},
    };

    fn model(query: &str) -> ShellModel {
        let mut model = ShellModel {
            applications: [PHONE, MESSAGES, CONTACTS]
                .map(|id| Application {
                    id: id.into(),
                    name: "App".into(),
                    description: String::new(),
                    icon: None,
                    keywords: Vec::new(),
                    unavailable: None,
                })
                .into(),
            ..Default::default()
        };
        model.apply(Command::JustType(Action::Open));
        model.apply(Command::SearchApplications(query.into()));
        model
    }

    fn mara() -> Found {
        Found {
            people: vec![Person {
                card: "mara.vcf".into(),
                name: "Mara Ellis".into(),
                number: "+15550109999".into(),
                detail: "Mobile · +1 555 010 9999".into(),
            }],
            conversations: vec![Conversation {
                thread: Thread {
                    service: "sms".into(),
                    account: String::new(),
                    peer: "+15550109999".into(),
                },
                name: "Mara Ellis".into(),
                text: "Tea at five?".into(),
            }],
        }
    }

    /// What is started; the search closes first.
    fn choose(model: &mut ShellModel, target: Target) -> Vec<Effect> {
        let mut effects = model.apply(Command::JustType(Action::Choose {
            revision: model.search.revision,
            target,
        }));
        assert_eq!(effects.remove(0), Effect::Focus(None));
        assert!(!model.just_type_active());
        effects
    }

    #[test]
    fn people_and_conversations_open_the_apps_with_what_they_need() {
        let mut model = model("mara");
        model.search_found(mara());
        let targets = search::targets(&model);
        let call = Target::Call {
            card: "mara.vcf".into(),
            number: "+15550109999".into(),
        };
        assert_eq!(targets[0], call);
        let effects = choose(&mut model, call);
        assert_eq!(
            effects,
            [Effect::LaunchWith {
                id: PHONE.into(),
                arguments: vec!["tel:+15550109999".into()]
            }]
        );
        let mut model = super::tests::model("mara");
        model.search_found(mara());
        let thread = mara().conversations[0].thread.clone();
        assert_eq!(
            choose(&mut model, Target::Conversation(thread)),
            [Effect::LaunchWith {
                id: MESSAGES.into(),
                arguments: ["--conversation", "sms", "", "+15550109999"]
                    .map(String::from)
                    .into()
            }]
        );
    }

    #[test]
    fn an_old_row_cannot_be_chosen_and_old_results_go() {
        let mut model = model("mara");
        let empty = model.search.revision;
        model.search_found(mara());
        assert_ne!(model.search.revision, empty);
        let shown = model.search.revision;
        model.search_found(mara());
        assert_eq!(model.search.revision, shown, "Nothing moved");
        model.apply(Command::SearchApplications("mara x".into()));
        assert_eq!(model.search.found, Found::default());
        model.search_found(mara());
        model.apply(Command::JustType(Action::Close));
        assert_eq!(model.search.found, Found::default());
        // The answer to a search that was closed meanwhile.
        model.search_found(mara());
        assert_eq!(model.search.found, Found::default());
    }

    #[test]
    fn typed_text_becomes_a_new_message_contact_or_call() {
        let mut texted = model("Tea & cake?");
        let targets = search::targets(&texted);
        assert!(targets.contains(&Target::NewMessage) && targets.contains(&Target::NewContact));
        // Enter alone starts nothing that was not found.
        assert!(texted.apply(Command::JustType(Action::Submit)).is_empty());
        assert_eq!(
            choose(&mut texted, Target::NewMessage),
            [Effect::LaunchWith {
                id: MESSAGES.into(),
                arguments: vec!["sms:?body=Tea+%26+cake%3F".into()]
            }]
        );
        let mut dialed = model("555 010-9999");
        let number = "5550109999".to_owned();
        let targets = search::targets(&dialed);
        assert!(!targets.contains(&Target::NewMessage));
        let call = Target::Call {
            card: String::new(),
            number,
        };
        assert!(targets.contains(&call));
        assert_eq!(choose(&mut dialed, call).len(), 1);
        // Without the apps there is nothing to offer.
        let mut bare = model("555 010-9999");
        bare.applications.clear();
        assert_eq!(search::targets(&bare), [Target::DuckDuckGo]);
        assert_eq!(typed_number("12"), None);
        assert_eq!(typed_number("mara"), None);
        assert_eq!(typed_number("112"), Some("112".into()));
        assert!(!may_be_name("https://example.org/"));
    }
}
