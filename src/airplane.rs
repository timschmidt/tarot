//! Airplane mode: Wi-Fi, Bluetooth and the mobile network off together, and afterwards
//! those back on that were on before.
//!
//! What was on is written down first, so airplane mode outlasts a restart; the radio
//! services themselves would come back on. Their own answers decide what is shown: a
//! radio that is still on is named.
use crate::{CalloopData, Compositor};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use smithay::reexports::calloop::{LoopHandle, channel};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};
use zbus::{
    blocking::{Connection, connection::Builder},
    names::OwnedInterfaceName,
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const MM: &str = "org.freedesktop.ModemManager1";
const MM_PATH: &str = "/org/freedesktop/ModemManager1";
const MODEM: &str = "org.freedesktop.ModemManager1.Modem";

/// What was on before airplane mode. Adapters and modems are not told apart by their
/// paths, which change with every restart.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
struct Before {
    wifi: bool,
    bluetooth: bool,
    mobile: bool,
    /// NetworkManager's own switch for mobile data, on also with the modem off.
    data: bool,
}

/// What the services say now; None where there is no such radio.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Radios {
    wifi: Option<bool>,
    bluetooth: Option<bool>,
    mobile: Option<bool>,
}

impl Radios {
    fn named(self) -> [(&'static str, Option<bool>); 3] {
        [
            ("Wi-Fi", self.wifi),
            ("Bluetooth", self.bluetooth),
            ("Mobile network", self.mobile),
        ]
    }

    fn still_on(self) -> Option<String> {
        list(self, |on| on, "still on")
    }

    fn not_back(self, before: Before) -> Option<String> {
        let wanted = [before.wifi, before.bluetooth, before.mobile];
        let mut missing = self;
        for (radio, wanted) in [
            &mut missing.wifi,
            &mut missing.bluetooth,
            &mut missing.mobile,
        ]
        .into_iter()
        .zip(wanted)
        {
            // Hardware that is gone by now, or was off before, is not missed.
            *radio = radio.filter(|_| wanted);
        }
        list(missing, |on| !on, "still off")
    }
}

fn list(radios: Radios, which: impl Fn(bool) -> bool, end: &str) -> Option<String> {
    let names: Vec<_> = radios
        .named()
        .into_iter()
        .filter(|(_, on)| on.is_some_and(&which))
        .map(|(name, _)| name)
        .collect();
    (!names.is_empty()).then(|| format!("{} {end}", names.join(", ")))
}

type Objects = HashMap<OwnedObjectPath, HashMap<OwnedInterfaceName, HashMap<String, OwnedValue>>>;

struct Services {
    bus: Connection,
}

impl Services {
    fn connect(address: Option<&str>) -> Result<Self> {
        let builder = match address {
            Some(address) => Builder::address(address)?,
            None => Builder::system()?,
        };
        // A modem takes its time.
        let bus = builder.method_timeout(Duration::from_secs(25)).build()?;
        Ok(Self { bus })
    }

    fn property<T: TryFrom<OwnedValue>>(
        &self,
        service: &str,
        path: &str,
        interface: &str,
        name: &str,
    ) -> Option<T> {
        let reply = self
            .bus
            .call_method(
                Some(service),
                path,
                Some(PROPERTIES),
                "Get",
                &(interface, name),
            )
            .ok()?;
        T::try_from(reply.body().deserialize::<OwnedValue>().ok()?).ok()
    }

    fn set(
        &self,
        service: &str,
        path: &str,
        interface: &str,
        name: &str,
        value: bool,
    ) -> Result<()> {
        self.bus.call_method(
            Some(service),
            path,
            Some(PROPERTIES),
            "Set",
            &(interface, name, Value::from(value)),
        )?;
        Ok(())
    }

    fn objects(&self, service: &str, root: &str, interface: &str) -> Vec<(String, Object)> {
        let Ok(reply) = self.bus.call_method(
            Some(service),
            root,
            Some("org.freedesktop.DBus.ObjectManager"),
            "GetManagedObjects",
            &(),
        ) else {
            return Vec::new();
        };
        let body = reply.body();
        let Ok(objects) = body.deserialize::<Objects>() else {
            return Vec::new();
        };
        objects
            .into_iter()
            .filter_map(|(path, mut interfaces)| {
                let name = OwnedInterfaceName::try_from(interface).ok()?;
                Some((path.to_string(), interfaces.remove(&name)?))
            })
            .collect()
    }

