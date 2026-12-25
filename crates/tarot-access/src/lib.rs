//! Tarot's screens for screen readers and other assistive programs, over AT-SPI.
//!
//! egui describes each frame as a tree of named controls, and accesskit_unix shows that tree on
//! the accessibility bus. This crate decides when: only while an assistive program is running,
//! and never with anything private in it while the session is locked. Until then it costs one
//! thread asleep on the session bus. Without that bus there is nothing to do, and nothing is said.
mod bus;

pub use egui::accesskit;
use egui::accesskit::{
    Action, ActionHandler, ActionRequest, ActivationHandler, DeactivationHandler, Live, Node,
    NodeId, Role, Tree, TreeUpdate,
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// Whose screen this is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The compositor's own screen. It knows about the lock and tells the others.
    Shell,
    /// The lock screen, which is there to be used while the session is locked.
    Locker,
    /// An app or the keyboard. It asks the shell whether the session is locked.
    Program,
}

/// A program that asks for more than this at once is not a person at the controls.
const MAX_WAITING: usize = 256;

type Wake = Box<dyn Fn(bool) + Send + Sync>;

struct Shared {
    side: Side,
    name: String,
    /// An assistive program is running.
    enabled: AtomicBool,
    locked: AtomicBool,
    focused: AtomicBool,
    /// What the assistive program asked for, for the next frame.
    requests: Mutex<VecDeque<ActionRequest>>,
    adapter: Mutex<Option<accesskit_unix::Adapter>>,
    writer: Mutex<Option<Arc<bus::Writer>>>,
    wake: Wake,
}

impl Shared {
    fn wake(&self) {
        (self.wake)(self.enabled.load(Ordering::Acquire));
    }
    fn enable(&self, on: bool) {
        if self.enabled.swap(on, Ordering::AcqRel) != on {
            self.wake();
        }
    }
    /// The private tree is gone when this returns: a hidden app draws no other frame.
    fn lock(&self, locked: bool) {
        let changed = self.locked.swap(locked, Ordering::AcqRel) != locked;
        if locked && let Some(adapter) = &mut *self.adapter.lock().unwrap() {
            adapter.update_if_active(|| locked_tree(&self.name));
        }
        if changed {
            // Nothing asked for on one side of the lock may happen on the other.
            self.requests.lock().unwrap().clear();
            self.wake();
        }
    }
}

/// What a locked session shows of its shell and its apps.
fn locked_tree(name: &str) -> TreeUpdate {
    let (root, notice) = (NodeId(egui::accesskit_root_id().value()), NodeId(1));
    let mut window = Node::new(Role::Window);
    window.set_label(name);
    window.set_children([notice]);
    let mut label = Node::new(Role::Label);
    label.set_value("Locked");
    label.set_live(Live::Off);
    TreeUpdate {
        nodes: vec![(root, window), (notice, label)],
        tree: Some(Tree::new(root)),
        focus: root,
    }
}

/// egui has nothing to say of its panels and scroll bars, except that they take presses. They
/// would be nameless controls to a person who cannot see them.
fn hide_furniture(node: &mut Node) {
    if node.role() == Role::Label && node.label().or(node.value()) == Some("") {
        node.set_hidden();
    }
    if node.role() != Role::Unknown || node.label().is_some() {
        return;
    }
    if node.children().is_empty() {
        node.set_hidden();
    } else {
        node.set_role(Role::GenericContainer);
        node.remove_action(Action::Click);
        node.remove_action(Action::Focus);
    }
}

/// The answers to accesskit_unix, on its thread. It holds its own locks when it asks, so
/// nothing here may touch the adapter.
struct Handler(Arc<Shared>);
impl ActivationHandler for Handler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        if self.0.locked.load(Ordering::Acquire) {
            return Some(locked_tree(&self.0.name));
        }
        // The next frame brings it.
        self.0.wake();
        None
    }
}
impl ActionHandler for Handler {
    fn do_action(&mut self, request: ActionRequest) {
        let mut requests = self.0.requests.lock().unwrap();
        // Under the lock, the shell may have its recovery screen up. The compositor decides.
        let useful = self.0.side == Side::Shell || !self.0.locked.load(Ordering::Acquire);
        if useful && requests.len() < MAX_WAITING {
            requests.push_back(request);
            drop(requests);
            self.0.wake();
        }
    }
}
impl DeactivationHandler for Handler {
    fn deactivate_accessibility(&mut self) {}
}

