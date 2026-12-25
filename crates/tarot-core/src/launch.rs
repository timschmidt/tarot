//! What a person sees between starting an application and its first window.
use crate::{Command, Effect, ShellModel, View};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LaunchFeedback {
    pub generation: u64,
    pub application_id: String,
    /// What is happening, or why it did not work.
    pub message: String,
    pub pending: bool,
    /// The program was started and has not ended.
    #[serde(default)]
    pub running: bool,
    /// The person went elsewhere meanwhile.
    #[serde(default)]
    pub left: bool,
    /// For another try. It may be a number or a text of the person's, so it is not reported.
    #[serde(skip)]
    pub arguments: Vec<String>,
}

/// The program is there but no window is; longer than this is worth telling.
pub const PATIENCE: std::time::Duration = std::time::Duration::from_secs(20);

pub fn is_app(app_id: &str, desktop_id: &str) -> bool {
    app_id == desktop_id || Some(app_id) == desktop_id.strip_suffix(".desktop")
}

impl ShellModel {
    /// Start an application, with what it should open.
    pub(crate) fn launch(&mut self, id: String, arguments: Vec<String>) -> Vec<Effect> {
        if self
            .launch_feedback
            .as_ref()
            .is_some_and(|feedback| feedback.pending && feedback.application_id == id)
        {
            return Vec::new();
        }
        let Some(application) = self.applications.iter().find(|app| app.id == id) else {
            return Vec::new();
        };
        let unavailable = application.unavailable.clone();
        let opening = format!("Opening {}…", application.name);
        self.notifications_open = false;
        // A person in an application stays in it until the new one is there. Elsewhere the
        // new card is shown at once.
        let mut effects =
            if unavailable.is_none() && matches!(self.view, View::Launcher | View::Overview) {
                self.apply(Command::Home)
            } else {
                Vec::new()
            };
        self.launch_generation += 1;
        self.launch_feedback = Some(LaunchFeedback {
            generation: self.launch_generation,
            application_id: id.clone(),
            pending: unavailable.is_none(),
            running: false,
            left: false,
            message: unavailable.unwrap_or(opening),
            arguments: arguments.clone(),
        });
        match (self.launching().is_some(), arguments.is_empty()) {
            (false, _) => {}
            (true, true) => effects.push(Effect::Launch(id)),
            (true, false) => effects.push(Effect::LaunchWith { id, arguments }),
        }
        effects
    }

    /// The same application once more, after it failed.
    pub(crate) fn retry_launch(&mut self) -> Vec<Effect> {
        match self.launch_feedback.clone() {
            Some(feedback) if !feedback.pending => {
                self.launch(feedback.application_id, feedback.arguments)
            }
            _ => Vec::new(),
        }
    }

    fn launching(&self) -> Option<&LaunchFeedback> {
        self.launch_feedback.as_ref().filter(|f| f.pending)
    }

    /// The card for an application without a window. It is part of Home.
    pub fn launch_card(&self) -> Option<(&LaunchFeedback, &str)> {
        let feedback = self.launch_feedback.as_ref()?;
        if self.view != View::Home {
            return None;
        }
        Some((feedback, self.launch_name(feedback)?))
    }
    fn launch_name(&self, feedback: &LaunchFeedback) -> Option<&str> {
        self.applications
            .iter()
            .find(|app| app.id == feedback.application_id)
            .map(|app| app.name.as_str())
    }

    /// A line that says it all, for places without the card.
    pub fn launch_line(&self) -> Option<String> {
        let feedback = self.launch_feedback.as_ref()?;
        Some(match self.launch_name(feedback) {
            Some(name) if !feedback.pending => {
                format!("{} {}", feedback.title(name), feedback.message)
            }
            _ => feedback.message.clone(),
        })
    }

    /// The person went elsewhere while the application with this window was starting: its
    /// window must not take over what they do now.
    pub fn launched_behind(&self, app_id: &str) -> bool {
        self.view != View::Home
            && self
                .launching()
                .is_some_and(|f| f.left && is_app(app_id, &f.application_id))
    }

    /// Something was learned about a start. A program that is still running can fail later.
    pub fn launch_failed(&mut self, generation: u64, message: String, running: bool) -> bool {
        match &mut self.launch_feedback {
            Some(feedback)
                if feedback.generation == generation && (feedback.pending || feedback.running) =>
            {
                feedback.pending = false;
                feedback.running = running;
                feedback.message = message;
                true
            }
            _ => false,
        }
    }