    fn adapters(&self) -> Vec<(String, bool)> {
        self.objects(BLUEZ, "/", ADAPTER)
            .into_iter()
            .map(|(path, object)| (path, get(&object, "Powered").unwrap_or(false)))
            .collect()
    }

    fn modems(&self) -> Vec<(String, bool)> {
        self.objects(MM, MM_PATH, MODEM)
            .into_iter()
            .map(|(path, object)| (path, modem_on(&object)))
            .collect()
    }

    fn radios(&self) -> Radios {
        let any = |radios: Vec<(String, bool)>| {
            (!radios.is_empty()).then(|| radios.iter().any(|(_, on)| *on))
        };
        Radios {
            wifi: self.property(NM, NM_PATH, NM, "WirelessEnabled"),
            bluetooth: any(self.adapters()),
            mobile: any(self.modems()),
        }
    }

    fn mobile_data(&self) -> bool {
        self.property(NM, NM_PATH, NM, "WwanEnabled") == Some(true)
    }

    /// Ask every radio. The answers do not matter here; `radios` reads what came of it.
    fn switch(&self, off: bool, before: Before) {
        let ask = |radio: &str, result: Result<()>| {
            if let Err(error) = result {
                tracing::warn!(radio, %error, "airplane mode");
            }
        };
        if off || before.wifi {
            ask("Wi-Fi", self.set(NM, NM_PATH, NM, "WirelessEnabled", !off));
        }
        if off || before.bluetooth {
            for (path, _) in self.adapters() {
                ask(
                    "Bluetooth",
                    self.set(BLUEZ, &path, ADAPTER, "Powered", !off),
                );
            }
        }
        // NetworkManager would switch the modem back by its own setting.
        if off || before.data {
            ask(
                "mobile data",
                self.set(NM, NM_PATH, NM, "WwanEnabled", !off),
            );
        }
        if off || before.mobile {
            for (path, on) in self.modems() {
                if on != off {
                    continue;
                }
                let enable = |on: bool| -> Result<()> {
                    self.bus
                        .call_method(Some(MM), path.as_str(), Some(MODEM), "Enable", &(on,))?;
                    Ok(())
                };
                let power = |state: u32| -> Result<()> {
                    self.bus.call_method(
                        Some(MM),
                        path.as_str(),
                        Some(MODEM),
                        "SetPowerState",
                        &(state,),
                    )?;
                    Ok(())
                };
                // MM_MODEM_POWER_STATE_LOW and _ON. A disabled modem may still talk to
                // the network; one in low power does not.
                if off {
                    ask("modem", enable(false));
                    ask("modem power", power(2));
                } else {
                    ask("modem power", power(3));
                    ask("modem", enable(true));
                }
            }
        }
    }

