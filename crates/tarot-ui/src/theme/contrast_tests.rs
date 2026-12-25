//! Every pair of roles that meets as text and what is behind it, in every theme.
use super::{Roles, contrast, faded, of};
use egui::Color32;
use tarot_core::appearance::Theme;

/// WCAG AA for ordinary text.
const TEXT: f32 = 4.5;
/// For what is large, a sign rather than text, or a command that does not work now.
const SIGN: f32 = 3.0;

fn along(shade: [Color32; 2], at: f32) -> Color32 {
    shade[0].lerp_to_gamma(shade[1], at)
}

type Pair = (&'static str, Color32, Color32, f32);

fn pairs(r: &Roles) -> Vec<Pair> {
    let mut pairs = Vec::new();
    let mut on = |name, behind: &[Color32], front: &[Color32], least| {
        for (at, behind) in behind.iter().enumerate() {
            for (nth, front) in front.iter().enumerate() {
                let name: &'static str = Box::leak(format!("{name} {at}/{nth}").into_boxed_str());
                pairs.push((name, *behind, *front, least));
            }
        }
    };
    on(
        "status",
        &[r.status, r.status_open],
        &[r.bright, r.text],
        TEXT,
    );
    on("battery", &[r.status], &[r.battery, r.battery_low], SIGN);
    on("gesture", &[r.gesture], &[r.text], TEXT);

    // Service pages lie on the menus' material and use both sets of text.
    let menu = [r.menu[0], r.menu[1]];
    let dark = [r.text, r.secondary, r.menu_text, r.menu_secondary];
    on("menu", &menu, &dark, TEXT);
    on("menu error", &menu, &[r.error], TEXT);
    on("menu focus", &menu, &[r.focus], SIGN);
    on(
        "menu row",
        &[r.menu_selected, r.menu_pressed],
        &[r.menu_text, r.menu_secondary],
        TEXT,
    );
    on("menu selection", &[r.menu_selection], &[r.menu_text], TEXT);
    on("menu disabled", &menu, &[r.disabled], SIGN);
    let controls = [r.control, r.control_hover, r.control_pressed];
    on("control", &controls, &[r.text, r.menu_text], TEXT);
    on("control disabled", &[r.control], &[r.disabled], SIGN);
    on("popup", &[r.popup, r.popup_well], &dark, TEXT);

    let notices = [r.notice, r.notice_row[0], r.notice_row[1]];
    on("notice", &notices, &[r.text, r.bright, r.secondary], TEXT);
    on("notice error", &[r.notice], &[r.error], TEXT);
    on("source", &[r.source, r.badge], &[r.bright], SIGN);
    on("message", &[r.message, r.volume], &[r.bright], TEXT);
    on("network", &[r.network_row], &dark, TEXT);
    on("network error", &[r.network_row], &[r.error], TEXT);
    on("drop", &[r.drop_target, r.drop_remove], &[r.bright], TEXT);
    on("switch on", &[r.switch_on], &[r.switch_on_label], TEXT);
    on("switch off", &[r.switch_off], &[r.switch_off_label], TEXT);

    let lock = [r.lock_text, r.lock_date, r.lock_message, r.lock_hint];
    on("lock", &[r.lock], &lock, TEXT);
    // On wallpaper and shade, the drawn screens are measured.
    let puck = [r.lock_puck[0], r.lock_puck[1]];
    on("lock glyph", &puck, &[r.lock_glyph], SIGN);
    on("lock row", &[r.lock_row], &[r.lock_text], TEXT);
    on("brand", &[r.brand_card], &[r.brand_mark], SIGN);
    on("lock field", &[r.lock_field], &[r.lock_text], TEXT);
    on("lock edge", &[r.lock], &[r.lock_field_edge], SIGN);
    on("call", &[r.call], &[r.lock_text, r.call_state], TEXT);
    let call = [r.call_answer, r.call_decline];
    on("call command", &call, &[r.action_text], TEXT);

    let keys = [r.keys, r.key, r.key_pressed];
    on("keys", &keys, &[r.key_text], TEXT);
    let keys = [r.key_function, r.key_function_pressed];
    on("function keys", &keys, &[r.key_function_text], TEXT);

    let rows = [r.page, r.row[0], r.row[1], r.row_pressed];
    let words = [r.page_text, r.page_muted, r.destructive];
    on("page", &rows, &words, TEXT);
    on("page link", &[r.page, r.row[0], r.row[1]], &[r.link], TEXT);
    let bands = [r.section, r.divider];
    on("section", &bands, &[r.page_text, r.page_muted], TEXT);
    // One line, in the middle of the header.
    let header = [along(r.header, 0.3), along(r.header, 0.7)];
    on("header", &header, &[r.page_text], TEXT);
    on("header link", &header, &[r.link], TEXT);
    let fields = [r.field, r.field_well, r.search_field];
    on("field", &fields, &[r.page_text, r.page_muted], TEXT);
    let bubbles = [r.sent, r.received];
    on("bubble", &bubbles, &[r.page_text, r.page_muted], TEXT);
    on("picture", &[r.picture], &[r.picture_glyph], SIGN);

    let pill = [r.pill[0], r.pill[1]];
    on("pill", &pill, &[r.pill_text], TEXT);
    on("pill pressed", &[r.pill_pressed], &[r.pill_text], TEXT);
    on("pill lit", &pill, &[r.pill_lit], SIGN);
    on(
        "pill disabled",
        &[along(r.pill, 0.5)],
        &[r.pill_disabled],
        SIGN,
    );
    for (name, fill, text) in [
        ("plain", r.plain, r.plain_text),
        ("dark", r.dark, r.dark_text),
        ("go", r.go, r.action_text),
        ("stop", r.stop, r.action_text),
    ] {
        // Where the label is; pressed, the button is its lower colour throughout.
        let band = [along(fill, 0.25), along(fill, 0.75), fill[1]];
        on(name, &band, &[text], TEXT);
        on(name, &band[..2], &[faded(text, fill)], SIGN);
    }
    on("dark page", &[r.dark_page], &[r.text, r.secondary], TEXT);
    pairs
}

#[test]
fn text_can_be_read_in_every_theme() {
    let mut faint = Vec::new();
    for theme in Theme::ALL {
        for (name, behind, front, least) in pairs(of(theme)) {
            let found = contrast(front, behind);
            if found < least {
                faint.push(format!(
                    "{theme:?} {name}: {found:.2} of {least}, {front:?} on {behind:?}"
                ));
            }
        }
    }
    assert!(faint.is_empty(), "{:#?}", faint);
}

#[test]
fn contrast_is_wcags() {
    let gray = Color32::from_gray(118);
    assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
    assert!((contrast(gray, gray) - 1.0).abs() < 0.001);
    assert!((contrast(gray, Color32::WHITE) - 4.54).abs() < 0.01);
}

/// Answering is green and ending is red whatever the theme, and they stay apart.
#[test]
fn go_is_green_and_stop_is_red_in_every_theme() {
    for theme in Theme::ALL {
        let r = of(theme);
        for go in [r.go[0], r.go[1], r.call_answer] {
            assert!(go.g() > go.r() && go.g() > go.b(), "{theme:?} {go:?}");
        }
        for stop in [
            r.stop[0],
            r.stop[1],
            r.call_decline,
            r.destructive,
            r.drop_remove,
        ] {
            let other = stop.g().max(stop.b());
            assert!(stop.r() > other.saturating_mul(3) / 2, "{theme:?} {stop:?}");
        }
    }
}