    /// Leaving Home: a failure that was seen there is over, and a start goes on behind.
    pub(crate) fn left_home(&mut self) {
        match &mut self.launch_feedback {
            Some(feedback) if feedback.pending => feedback.left = true,
            _ => self.launch_feedback = None,
        }
    }
}

impl LaunchFeedback {
    pub fn title(&self, name: &str) -> String {
        if self.pending {
            name.into()
        } else if self.running {
            format!("{name} has not opened yet.")
        } else {
            format!("{name} did not open.")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Application, WindowId};

    fn model() -> ShellModel {
        let mut model = ShellModel::default();
        for (id, unavailable) in [("mail.desktop", None), ("gone.desktop", Some("Not found."))] {
            model.applications.push(Application {
                id: id.into(),
                name: id.trim_end_matches(".desktop").into(),
                description: String::new(),
                icon: None,
                keywords: Vec::new(),
                unavailable: unavailable.map(Into::into),
            });
        }
        model
    }

    #[test]
    fn a_start_shows_its_card_and_an_app_in_use_stays() {
        let mut model = model();
        model.view = View::Launcher;
        let effects = model.apply(Command::Launch("mail.desktop".into()));
        assert_eq!(effects.last(), Some(&Effect::Launch("mail.desktop".into())));
        assert_eq!(model.view, View::Home);
        assert_eq!(model.launch_card().unwrap().1, "mail");
        model.add_window(WindowId(1), "Mail".into(), "mail".into());
        assert_eq!(model.view, View::App(WindowId(1)));
        assert!(model.launch_card().is_none());
        model.apply(Command::Launch("mail.desktop".into()));
        assert_eq!(model.view, View::App(WindowId(1)));
    }

    #[test]
    fn a_failure_can_be_tried_again_with_the_same_arguments() {
        let mut model = model();
        model.launch("mail.desktop".into(), vec!["mailto:a".into()]);
        assert!(
            model.apply(Command::RetryLaunch).is_empty(),
            "still starting"
        );
        assert!(model.launch_failed(1, "It stopped.".into(), false));
        assert_eq!(
            model.launch_line().unwrap(),
            "mail did not open. It stopped."
        );
        assert_eq!(
            model.apply(Command::RetryLaunch),
            [Effect::LaunchWith {
                id: "mail.desktop".into(),
                arguments: vec!["mailto:a".into()]
            }]
        );
        assert!(!model.launch_failed(1, "Old news".into(), false));
        assert!(model.launch_card().unwrap().0.pending);
    }

    #[test]
    fn a_slow_program_can_still_fail_or_open() {
        let mut model = model();
        model.apply(Command::Launch("mail.desktop".into()));
        assert!(model.launch_failed(1, "It may still be starting.".into(), true));
        assert_eq!(
            model.launch_card().unwrap().0.title("mail"),
            "mail has not opened yet."
        );
        assert!(model.launch_failed(1, "It crashed.".into(), false));
        assert!(!model.launch_failed(1, "Again".into(), false));
        model.add_window(WindowId(1), "Mail".into(), "mail".into());
        assert!(model.launch_feedback.is_none());
    }

    #[test]
    fn a_window_does_not_take_over_after_the_person_went_elsewhere() {
        let mut model = model();
        model.add_window(WindowId(1), "Notes".into(), "notes".into());
        model.apply(Command::Home);
        model.apply(Command::Launch("mail.desktop".into()));
        model.apply(Command::Activate(WindowId(1)));
        model.add_window(WindowId(2), "Mail".into(), "mail".into());
        assert_eq!(model.view, View::App(WindowId(1)));
        assert_eq!(model.cards.len(), 2);
        assert!(model.launch_feedback.is_none());
        // Another application's window is not the one that was waited for.
        model.apply(Command::Home);
        model.apply(Command::Launch("mail.desktop".into()));
        model.apply(Command::Activate(WindowId(1)));
        model.add_window(WindowId(3), "Notes 2".into(), "notes".into());
        assert_eq!(model.view, View::App(WindowId(3)));
    }

    #[test]
    fn a_failure_seen_on_home_is_gone_after_leaving() {
        let mut model = model();
        model.apply(Command::Launch("gone.desktop".into()));
        let (feedback, name) = model.launch_card().unwrap();
        assert_eq!(feedback.title(name), "gone did not open.");
        assert_eq!(feedback.message, "Not found.");
        model.apply(Command::Launcher);
        assert!(model.launch_feedback.is_none());
    }
}
