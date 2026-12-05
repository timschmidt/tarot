//! For tests only: with `TAROT_APPS_REPORT` set, every frame's controls are written
//! to that file with their names and places.
use super::write_whole;
use eframe::egui::{Context, Id, Rect, Response};
use std::{path::PathBuf, sync::LazyLock};

static REPORT: LazyLock<Option<PathBuf>> =
    LazyLock::new(|| std::env::var_os("TAROT_APPS_REPORT").map(PathBuf::from));

type Controls = Vec<(String, Rect)>;

fn id(part: &str) -> Id {
    Id::new(("kit-report", part))
}

pub fn control(response: &Response, name: &str) {
    if REPORT.is_some() && !response.ctx.will_discard() {
        let shown = response.rect.intersect(response.ctx.content_rect());
        response.ctx.data_mut(|data| {
            let controls: &mut Controls = data.get_temp_mut_or_default(id("now"));
            controls.push((name.to_owned(), shown));
        });
    }
}

/// Something the window says that is not a control, such as a notice.
pub fn said(ctx: &Context, what: &str) {
    if REPORT.is_some() {
        ctx.data_mut(|data| {
            let controls: &mut Controls = data.get_temp_mut_or_default(id("now"));
            controls.push((
                format!("said: {what}"),
                Rect::from_min_size(Default::default(), [1.0, 1.0].into()),
            ));
        });
    }
}

pub fn write(ctx: &Context) {
    let Some(path) = &*REPORT else { return };
    let controls: Controls = ctx
        .data_mut(|data| data.remove_temp(id("now")))
        .unwrap_or_default();
    let before: Option<Controls> = ctx.data(|data| data.get_temp(id("before")));
    if before.as_ref() == Some(&controls) {
        return;
    }
    let list: Vec<_> = controls
        .iter()
        .filter(|(_, at)| at.is_positive())
        .map(|(name, at)| serde_json::json!({"name": name, "x": at.center().x, "y": at.center().y}))
        .collect();
    let _ = write_whole(path, &serde_json::to_vec(&list).unwrap_or_default());
    ctx.data_mut(|data| data.insert_temp(id("before"), controls));
}
