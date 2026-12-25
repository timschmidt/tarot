//! com.canonical.dbusmenu, which KDE's appmenu protocol points at. Qt and libdbusmenu both
//! speak it. Each menu is asked for on its own, so that one reply never grows with the depth.
use super::*;
use zbus::message::Flags;

const INTERFACE: &str = "com.canonical.dbusmenu";
/// The only properties asked for. Qt sends its icons all the same, hence the larger total.
const PROPERTIES: [&str; 7] = [
    "type",
    "label",
    "enabled",
    "visible",
    "toggle-type",
    "toggle-state",
    "children-display",
];
const MAX_TOTAL: usize = 1024 * 1024;
const MAX_SUBMENUS: usize = 128;
const MAX_ROWS: usize = 1024;
/// Menus inside menus. A separator adds a step to a choice's path at every level, and a path
/// has at most `MAX_DEPTH + 1` steps.
const MAX_NESTING: usize = MAX_DEPTH / 2;

/// The number is a revision. Qt counts one for each menu, so replies cannot be compared by it;
/// the signals say when something changed.
type Layout = (u32, (i32, Attributes, Vec<OwnedValue>));

struct Reading {
    deadline: Instant,
    seen: BTreeSet<i32>,
    rows: usize,
    bytes: usize,
}

/// A row before its submenu is read.
struct Row {
    id: i32,
    label: String,
    enabled: bool,
    separator: bool,
    submenu: bool,
    checked: Option<bool>,
}

impl Export {
    pub fn dbusmenu(owner: &str, menu: &str) -> Result<Self> {
        Ok(Self {
            dbusmenu: true,
            ..Self::new(owner, menu, None, None)?
        })
    }
    pub(super) fn dbusmenu_rules(&self) -> Result<Vec<String>> {
        ["LayoutUpdated", "ItemsPropertiesUpdated"]
            .into_iter()
            .map(|member| {
                Ok(zbus::MatchRule::builder()
                    .msg_type(zbus::message::Type::Signal)
                    .sender(self.owner.as_str())?
                    .path(self.menu.as_str())?
                    .interface(INTERFACE)?
                    .member(member)?
                    .build()
                    .to_string())
            })
            .collect()
    }
    pub(super) fn dbusmenu_signal(&self, header: &zbus::message::Header<'_>) -> bool {
        header.interface().map(|s| s.as_str()) == Some(INTERFACE)
            && header.path().map(|s| s.as_str()) == Some(self.menu.as_str())
            && matches!(
                header.member().map(|s| s.as_str()),
                Some("LayoutUpdated" | "ItemsPropertiesUpdated")
            )
    }
}

impl Binding {
    /// `announce` tells each menu once that it is about to be shown: some applications only
    /// fill a menu then.
    pub(super) fn dbusmenu_snapshot(&self, announce: bool) -> Result<Snapshot> {
        let mut told = self.subscriptions.lock().unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        self.valid()?;
        let current = credentials(&self.connection, &self.export.owner)?;
        ensure!(
            self.peer.same_live_process(&current)?,
            "export connection changed"
        );
        let mut reading = Reading {
            deadline,
            seen: BTreeSet::new(),
            rows: 0,
            bytes: 0,
        };
        let told = announce.then_some(&mut *told);
        Ok(Snapshot {
            binding: self.id,
            items: self.dbusmenu_menu(0, 0, &mut reading, told)?,
        })
    }

    fn dbusmenu_menu(
        &self,
        id: i32,
        depth: usize,
        reading: &mut Reading,
        mut told: Option<&mut BTreeSet<u32>>,
    ) -> Result<Vec<Item>> {
        ensure!(
            reading.seen.insert(id) && reading.seen.len() <= MAX_SUBMENUS,
            "repeated or too many menus"
        );
        ensure!(Instant::now() < reading.deadline, "menu loading deadline");
        if told
            .as_mut()
            .is_some_and(|told| told.insert(id.cast_unsigned()))
        {
            // Not every application has this method, and the layout is what counts.
            let _ = self.call(self.export.menu.as_str(), INTERFACE, "AboutToShow", &(id,));
        }
        let message = self.call(
            self.export.menu.as_str(),
            INTERFACE,
            "GetLayout",
            &(id, 1i32, &PROPERTIES[..]),
        )?;
        reading.bytes += message.body().len();
        ensure!(
            reading.bytes <= MAX_TOTAL,
            "menu snapshot byte budget exceeded"
        );
        let (_, (parent, _, children)) = message.body().deserialize::<Layout>()?;
        ensure!(parent == id, "another menu was sent");
        reading.rows += children.len();
        ensure!(
            reading.rows <= MAX_ROWS,
            "menu snapshot item budget exceeded"
        );
        let mut runs = vec![Vec::new()];
        for child in &children {
            let Some(row) = row(child)? else {
                continue;
            };
            if row.separator {
                runs.push(Vec::new());
                continue;
            }
            let item = if row.submenu {
                // An empty menu is shown, but does not open.
                let items = if row.enabled && depth < MAX_NESTING {
                    self.dbusmenu_menu(row.id, depth + 1, reading, told.as_deref_mut())?
                } else {
                    Vec::new()
                };
                Item::Submenu {
                    label: row.label,
                    items,
                }
            } else {
                Item::Action {
                    label: row.label,
                    action: Action {
                        name: row.id.to_string(),
                        enabled: row.enabled,
                        parameter: String::new(),
                        state: row.checked.map(Scalar::Bool),
                        target: None,
                        supported: true,
                    },
                }
            };
            runs.last_mut().expect("there is always a run").push(item);
        }
        runs.retain(|run| !run.is_empty());
        Ok(if runs.len() > 1 {
            runs.into_iter()
                .map(|items| Item::Section { label: None, items })
                .collect()
        } else {
            runs.pop().unwrap_or_default()
        })
    }