    /// Radios take a moment; read until they agree or time is up.
    fn settle(&self, trouble: impl Fn(Radios) -> Option<String>) -> Option<String> {
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            let found = trouble(self.radios());
            if found.is_none() || Instant::now() >= deadline {
                return found;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

type Object = HashMap<String, OwnedValue>;

fn get<T: TryFrom<OwnedValue>>(object: &Object, name: &str) -> Option<T> {
    T::try_from(object.get(name)?.try_clone().ok()?).ok()
}

/// Low power is off, whatever the state. Where the power is not told, a modem that is
/// enabled or on its way there is on.
fn modem_on(object: &Object) -> bool {
    match get::<u32>(object, "PowerState") {
        Some(1 | 2) => false,
        _ => get::<i32>(object, "State").is_some_and(|state| state >= 5),
    }
}

struct Record {
    path: PathBuf,
}

impl Record {
    fn find() -> Result<Self> {
        let state = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state")))
            .context("No home folder")?;
        Ok(Self {
            path: state.join("tarot/airplane-mode.json"),
        })
    }

    /// None when airplane mode is off. A record that cannot be read still means on;
    /// then nothing is known to come back, and everything is tried.
    fn read(&self) -> Option<Before> {
        let text = fs::read_to_string(&self.path).ok()?;
        Some(serde_json::from_str(&text).unwrap_or(Before {
            wifi: true,
            bluetooth: true,
            mobile: true,
            data: true,
        }))
    }

    fn write(&self, before: Before) -> Result<()> {
        fs::create_dir_all(self.path.parent().context("no folder")?)?;
        let next = self.path.with_extension("new");
        fs::write(&next, serde_json::to_string(&before)?)?;
        fs::rename(next, &self.path)?;
        Ok(())
    }

    fn remove(&self) -> Result<()> {
        match fs::remove_file(&self.path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }
}

fn change(record: &Record, address: Option<&str>, on: bool) -> Result<Option<String>> {
    let services = Services::connect(address)?;
    if on {
        // Asked again for a radio that did not obey, the first record holds.
        if record.read().is_none() {
            let now = services.radios();
            record.write(Before {
                wifi: now.wifi == Some(true),
                bluetooth: now.bluetooth == Some(true),
                mobile: now.mobile == Some(true),
                data: services.mobile_data(),
            })?;
        }
        services.switch(true, Before::default());
        Ok(services.settle(Radios::still_on))
    } else {
        let before = record.read().unwrap_or_default();
        services.switch(false, before);
        record.remove()?;
        Ok(services.settle(|radios| radios.not_back(before)))
    }
}

pub struct Server {
    requests: mpsc::SyncSender<bool>,
}

impl Server {
    pub fn request(&self, on: bool) -> bool {
        self.requests.try_send(on).is_ok()
    }
}

pub fn start(
    handle: &LoopHandle<'static, CalloopData>,
    state: &mut Compositor,
    address: Option<String>,
) -> Result<Server> {
    let record = Record::find()?;
    let (sender, receiver) = channel::channel();
    handle
        .insert_source(receiver, |event, _, data| {
            let channel::Event::Msg((on, trouble)) = event else {
                return;
            };
            let airplane = &mut data.state.shell.airplane;
            airplane.pending = None;
            airplane.on = on;
            airplane.trouble = trouble;
            data.state.ui_dirty = true;
            data.state.redraw = true;
        })
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    let (requests, incoming) = mpsc::sync_channel(1);
    let on = record.read().is_some();
    state.shell.airplane = tarot_core::airplane::Snapshot {
        available: true,
        on,
        pending: on.then_some(true),
        trouble: None,
    };
    if on {
        // The radios came back on with the phone.
        let _ = requests.try_send(true);
    }
    std::thread::Builder::new()
        .name("tarot-airplane".into())
        .spawn(move || {
            while let Ok(wanted) = incoming.recv() {
                let trouble = change(&record, address.as_deref(), wanted)
                    .unwrap_or_else(|error| Some(format!("Not switched: {error}")));
                if sender.send((record.read().is_some(), trouble)).is_err() {
                    break;
                }
            }
        })?;
    Ok(Server { requests })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trouble_names_only_radios_that_did_not_do_as_asked() {
        let radios = Radios {
            wifi: Some(false),
            bluetooth: None,
            mobile: Some(true),
        };
        assert_eq!(radios.still_on().unwrap(), "Mobile network still on");
        let before = Before {
            wifi: true,
            bluetooth: true,
            mobile: false,
            data: true,
        };
        assert_eq!(radios.not_back(before).unwrap(), "Wi-Fi still off");
        assert_eq!(radios.not_back(Before::default()), None);
    }

    #[test]
    fn a_modem_in_low_power_is_off_and_one_without_a_power_state_goes_by_its_state() {
        let modem = |state: i32, power: Option<u32>| {
            let mut object = Object::from([("State".into(), OwnedValue::from(state))]);
            if let Some(power) = power {
                object.insert("PowerState".into(), OwnedValue::from(power));
            }
            object
        };
        assert!(modem_on(&modem(8, Some(3))));
        assert!(!modem_on(&modem(3, Some(2))));
        assert!(!modem_on(&modem(3, None)));
        assert!(modem_on(&modem(8, None)));
        assert!(!modem_on(&modem(-1, None)));
    }

    #[test]
    fn the_record_outlasts_a_restart_and_damage_still_means_on() {
        let folder = std::env::temp_dir().join(format!("tarot-airplane-{}", std::process::id()));
        let record = Record {
            path: folder.join("tarot/airplane-mode.json"),
        };
        assert_eq!(record.read(), None);
        let before = Before {
            wifi: true,
            ..Before::default()
        };
        record.write(before).unwrap();
        assert_eq!(record.read(), Some(before));
        fs::write(&record.path, "{").unwrap();
        assert!(record.read().unwrap().mobile);
        record.remove().unwrap();
        record.remove().unwrap();
        assert_eq!(record.read(), None);
        fs::remove_dir_all(folder).unwrap();
    }
}
