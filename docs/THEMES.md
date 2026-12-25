# Themes and text size

The device menu's **Appearance** page chooses the theme and the size of text. Both apply
at once to the shell, the keyboard, the locker and Tarot's apps, and stay after a restart.
Typing "theme" or "text size" into Just type finds the page too.

| Theme | From | Differs in |
| --- | --- | --- |
| Nocturne | [Tarot's packet](Tarot_Design_Packet/README.txt) | The default |
| Gold | [The Fx0 packet](FX0_GOLD_REFERENCE.md) | Everything: warm panels, pages, keys, lock and wallpaper |
| Heritage, Vellum | Tarot's packet | Wallpaper and accent; the packet gives them Nocturne's other colours |

Text is Normal, Large (×1.15) or Larger (×1.3). Rows grow with it. A title too long for its
place ends in "…". Other people's apps keep their own look.

## For other programs

The shell writes `settings.toml` in `$XDG_CONFIG_HOME/tarot` (`~/.config/tarot`):

```toml
[appearance]
theme = "gold"       # nocturne, gold, heritage or vellum
text_scale = 1.15    # what text is multiplied by
```

This is the one place to read the text size from, for example for GTK's
`text-scaling-factor`. The section is missing until some setting is changed; that
means Nocturne and 1. The file is always replaced as a whole. Programs that Tarot starts find its
path in `TAROT_SETTINGS`. `tarot_ui::theme::follow` reads it and waits for changes with
inotify, so nothing polls.

A theme that is not known, from a newer version or a typing error, is Nocturne; a size that
is not known is the nearest one. Neither loses other settings.

## Roles

No view names a colour. It asks `theme::roles()` for a use, such as `page_text` or
`key_pressed`, each time it draws. [`theme/roles.rs`](../crates/tarot-ui/src/theme/roles.rs)
has all of them with a line on what each is for, and one table for each theme. Green and red
buttons mean the same in all of them.

The lock screen and the start-up picture lie on the theme's wallpaper. `lock_shade` and
`brand_shade` darken it as much as that wallpaper needs for text to be read.

To add a theme: a table there, a wallpaper and its line in `scripts/design-assets.py`, and a
name in `tarot_core::appearance::Theme`. The tests below then cover it.

Heights that hold text are written `theme::grow(48.0)`. Use `theme::line` for one line that
may be too long, `theme::fitting` for a short label on a key or button, and
`theme::centered` for text in the middle of an area.

## Checks

- `theme/contrast_tests.rs` measures every pair of a text colour and what it is drawn on, in
  every theme: 4.5:1 for text, 3:1 for signs and for commands that do not work now.
- The `screens` tests of `tarot-ui` and `tarot-apps` and the locker's own draw the main
  screens without a display, on the panels in `tarot_ui::check::PANELS`, with every text
  size. They fail on text that is cut off or lies over other text. They then measure the
  contrast of all text as it was drawn, in every theme.
- `tests/theme_replay.py` changes the theme of a running session.

To look at the pictures, in the look that a settings file has:

```sh
TAROT_SCREENS=/tmp/pictures TAROT_SETTINGS=$PWD/my-settings.toml \
    cargo test -p tarot-ui -p tarot-lock -p tarot-apps pictures
```

The packets' own colours failed in a few places, and are darker or lighter here: Nocturne's
muted text and links on pages, the white labels on Go and Stop, and Gold's links.