    pub(super) fn dbusmenu_activate(&self, action: &Action) -> Result<Dispatch> {
        let id: i32 = action.name.parse()?;
        // Qt never answers this method, and an application may show a dialog before it returns.
        let message = zbus::Message::method_call(self.export.menu.as_str(), "Event")?
            .destination(self.export.owner.as_str())?
            .interface(INTERFACE)?
            .with_flags(Flags::NoReplyExpected)?
            .build(&(id, "clicked", Value::from(0i32), 0u32))?;
        Ok(match self.connection.send(&message) {
            Ok(()) => Dispatch::Sent,
            Err(_) => Dispatch::Uncertain,
        })
    }
}

/// None for a row that the application hides.
fn row(value: &OwnedValue) -> Result<Option<Row>> {
    let structure = <&Structure<'_>>::try_from(value)?;
    let [Value::I32(id), Value::Dict(properties), Value::Array(_)] = structure.fields() else {
        bail!("invalid menu item shape");
    };
    let text = |key: &'static str| -> Result<Option<String>> {
        Ok(properties.get::<_, &str>(&key)?.map(str::to_owned))
    };
    let flag = |key: &'static str| properties.get::<_, bool>(&key);
    if flag("visible")? == Some(false) {
        return Ok(None);
    }
    let kind = text("toggle-type")?.unwrap_or_default();
    let on = properties.get::<_, i32>(&"toggle-state")? == Some(1);
    Ok(Some(Row {
        id: *id,
        label: label(&text("label")?.unwrap_or_default()),
        enabled: flag("enabled")? != Some(false),
        separator: text("type")?.as_deref() == Some("separator"),
        submenu: text("children-display")?.as_deref() == Some("submenu"),
        checked: (!kind.is_empty()).then_some(on),
    }))
}

/// The words of a label: Qt may put a shortcut after a tab, which a phone has no use for.
fn label(text: &str) -> String {
    let words = text.split('\t').next().unwrap_or_default();
    let mut label = String::new();
    for character in words.chars() {
        if label.len() + character.len_utf8() > MAX_TEXT {
            break;
        }
        label.push(if character.is_control() {
            ' '
        } else {
            character
        });
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(properties: &[(&str, Value<'_>)]) -> OwnedValue {
        let properties: HashMap<&str, Value<'_>> = properties
            .iter()
            .map(|(key, value)| (*key, value.try_clone().unwrap()))
            .collect();
        let children: Vec<Value<'_>> = vec![];
        Value::from((7i32, properties, children))
            .try_to_owned()
            .unwrap()
    }

    #[test]
    fn rows_are_read_as_qt_and_libdbusmenu_send_them() {
        let plain = row(&item(&[("label", "_Open\tCtrl+O".into())]))
            .unwrap()
            .unwrap();
        assert_eq!((plain.id, plain.label.as_str()), (7, "_Open"));
        assert!(plain.enabled && !plain.separator && !plain.submenu && plain.checked.is_none());
        let checked = row(&item(&[
            ("toggle-type", "checkmark".into()),
            ("toggle-state", 1i32.into()),
            ("enabled", false.into()),
        ]))
        .unwrap()
        .unwrap();
        assert_eq!(checked.checked, Some(true));
        assert!(!checked.enabled);
        assert!(
            row(&item(&[("visible", false.into())])).unwrap().is_none(),
            "hidden rows are left out"
        );
        assert!(
            row(&item(&[("children-display", "submenu".into())]))
                .unwrap()
                .unwrap()
                .submenu
        );
        assert!(
            row(&item(&[("type", "separator".into())]))
                .unwrap()
                .unwrap()
                .separator
        );
    }

    #[test]
    fn a_row_of_another_shape_is_refused() {
        assert!(row(&Value::from(3i32).try_to_owned().unwrap()).is_err());
        assert!(row(&Value::from((3i32, "words")).try_to_owned().unwrap()).is_err());
        assert!(row(&item(&[("label", 5i32.into())])).is_err());
    }

    #[test]
    fn a_label_is_bounded_and_has_no_control_characters() {
        assert_eq!(label("Two\nlines"), "Two lines");
        let long = label(&"é".repeat(MAX_TEXT));
        assert!(long.len() <= MAX_TEXT && long.chars().all(|c| c == 'é'));
    }
}
