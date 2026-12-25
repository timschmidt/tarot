# Dependencies

Tarot's programs are made of about 350 packages from crates.io. Their licences are in
[LICENCES.md](LICENCES.md). This page is about their faults, doubles and size.

```sh
cargo deny --workspace check advisories bans sources    # deny.toml
```

CI runs it for each change and once a week, because faults are found in crates that did
not change.

## Reviewed December 24, 2026

Raised because of known faults:

| Crate | From, to | Fault, and where Tarot met it |
| --- | --- | --- |
| quick-xml | 0.38, 0.41 | A made-up podcast feed could keep the Podcasts app busy for hours |
| serde_json | 1.0.154, 1.0.157 | A made-up document could end the program that reads it |
| zip | 2.6, 9.4 | Links and modes when unpacking. `tarot-android` only reads single files, so it was not affected |
| url | 2.5.8, 2.5.9 | Only for `blob:` addresses, which Tarot does not open |

serde, pin-project-lite, async-executor, ab_glyph and owned_ttf_parser moved off
versions that their authors had withdrawn.

Nobody works any more on six crates; [deny.toml](../deny.toml) names them and why each
stays. The one to act on is zbus: version 6 took in zvariant and zbus_names. It changes
the interface that most of Tarot's services use, so it is a change of its own.

## Doubles

| Crate | Versions | Why |
| --- | --- | --- |
| rustix, linux-raw-sys, calloop, calloop-wayland-source, smithay-client-toolkit | 2 each | winit 0.30 and drm 0.14 use the older ones; Smithay and Tarot the newer |
| getrandom | 3 | 0.2 for ring, 0.3 and 0.4 for others |
| thiserror, syn, miniz_oxide, toml_datetime | 2 each | Mostly only while compiling |

None is worth a changed copy of another project. They go when winit and Smithay move.

## Size

| Program | MiB, stripped | |
| --- | --- | --- |
| `tarot` | 14.2 | The shell with its icons and wallpaper, Smithay, and resvg for app icons |
| `tarot-apps` | 12.2 | All apps in one program |
| `tarot-lock`, `tarot-keyboard` | 5.5, 5.1 | |
| `tarot-report`, `tarot-android`, `tarot-session` | 1.8, 1.7, 1.5 | |

Each program with an interface carries egui's own fonts, 1.3 MiB. They stay: they hold
emoji, symbols and letters of one width, which Lato lacks. Default features that Tarot does not
use are switched off in each `Cargo.toml`; the release build uses thin link-time
optimisation and one code generation unit.
