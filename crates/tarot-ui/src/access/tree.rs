//! The description of a frame, for tests.
use super::*;
use egui::accesskit::{ActionData, ActionRequest, NodeId, TreeUpdate};
use std::collections::HashMap;

pub struct Tree {
    nodes: HashMap<NodeId, Node>,
    root: NodeId,
}

#[derive(Clone, Debug)]
pub struct Control {
    pub id: NodeId,
    pub node: Node,
    pub depth: usize,
}
impl Control {
    pub fn name(&self) -> &str {
        let node = &self.node;
        node.label()
            .filter(|label| !label.is_empty())
            .or(node.value())
            .unwrap_or_default()
    }
    pub fn presses(&self) -> bool {
        self.node.supports_action(Action::Click) && !self.node.is_disabled()
    }
    pub fn press(&self) -> egui::Event {
        self.ask(Action::Click, None)
    }
    pub fn set(&self, value: f64) -> egui::Event {
        self.ask(Action::SetValue, Some(ActionData::NumericValue(value)))
    }
    fn ask(&self, action: Action, data: Option<ActionData>) -> egui::Event {
        egui::Event::AccessKitActionRequest(ActionRequest {
            action,
            target: self.id,
            data,
        })
    }
}

impl Tree {
    pub fn new(update: TreeUpdate) -> Self {
        Self {
            root: update.tree.expect("a whole tree").root,
            nodes: update.nodes.into_iter().collect(),
        }
    }
    /// Everything with a meaning, in reading order.
    pub fn controls(&self) -> Vec<Control> {
        fn walk(tree: &Tree, id: NodeId, depth: usize, found: &mut Vec<Control>) {
            let node = &tree.nodes[&id];
            let shown = !matches!(node.role(), Role::GenericContainer | Role::TextRun);
            if shown {
                let node = node.clone();
                found.push(Control { id, node, depth });
            }
            for child in node.children() {
                walk(tree, *child, depth + usize::from(shown), found);
            }
        }
        let mut found = Vec::new();
        walk(self, self.root, 0, &mut found);
        found
    }
    /// Everything there is, to search for what must not be.
    pub fn raw(&self) -> String {
        format!("{:?}", self.nodes)
    }
    pub fn find(&self, name: &str) -> Option<Control> {
        self.controls().into_iter().find(|c| c.name() == name)
    }
    pub fn get(&self, name: &str) -> Control {
        self.find(name)
            .unwrap_or_else(|| panic!("no control named {name:?} in\n{self}"))
    }
}

impl std::fmt::Display for Tree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for control in self.controls() {
            let node = &control.node;
            write!(f, "{:1$}{2:?}", "", control.depth * 2, node.role())?;
            write!(f, " {:?}", control.name())?;
            if node.label().is_some()
                && let Some(value) = node.value()
            {
                write!(f, " = {value:?}")?;
            }
            if let Some(value) = node.numeric_value() {
                write!(f, " = {value}")?;
            }
            if let Some(on) = node.toggled() {
                write!(f, " {on:?}")?;
            }
            if let Some(more) = node.description() {
                write!(f, " ({more})")?;
            }
            if node.is_disabled() {
                write!(f, " disabled")?;
            }
            if node.supports_action(Action::Click) {
                write!(f, " press")?;
            }
            writeln!(f)?;
        }
        Ok(())
    }
}
