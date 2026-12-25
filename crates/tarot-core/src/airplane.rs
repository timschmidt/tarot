//! Airplane mode as the shell shows it: what was asked for, and what the radios
//! themselves then say.
use crate::{Effect, ShellModel};
use serde::Serialize;

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Snapshot {
    /// There are radio services to ask.
    pub available: bool,
    pub on: bool,
    pub pending: Option<bool>,
    /// Radios that still transmit although airplane mode is on, or that did not come
    /// back when it was switched off.
    pub trouble: Option<String>,
}

impl Snapshot {
    pub fn detail(&self) -> String {
        match (self.pending, &self.trouble) {
            (Some(_), _) => "Switching…".into(),
            (None, Some(trouble)) => trouble.clone(),
            (None, None) => if self.on { "On" } else { "Off" }.into(),
        }
    }
}

impl ShellModel {
    pub(crate) fn set_airplane(&mut self, on: bool) -> Vec<Effect> {
        if !self.airplane.available || self.airplane.pending.is_some() {
            return Vec::new();
        }
        self.airplane.pending = Some(on);
        self.airplane.trouble = None;
        vec![Effect::Airplane(on)]
    }

    /// The next press of the switch. With a radio that did not obey, it asks again.
    pub fn airplane_next(&self) -> bool {
        !self.airplane.on || self.airplane.trouble.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Command;

    #[test]
    fn one_change_at_a_time_and_trouble_is_shown_not_hidden() {
        let mut model = ShellModel::default();
        assert!(model.apply(Command::Airplane(true)).is_empty());
        model.airplane.available = true;
        assert_eq!(
            model.apply(Command::Airplane(true)),
            [Effect::Airplane(true)]
        );
        assert!(model.apply(Command::Airplane(false)).is_empty());
        assert_eq!(model.airplane.detail(), "Switching…");
        model.airplane.pending = None;
        model.airplane.on = true;
        assert!(!model.airplane_next());
        model.airplane.trouble = Some("Mobile network is still on".into());
        assert_eq!(model.airplane.detail(), "Mobile network is still on");
        assert!(model.airplane_next());
    }
}
