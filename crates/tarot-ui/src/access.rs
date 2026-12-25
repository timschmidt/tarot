//! What screen readers and other assistive programs are told beyond what egui's own widgets say
//! of themselves. Costs nothing while no such program runs. See docs/ACCESSIBILITY.md.
use egui::{
    Rect, Response, Sense, Ui, WidgetInfo, WidgetType,
    accesskit::{Action, Live, Node, Role},
};

/// Whether this frame is being described to somebody.
pub fn on(ctx: &egui::Context) -> bool {
    ctx.accesskit_node_builder(egui::accesskit_root_id(), |_| ())
        .is_some()
}

/// Text that is painted without a widget.
pub fn text(ui: &Ui, name: &str, rect: Rect, text: &str) {
    if on(ui.ctx()) && !text.is_empty() {
        ui.interact(rect, ui.id().with(("access", name)), Sense::hover())
            .widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, text));
    }
}

/// Text that is read aloud when it changes, wherever the person is.
pub fn news(ui: &Ui, name: &str, rect: Rect, what: &str) {
    text(ui, name, rect, what);
    node(ui.ctx(), ui.id().with(("access", name)), |node| {
        node.set_live(Live::Polite);
    });
}

/// Say more about a control that egui has already described.
pub fn describe(response: &Response, more: impl FnOnce(&mut Node)) {
    node(&response.ctx, response.id, more);
}

/// A name that says more than the words or the sign painted on the control.
pub fn name(response: &Response, name: &str) {
    describe(response, |node| node.set_label(name));
}

/// What a sighted person reads beside or below the control's name.
pub fn detail(response: &Response, detail: &str) {
    if !detail.is_empty() {
        describe(response, |node| node.set_description(detail));
    }
}

/// A field for a password or a PIN. What was typed never gets here, only how much, which the
/// dots on the screen show as well.
pub fn secret(response: &Response, name: &str, typed: usize) {
    describe(response, |node| {
        node.set_role(Role::PasswordInput);
        node.set_label(name);
        node.clear_value();
        node.set_description(match typed {
            0 => "Empty".to_owned(),
            1 => "1 character".to_owned(),
            typed => format!("{typed} characters"),
        });
    });
}

fn node(ctx: &egui::Context, id: egui::Id, more: impl FnOnce(&mut Node)) {
    ctx.accesskit_node_builder(id, more);
}

/// An assistive program pressed this control. `Response::clicked` includes this; ask only
/// where touches are followed without it.
pub fn pressed(response: &Response) -> bool {
    response.enabled()
        && response
            .ctx
            .input(|input| input.has_accesskit_action_request(response.id, Action::Click))
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tree;