/// One screen's accessibility.
#[derive(Clone)]
pub struct Access(Arc<Shared>);

impl Access {
    /// Watch for assistive programs. `wake` is called from other threads whenever a new frame is
    /// needed, and told whether one is running.
    pub fn start(
        name: impl Into<String>,
        side: Side,
        wake: impl Fn(bool) + Send + Sync + 'static,
    ) -> Self {
        let shared = Arc::new(Shared {
            side,
            name: name.into(),
            enabled: AtomicBool::new(false),
            locked: AtomicBool::new(false),
            focused: AtomicBool::new(false),
            requests: Mutex::default(),
            adapter: Mutex::new(None),
            writer: Mutex::new(None),
            wake: Box::new(wake),
        });
        let watched = shared.clone();
        // Without this thread the screens work as before, only without a voice.
        let _ = std::thread::Builder::new()
            .name("tarot-access".into())
            .stack_size(128 * 1024)
            .spawn(move || {
                // No session bus, or a bus that went away, is an ordinary way to run.
                let _ = bus::watch(&watched);
                watched.writer.lock().unwrap().take();
                watched.enable(false);
            });
        Self(shared)
    }

    /// An assistive program is running.
    pub fn enabled(&self) -> bool {
        self.0.enabled.load(Ordering::Acquire)
    }

    /// Before a frame: have egui name its controls, or stop.
    pub fn prepare(&self, ctx: &egui::Context) {
        if self.enabled() {
            ctx.enable_accesskit();
        } else {
            ctx.disable_accesskit();
        }
    }

    /// The assistive program asked for something.
    pub fn asked(&self) -> bool {
        !self.0.requests.lock().unwrap().is_empty()
    }

    /// The next thing it asked for, as input to egui. One a frame, because a control can be
    /// pressed only once in each.
    pub fn request(&self) -> Option<egui::Event> {
        let (request, more) = {
            let mut requests = self.0.requests.lock().unwrap();
            (requests.pop_front(), !requests.is_empty())
        };
        if more {
            self.0.wake();
        }
        request.map(egui::Event::AccessKitActionRequest)
    }

    /// The window is gone until it is published again.
    pub fn hide(&self) {
        self.forget();
        *self.0.adapter.lock().unwrap() = None;
    }

    /// Drop what it asked for.
    pub fn forget(&self) {
        self.0.requests.lock().unwrap().clear();
    }

    /// After a frame: show what egui described. `focused` says that this screen has the keys.
    pub fn publish(&self, output: &mut egui::FullOutput, focused: bool) {
        let update = output.platform_output.accesskit_update.take();
        self.show(update, focused, false);
    }

    /// A screen made for the locked session, which holds nothing of the person's.
    pub fn publish_locked(&self, output: &mut egui::FullOutput) {
        let update = output.platform_output.accesskit_update.take();
        self.show(update, true, true);
    }

    fn show(&self, update: Option<TreeUpdate>, focused: bool, for_lock: bool) {
        let shared = &self.0;
        let mut adapter = shared.adapter.lock().unwrap();
        if !self.enabled() {
            *adapter = None;
            return;
        }
        let Some(mut update) = update else {
            return;
        };
        let adapter = adapter.get_or_insert_with(|| {
            let handler = || Handler(shared.clone());
            accesskit_unix::Adapter::new(handler(), handler(), handler())
        });
        if shared.focused.swap(focused, Ordering::AcqRel) != focused {
            adapter.update_window_focus_state(focused);
        }
        adapter.update_if_active(|| {
            // Asked under the adapter's lock, which `Shared::lock` takes after it says so.
            if shared.locked.load(Ordering::Acquire) && !for_lock {
                return locked_tree(&shared.name);
            }
            let root = NodeId(egui::accesskit_root_id().value());
            for (id, node) in &mut update.nodes {
                if *id == root {
                    node.set_label(shared.name.as_str());
                } else {
                    hide_furniture(node);
                }
            }
            update
        });
    }

