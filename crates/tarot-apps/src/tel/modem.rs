//! The phone's modem, through ModemManager's D-Bus interface: the standard one,
//! which the PinePhone Pro's ModemManager and the Jelly Star's own service share.
use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use zbus::{
    blocking::{Connection, Proxy, fdo::ObjectManagerProxy},
    zvariant::{OwnedObjectPath, OwnedValue, Value},
};

pub const SERVICE: &str = "org.freedesktop.ModemManager1";
const ROOT: &str = "/org/freedesktop/ModemManager1";
const MODEM: &str = "org.freedesktop.ModemManager1.Modem";
const NETWORK: &str = "org.freedesktop.ModemManager1.Modem.Modem3gpp";
const VOICE: &str = "org.freedesktop.ModemManager1.Modem.Voice";
const MESSAGING: &str = "org.freedesktop.ModemManager1.Modem.Messaging";
const CALL: &str = "org.freedesktop.ModemManager1.Call";
const SMS: &str = "org.freedesktop.ModemManager1.Sms";

/// The system bus, or the session bus when tests stand in for the modem.
pub fn bus() -> Result<Connection> {
    Ok(match std::env::var("TAROT_MODEM_BUS").as_deref() {
        Ok("session") => Connection::session()?,
        _ => Connection::system()?,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CallState {
    Dialing,
    RingingOut,
    RingingIn,
    Active,
    Held,
    Waiting,
    Ended,
}

impl CallState {
    fn from(value: i32) -> Self {
        match value {
            1 => Self::Dialing,
            2 => Self::RingingOut,
            3 => Self::RingingIn,
            4 => Self::Active,
            5 => Self::Held,
            6 => Self::Waiting,
            _ => Self::Ended,
        }
    }

    pub fn ringing(self) -> bool {
        matches!(self, Self::RingingIn | Self::Waiting)
    }

    pub fn live(self) -> bool {
        !matches!(self, Self::Ended)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub path: String,
    pub number: String,
    pub incoming: bool,
    pub state: CallState,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub present: bool,
    /// Why it cannot be used, in words.
    pub trouble: Option<String>,
    pub operator: String,
    /// Percent.
    pub signal: u32,
    pub own_number: Option<String>,
    pub voice: bool,
    pub messaging: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sms {
    pub path: String,
    pub number: String,
    pub text: String,
    /// As the network says; RFC 3339 when there is one.
    pub timestamp: String,
    pub received: bool,
    pub state: u32,
}

pub const SMS_RECEIVED: u32 = 3;
pub const SMS_SENT: u32 = 5;

fn get<T: TryFrom<OwnedValue>>(properties: &HashMap<String, OwnedValue>, key: &str) -> Option<T> {
    properties
        .get(key)
        .and_then(|value| T::try_from(value.clone()).ok())
}

pub struct Modem {
    bus: Connection,
}

type Objects =
    HashMap<OwnedObjectPath, HashMap<zbus::names::OwnedInterfaceName, HashMap<String, OwnedValue>>>;

impl Modem {
    pub fn connect() -> Result<Self> {
        Ok(Self { bus: bus()? })
    }

    pub fn bus(&self) -> &Connection {
        &self.bus
    }

    fn objects(&self) -> Result<Objects> {
        let manager = ObjectManagerProxy::builder(&self.bus)
            .destination(SERVICE)?
            .path(ROOT)?
            .build()?;
        Ok(manager.get_managed_objects()?)
    }

    /// The first modem, with the interfaces it has.
    fn first(&self) -> Result<Option<(String, HashMap<String, HashMap<String, OwnedValue>>)>> {
        let mut modems: Vec<_> = self
            .objects()?
            .into_iter()
            .filter(|(_, interfaces)| interfaces.keys().any(|name| name.as_str() == MODEM))
            .map(|(path, interfaces)| {
                let interfaces = interfaces
                    .into_iter()
                    .map(|(name, values)| (name.to_string(), values));
                (path.to_string(), interfaces.collect())
            })
            .collect();
        modems.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(modems.into_iter().next())
    }

    fn path(&self) -> Result<String> {
        Ok(self.first()?.context("There is no modem")?.0)
    }

    pub fn status(&self) -> Status {
        let found = match self.first() {
            Ok(Some(found)) => found,
            Ok(None) => {
                return Status {
                    trouble: Some("There is no modem".into()),
                    ..Status::default()
                };
            }
            Err(error) => {
                let error = format!("{error:#}");
                let trouble =
                    if error.contains("ServiceUnknown") || error.contains("NameHasNoOwner") {
                        "The phone service is not running".into()
                    } else {
                        error
                    };
                return Status {
                    trouble: Some(trouble),
                    ..Status::default()
                };
            }
        };
        let (_, interfaces) = found;
        let modem = &interfaces[MODEM];
        let state: i32 = get(modem, "State").unwrap_or(0);
        let failed: u32 = get(modem, "StateFailedReason").unwrap_or(0);
        let lock: u32 = get(modem, "UnlockRequired").unwrap_or(0);
        let trouble = match (state, failed, lock) {
            (-1, 2, _) => Some("There is no SIM card".to_owned()),
            (-1, 3, _) => Some("The SIM card does not work".to_owned()),
            (-1, _, _) => Some("The modem does not work".to_owned()),
            (2, _, 2) => Some("The SIM card is locked with a PIN".to_owned()),
            (2, _, _) => Some("The SIM card is locked".to_owned()),
            (3 | 4, _, _) => Some("The modem is switched off".to_owned()),
            (0..=7, _, _) => Some("Searching for a network…".to_owned()),
            _ => None,
        };
        let quality: Option<(u32, bool)> = modem
            .get("SignalQuality")
            .and_then(|value| <(u32, bool)>::try_from(value.clone()).ok());
        let numbers: Vec<String> = get(modem, "OwnNumbers").unwrap_or_default();
        let operator = interfaces
            .get(NETWORK)
            .and_then(|network| get::<String>(network, "OperatorName"))
            .unwrap_or_default();
        Status {
            present: true,
            trouble,
            operator,
            signal: quality.map_or(0, |quality| quality.0),
            own_number: numbers.into_iter().find(|number| !number.is_empty()),
            voice: interfaces.contains_key(VOICE),
            messaging: interfaces.contains_key(MESSAGING),
        }
    }

    fn proxy(&self, path: &str, interface: &'static str) -> Result<Proxy<'static>> {
        Ok(Proxy::new(&self.bus, SERVICE, path.to_owned(), interface)?)
    }

    pub fn call(&self, path: &str) -> Result<Call> {
        let call = self.proxy(path, CALL)?;
        Ok(Call {
            path: path.to_owned(),
            number: call.get_property("Number")?,
            incoming: call.get_property::<i32>("Direction")? == 1,
            state: CallState::from(call.get_property("State")?),
        })
    }

    pub fn calls(&self) -> Result<Vec<Call>> {
        let voice = self.proxy(&self.path()?, VOICE)?;
        let paths: Vec<OwnedObjectPath> = voice.call("ListCalls", &())?;
        Ok(paths
            .iter()
            .filter_map(|path| self.call(path.as_str()).ok())
            .collect())
    }

    /// Start a call. Its number must be one a person could dial.
    pub fn dial(&self, number: &str) -> Result<Call> {
        let number = super::dialable(number).context("This is not a phone number")?;
        let voice = self.proxy(&self.path()?, VOICE)?;
        let call: OwnedObjectPath = voice.call(
            "CreateCall",
            &(HashMap::from([("number", Value::from(number.as_str()))]),),
        )?;
        self.proxy(call.as_str(), CALL)?
            .call::<_, _, ()>("Start", &())?;
        self.call(call.as_str())
    }

    pub fn answer(&self, call: &str) -> Result<()> {
        Ok(self.proxy(call, CALL)?.call("Accept", &())?)
    }

    pub fn hang_up(&self, call: &str) -> Result<()> {
        Ok(self.proxy(call, CALL)?.call("Hangup", &())?)
    }

    pub fn tones(&self, call: &str, digits: &str) -> Result<()> {
        if !digits
            .chars()
            .all(|digit| digit.is_ascii_digit() || "*#ABCD".contains(digit))
        {
            bail!("Only digits, * and # can be sent");
        }
        Ok(self.proxy(call, CALL)?.call("SendDtmf", &(digits,))?)
    }

    /// Forget a finished call, as ModemManager wants.
    pub fn forget(&self, call: &str) -> Result<()> {
        let voice = self.proxy(&self.path()?, VOICE)?;
        Ok(voice.call(
            "DeleteCall",
            &(OwnedObjectPath::try_from(call.to_owned())?,),
        )?)
    }

    pub fn sms(&self, path: &str) -> Result<Sms> {
        let sms = self.proxy(path, SMS)?;
        let state: u32 = sms.get_property("State")?;
        Ok(Sms {
            path: path.to_owned(),
            number: sms.get_property("Number")?,
            text: sms.get_property("Text")?,
            timestamp: sms.get_property("Timestamp").unwrap_or_default(),
            received: state == SMS_RECEIVED
                || sms
                    .get_property::<u32>("PduType")
                    .is_ok_and(|kind| kind == 1),
            state,
        })
    }

    pub fn messages(&self) -> Result<Vec<String>> {
        let messaging = self.proxy(&self.path()?, MESSAGING)?;
        let paths: Vec<OwnedObjectPath> = messaging.call("List", &())?;
        Ok(paths.into_iter().map(|path| path.to_string()).collect())
    }

    pub fn delete_sms(&self, path: &str) -> Result<()> {
        let messaging = self.proxy(&self.path()?, MESSAGING)?;
        Ok(messaging.call("Delete", &(OwnedObjectPath::try_from(path.to_owned())?,))?)
    }

    /// Send a text, and say when it has gone.
    pub fn send_sms(&self, number: &str, text: &str) -> Result<()> {
        let number = super::dialable(number).context("This is not a phone number")?;
        let messaging = self.proxy(&self.path()?, MESSAGING)?;
        let wish = HashMap::from([
            ("number", Value::from(number.as_str())),
            ("text", Value::from(text)),
        ]);
        let sms: OwnedObjectPath = messaging.call("Create", &(wish,))?;
        let sent: Result<(), zbus::Error> = self.proxy(sms.as_str(), SMS)?.call("Send", &());
        let _ = self.delete_sms(sms.as_str());
        Ok(sent.context("The message was not sent")?)
    }
}
