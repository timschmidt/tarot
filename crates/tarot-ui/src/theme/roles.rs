//! What each colour is for. Shell, lock, keyboard and Tarot's apps name a role and never
//! a colour, so a theme is one table. Names say the use, not the shade.
use egui::Color32;
use tarot_core::design as token;

const fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// A material that is shaded from its first colour at the top to its second at the bottom.
pub type Shade = [Color32; 2];

#[derive(Clone, Debug)]
pub struct Roles {
    // The bars at the top and bottom of the screen.
    pub status: Color32,
    /// Behind the title while its menu is open.
    pub status_open: Color32,
    pub battery: Color32,
    pub battery_low: Color32,
    pub gesture: Color32,
    pub gesture_mark: Color32,

    // Text and controls on dark surfaces and the wallpaper.
    pub text: Color32,
    /// Titles and labels that stand directly on the wallpaper or a scrim.
    pub bright: Color32,
    pub secondary: Color32,
    /// Hints on a scrim.
    pub hint: Color32,
    pub disabled: Color32,
    pub error: Color32,
    pub focus: Color32,
    pub control: Color32,
    pub control_hover: Color32,
    pub control_pressed: Color32,
    pub control_edge: Color32,
    /// Dark tracks (sliders, levels) and fills for unavailable artwork.
    pub track: Color32,
    /// A level that has no effect, such as the volume while muted.
    pub level_idle: Color32,
    /// Lists that open above other controls, and the wells of text fields.
    pub popup: Color32,
    pub popup_well: Color32,
    pub popup_edge: Color32,

    // Over the wallpaper. Drawn translucent.
    pub scrim: Color32,
    /// Covers the wallpaper under the Launcher's labels, if it needs that.
    pub launcher_scrim: Color32,
    pub search_pill: Color32,
    pub search_pill_edge: Color32,
    pub card_edge: Color32,

    // The top menus.
    pub menu: Shade,
    pub menu_edge: Color32,
    pub menu_text: Color32,
    pub menu_secondary: Color32,
    pub menu_selected: Color32,
    pub menu_pressed: Color32,
    pub menu_selection: Color32,
    pub slider_rail: Color32,
    pub slider_fill: Color32,
    pub slider_knob: Color32,
    pub slider_knob_edge: Color32,

    // Notifications and short messages.
    pub notice: Color32,
    pub notice_edge: Color32,
    pub notice_row: Shade,
    pub source: Color32,
    pub source_edge: Color32,
    pub badge: Color32,
    pub message: Color32,
    pub volume: Color32,
    pub network_row: Color32,
    pub drop_target: Color32,
    /// The drop target that removes something, while a finger is over it.
    pub drop_remove: Color32,

    // The switch, the same on light and dark surfaces.
    pub switch_on: Color32,
    pub switch_off: Color32,
    pub switch_knob: Color32,
    pub switch_on_label: Color32,
    pub switch_off_label: Color32,

    // The lock, and the shell's own page when the lock program is not there.
    pub lock: Color32,
    pub lock_text: Color32,
    pub lock_date: Color32,
    pub lock_message: Color32,
    pub lock_hint: Color32,
    /// Darkens the wallpaper behind the lock. Drawn translucent, like the row and the ring.
    pub lock_shade: Color32,
    pub lock_row: Color32,
    pub lock_row_edge: Color32,
    /// The ring that the puck is dragged up in.
    pub lock_ring: Color32,
    pub lock_ring_edge: Color32,
    pub lock_puck: Shade,
    pub lock_puck_edge: Color32,
    pub lock_glyph: Color32,
    pub lock_field: Color32,
    pub lock_field_edge: Color32,
    /// The number pad's keys. Drawn translucent.
    pub pad_key: Shade,
    pub pad_key_edge: Color32,
    pub call: Color32,
    pub call_state: Color32,
    pub call_answer: Color32,
    pub call_decline: Color32,

    // Tarot's mark and name while it starts.
    pub brand_mark: Color32,
    pub brand_card: Color32,
    pub brand_name: Color32,
    pub brand_shade: Color32,

    // The keyboard.
    pub keys: Color32,
    pub key: Color32,
    pub key_pressed: Color32,
    pub key_edge: Color32,
    pub key_text: Color32,
    pub key_function: Color32,
    pub key_function_pressed: Color32,
    pub key_function_text: Color32,
    pub key_trail: Color32,

    // Light pages: Tarot's apps and the search page.
    pub page: Color32,
    pub page_text: Color32,
    pub page_muted: Color32,
    pub divider: Color32,
    /// Section headings' fill, and rails on light pages.
    pub section: Color32,
    /// Text commands, marks for something new, and levels.
    pub link: Color32,
    pub accent: Color32,
    pub destructive: Color32,
    pub header: Shade,
    pub header_edge: Color32,
    pub row: Shade,
    pub row_pressed: Color32,
    pub field: Color32,
    pub field_well: Color32,
    pub search_field: Color32,
    pub search_field_edge: Color32,
    /// The large glyph of a page without content.
    pub empty_glyph: Color32,
    /// In place of a missing picture.
    pub picture: Color32,
    pub picture_glyph: Color32,
    pub sent: Color32,
    pub sent_edge: Color32,
    pub received: Color32,
    pub received_edge: Color32,