    /// The shell locks or unlocks the session. When this returns, nothing private is on the
    /// accessibility bus, and Tarot's programs have been told.
    pub fn lock(&self, locked: bool) {
        self.0.lock(locked);
        if let Some(writer) = &*self.0.writer.lock().unwrap() {
            let _ = writer.locked(locked);
        }
    }
}

/// For a program whose frames are run by eframe.
struct Frames {
    access: Access,
    focused: bool,
}
impl egui::Plugin for Frames {
    fn debug_name(&self) -> &'static str {
        "tarot-access"
    }
    fn input_hook(&mut self, input: &mut egui::RawInput) {
        self.focused = input.focused;
        input.events.extend(self.access.request());
    }
    fn output_hook(&mut self, output: &mut egui::FullOutput) {
        self.access.publish(output, self.focused);
    }
}

/// Add accessibility to a window of eframe's.
pub fn install(ctx: &egui::Context, name: &str) {
    let window = ctx.clone();
    let access = Access::start(name, Side::Program, move |on| {
        if on {
            window.enable_accesskit();
        } else {
            window.disable_accesskit();
        }
        window.request_repaint();
    });
    ctx.add_plugin(Frames {
        access,
        focused: false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> Arc<Shared> {
        Arc::new(Shared {
            side: Side::Program,
            name: name.into(),
            enabled: AtomicBool::new(true),
            locked: AtomicBool::new(false),
            focused: AtomicBool::new(false),
            requests: Mutex::default(),
            adapter: Mutex::new(None),
            writer: Mutex::new(None),
            wake: Box::new(|_| ()),
        })
    }
    fn press(node: u64) -> ActionRequest {
        ActionRequest {
            action: Action::Click,
            target: NodeId(node),
            data: None,
        }
    }

    #[test]
    fn a_locked_session_shows_only_that() {
        let tree = locked_tree("Letters");
        let said: Vec<_> = tree
            .nodes
            .iter()
            .map(|(_, node)| node.label().or(node.value()))
            .collect();
        assert_eq!(said, [Some("Letters"), Some("Locked")]);
        assert!(
            !tree
                .nodes
                .iter()
                .any(|(_, n)| n.supports_action(Action::Click))
        );
    }

    #[test]
    fn a_press_does_not_cross_the_lock() {
        let shared = named("Letters");
        let mut handler = Handler(shared.clone());
        let access = Access(shared.clone());
        handler.do_action(press(1));
        assert!(access.asked());
        shared.lock(true);
        assert!(!access.asked());
        handler.do_action(press(2));
        assert!(!access.asked());
        assert!(handler.request_initial_tree().is_some());
        shared.lock(false);
        assert!(!access.asked());
        assert!(handler.request_initial_tree().is_none());
    }

    #[test]
    fn requests_come_one_a_frame() {
        let shared = named("Letters");
        let mut handler = Handler(shared.clone());
        let access = Access(shared);
        for node in 0..1000 {
            handler.do_action(press(node));
        }
        let mut frames = 0;
        while access.request().is_some() {
            frames += 1;
        }
        assert_eq!(frames, MAX_WAITING);
    }

    #[test]
    fn panels_are_not_controls_and_scroll_bars_are_not_there() {
        let mut panel = Node::new(Role::Unknown);
        panel.add_action(Action::Click);
        panel.set_children([NodeId(5)]);
        hide_furniture(&mut panel);
        assert_eq!(panel.role(), Role::GenericContainer);
        assert!(!panel.supports_action(Action::Click));
        let mut bar = Node::new(Role::Unknown);
        hide_furniture(&mut bar);
        assert!(bar.is_hidden());
    }
}