    // Commands in apps.
    pub pill: Shade,
    pub pill_edge: Color32,
    pub pill_line: Color32,
    pub pill_pressed: Color32,
    pub pill_text: Color32,
    pub pill_disabled: Color32,
    /// A command that is switched on.
    pub pill_lit: Color32,
    pub plain: Shade,
    pub plain_text: Color32,
    pub plain_edge: Color32,
    pub dark: Shade,
    pub dark_text: Color32,
    pub dark_edge: Color32,
    /// Success and answering: green in every theme.
    pub go: Shade,
    pub go_edge: Color32,
    /// Ending and deleting: red in every theme.
    pub stop: Shade,
    pub stop_edge: Color32,
    pub action_text: Color32,

    // Dark pages in apps: calls, players and dials.
    pub dark_page: Color32,
    pub dark_track: Color32,
}

pub static NOCTURNE: Roles = NOCTURNE_ROLES;

const WHITE: Color32 = Color32::WHITE;
const TEXT: Color32 = rgb(token::DASHBOARD_TEXT_COLOR);
const APP_TEXT: Color32 = rgb(token::APP_TEXT_COLOR);

const NOCTURNE_ROLES: Roles = Roles {
    status: rgb(token::STATUS_COLOR),
    status_open: Color32::from_rgb(63, 73, 66),
    battery: Color32::from_rgb(112, 168, 73),
    battery_low: Color32::from_rgb(203, 77, 64),
    gesture: rgb(token::GESTURE_COLOR),
    gesture_mark: Color32::from_rgb(83, 108, 112),

    text: TEXT,
    bright: WHITE,
    secondary: Color32::from_rgb(178, 189, 176),
    hint: Color32::LIGHT_GRAY,
    disabled: Color32::from_rgb(124, 132, 126),
    // The token's destructive red is for light surfaces; here it reads at only 2:1.
    error: Color32::from_rgb(229, 129, 109),
    focus: rgb(token::NOCTURNE_FOCUS_COLOR),
    control: Color32::from_rgb(58, 66, 61),
    control_hover: Color32::from_rgb(76, 88, 78),
    control_pressed: Color32::from_rgb(49, 83, 77),
    control_edge: Color32::from_rgb(92, 104, 95),
    track: Color32::from_rgb(72, 80, 76),
    level_idle: Color32::GRAY,
    popup: Color32::from_gray(27),
    popup_well: Color32::from_gray(10),
    popup_edge: Color32::from_gray(60),

    scrim: Color32::BLACK,
    launcher_scrim: Color32::TRANSPARENT,
    search_pill: Color32::BLACK,
    search_pill_edge: WHITE,
    card_edge: Color32::from_rgb(218, 227, 215),

    menu: [Color32::from_rgb(72, 77, 76), Color32::from_rgb(38, 45, 46)],
    menu_edge: Color32::from_rgb(123, 138, 125),
    menu_text: Color32::from_rgb(231, 236, 225),
    menu_secondary: Color32::from_rgb(182, 196, 173),
    menu_selected: Color32::from_rgb(81, 99, 81),
    menu_pressed: Color32::from_rgb(93, 111, 91),
    menu_selection: Color32::from_rgb(95, 115, 91),
    slider_rail: Color32::from_rgb(19, 29, 29),
    slider_fill: Color32::from_rgb(153, 173, 147),
    slider_knob: Color32::from_rgb(194, 202, 185),
    slider_knob_edge: Color32::from_rgb(154, 163, 148),

    notice: Color32::from_rgb(24, 32, 36),
    notice_edge: Color32::from_rgb(65, 83, 84),
    notice_row: [Color32::from_rgb(66, 70, 71), Color32::from_rgb(35, 40, 42)],
    source: Color32::from_rgb(66, 88, 91),
    source_edge: Color32::from_rgb(143, 167, 164),
    badge: Color32::from_rgb(94, 131, 146),
    message: Color32::from_rgb(24, 31, 35),
    volume: Color32::from_rgb(30, 39, 44),
    network_row: Color32::from_rgb(35, 40, 44),
    drop_target: Color32::from_rgb(30, 35, 40),
    drop_remove: Color32::from_rgb(150, 45, 45),

    switch_on: Color32::from_rgb(31, 122, 179),
    switch_off: Color32::from_rgb(170, 179, 159),
    switch_knob: Color32::from_rgb(242, 243, 237),
    switch_on_label: Color32::from_rgb(243, 245, 233),
    switch_off_label: Color32::from_rgb(243, 245, 233),

    lock: Color32::from_rgb(20, 29, 34),
    lock_text: Color32::from_rgb(245, 244, 232),
    lock_date: Color32::from_rgb(212, 222, 208),
    lock_message: Color32::from_gray(210),
    lock_hint: Color32::from_rgb(197, 210, 193),
    lock_shade: Color32::from_rgb(1, 11, 16),
    lock_row: Color32::from_rgb(18, 38, 41),
    lock_row_edge: Color32::from_rgb(83, 108, 102),
    lock_ring: Color32::from_rgb(16, 30, 35),
    lock_ring_edge: Color32::from_rgb(207, 216, 197),
    lock_puck: [Color32::from_rgb(72, 76, 77), Color32::from_rgb(32, 37, 39)],
    lock_puck_edge: Color32::from_rgb(195, 207, 194),
    lock_glyph: Color32::from_rgb(228, 234, 219),
    lock_field: Color32::from_rgb(45, 56, 62),
    lock_field_edge: Color32::from_rgb(132, 166, 177),
    pad_key: [WHITE, Color32::from_rgb(23, 29, 32)],
    pad_key_edge: Color32::from_rgb(170, 187, 168),
    call: Color32::from_rgb(38, 44, 46),
    call_state: Color32::from_gray(200),
    call_answer: Color32::from_rgb(70, 140, 64),
    call_decline: Color32::from_rgb(185, 64, 52),

    brand_mark: Color32::from_rgb(205, 185, 139),
    brand_card: Color32::from_rgb(11, 35, 42),
    brand_name: Color32::from_rgb(240, 233, 212),
    brand_shade: Color32::from_rgb(6, 18, 26),

    keys: Color32::from_rgb(159, 168, 162),
    key: Color32::from_rgb(224, 228, 217),
    key_pressed: Color32::from_rgb(186, 194, 180),
    key_edge: Color32::from_rgb(132, 142, 134),
    key_text: APP_TEXT,
    key_function: Color32::from_rgb(47, 52, 53),
    key_function_pressed: Color32::from_rgb(78, 86, 86),
    key_function_text: TEXT,
    key_trail: Color32::from_rgb(38, 92, 99),

    page: rgb(token::APP_SURFACE_COLOR),
    page_text: APP_TEXT,
    page_muted: rgb(token::MUTED_TEXT_COLOR),
    divider: rgb(token::DIVIDER_COLOR),
    section: Color32::from_rgb(187, 197, 182),
    link: Color32::from_rgb(78, 121, 140),
    accent: rgb(token::NOCTURNE_ACCENT_COLOR),
    destructive: rgb(token::DESTRUCTIVE_COLOR),
    header: [
        Color32::from_rgb(240, 240, 235),
        Color32::from_rgb(183, 188, 181),
    ],
    header_edge: Color32::from_rgb(150, 157, 148),
    row: [
        Color32::from_rgb(250, 250, 245),
        Color32::from_rgb(229, 231, 222),
    ],
    row_pressed: Color32::from_rgb(205, 216, 203),
    field: Color32::from_rgb(208, 215, 202),
    field_well: Color32::from_rgb(214, 220, 209),
    search_field: Color32::from_rgb(247, 249, 238),
    search_field_edge: Color32::from_rgb(164, 180, 157),
    empty_glyph: Color32::from_rgb(160, 174, 156),
    picture: Color32::from_rgb(98, 124, 108),
    picture_glyph: Color32::from_rgb(190, 203, 178),
    sent: Color32::from_rgb(208, 223, 186),
    sent_edge: Color32::from_rgb(176, 196, 150),
    received: Color32::from_rgb(250, 250, 245),
    received_edge: Color32::from_rgb(214, 219, 207),

    pill: [Color32::from_rgb(62, 68, 69), Color32::from_rgb(40, 46, 48)],
    pill_edge: Color32::from_rgb(20, 24, 25),
    pill_line: Color32::from_rgb(24, 28, 29),
    pill_pressed: Color32::from_rgb(64, 88, 84),
    pill_text: TEXT,
    pill_disabled: Color32::from_rgb(104, 112, 108),
    pill_lit: Color32::from_rgb(170, 206, 104),
    plain: [
        Color32::from_rgb(250, 251, 248),
        Color32::from_rgb(198, 204, 194),
    ],
    plain_text: APP_TEXT,
    plain_edge: Color32::from_rgb(150, 157, 148),
    dark: [Color32::from_rgb(72, 77, 76), Color32::from_rgb(36, 43, 44)],
    dark_text: TEXT,
    dark_edge: Color32::from_rgb(100, 110, 106),
    go: [
        Color32::from_rgb(150, 190, 86),
        Color32::from_rgb(52, 115, 61),
    ],
    go_edge: Color32::from_rgb(150, 190, 120),
    stop: [
        Color32::from_rgb(222, 112, 93),
        Color32::from_rgb(155, 48, 44),
    ],
    stop_edge: Color32::from_rgb(214, 130, 116),
    action_text: WHITE,

    dark_page: Color32::from_rgb(24, 45, 40),
    dark_track: Color32::from_rgb(58, 82, 75),
};
