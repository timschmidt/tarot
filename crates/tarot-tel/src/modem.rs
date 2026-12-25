//! The phone's modem, through ModemManager's D-Bus interface: the standard one,
//! which the PinePhone Pro's ModemManager and the Jelly Star's own service share.
use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use zbus::{
    blocking::{Connection, MessageIterator, Proxy, fdo::ObjectManagerProxy, proxy::Builder},
    proxy::CacheProperties,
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
const SIM: &str = "org.freedesktop.ModemManager1.Sim";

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

/// What a locked SIM card asks for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Lock {
    Pin,
    /// The PIN was wrong too often; the card's own unlocking code sets a new one.
    Puk,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub present: bool,
    /// What the SIM card asks for, and how many tries are left when the modem says.
    pub lock: Option<(Lock, Option<u32>)>,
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
    /// A delivery report rather than a text.
    pub report: bool,
    pub state: u32,
}

// MMModemLock
const SIM_PIN: u32 = 2;
const SIM_PUK: u32 = 4;

/// Whether a code can be a SIM card's: 4 to 8 digits for a PIN, 8 for a PUK. A code
/// of another shape would only use up a try.
pub fn sim_code(code: &str, lock: Lock) -> bool {
    let long_enough = match lock {
        Lock::Pin => (4..=8).contains(&code.len()),
        Lock::Puk => code.len() == 8,
    };
    long_enough && code.bytes().all(|digit| digit.is_ascii_digit())
}

/// What an SMS is, from ModemManager's PDU type and state. Delivery reports come
/// as messages of their own; they are not something a person wrote.
fn sms_kind(pdu: Option<u32>, state: u32) -> (bool, bool) {
    match pdu {
        Some(1 | 32) => (true, false),
        Some(2 | 33) => (false, false),
        Some(3 | 35..=37) => (false, true),
        _ => (state == SMS_RECEIVED, false),
    }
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

/// An error in words for a person: what the service said, without the names of its
/// interfaces.
pub fn in_words(error: &anyhow::Error) -> String {
    let parts: Vec<String> = error
        .chain()
        .map(|cause| match cause.downcast_ref::<zbus::Error>() {
            Some(zbus::Error::MethodError(_, Some(said), _)) if !said.is_empty() => said.clone(),
            Some(zbus::Error::MethodError(name, _, _)) => {
                name.rsplit('.').next().unwrap_or_default().to_owned()
            }
            _ => cause.to_string(),
        })
        .collect();
    parts.join(": ")
}

/// What `Modem::listen` tells.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum News {
    /// A call, a text or the modem itself is not as it was.
    Changed,
    /// The bus is gone; nothing more will come.
    Closed,
}

/// Whether a signal that `listen` asked for is a reason to look: the modem's own
/// properties include its signal strength.
fn worth_a_look(message: &zbus::Message) -> bool {
    let header = message.header();
    match header.member().map(|member| member.as_str()) {
        Some("PropertiesChanged") => {}
        // The bus greets each connection with its name.
        Some("NameAcquired") => return false,
        _ => return true,
    }
    let body = message.body();
    let Ok((_, changed, gone)) = body.deserialize::<(&str, HashMap<&str, Value>, Vec<&str>)>()
    else {
        return false;
    };
    const TELLING: [&str; 5] = [
        "State",
        "StateFailedReason",
        "UnlockRequired",
        "Number",
        "OperatorName",
    ];
    changed
        .keys()
        .chain(gone.iter())
        .any(|name| TELLING.contains(name))
}

type Objects =
    HashMap<OwnedObjectPath, HashMap<zbus::names::OwnedInterfaceName, HashMap<String, OwnedValue>>>;

impl Modem {
    pub fn connect() -> Result<Self> {
        Ok(Self { bus: bus()? })
    }

    /// Hear of changes for as long as `tell` says true. One bus connection serves
    /// this for as long as it lives, also while the modem's service is away.
    pub fn listen(&self, tell: impl Fn(News) -> bool + Send + 'static) -> Result<()> {
        // The bus sorts out what is asked for here, so that nobody wakes for the rest:
        // a modem tells its signal strength every few seconds, and some repeat lists
        // that did not change.
        let mut rules = vec![format!(
            "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{SERVICE}'"
        )];
        for interface in [
            "org.freedesktop.DBus.ObjectManager",
            MODEM,
            VOICE,
            MESSAGING,
            CALL,
            SMS,
        ] {
            rules.push(format!(
                "type='signal',sender='{SERVICE}',interface='{interface}'"
            ));
        }
        for interface in [MODEM, NETWORK, CALL, SMS] {
            rules.push(format!(
                "type='signal',sender='{SERVICE}',member='PropertiesChanged',arg0='{interface}'"
            ));
        }
        let messages = MessageIterator::from(&self.bus);
        for rule in &rules {
            self.bus.call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "AddMatch",
                &(rule.as_str(),),
            )?;
        }
        std::thread::spawn(move || {
            for message in messages {
                let Ok(message) = message else { break };
                // Answers to this connection's own questions come by here too.
                let signal = message.message_type() == zbus::message::Type::Signal;
                if signal && worth_a_look(&message) && !tell(News::Changed) {
                    return;
                }
            }
            tell(News::Closed);
        });
        Ok(())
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
            (2, _, SIM_PIN) => Some("The SIM card is locked with a PIN".to_owned()),
            (2, _, SIM_PUK) => Some("The SIM card needs its PUK".to_owned()),
            (2, _, _) => Some("The SIM card is locked".to_owned()),
            (3 | 4, _, _) => Some("The modem is switched off".to_owned()),
            (0..=7, _, _) => Some("Searching for a network…".to_owned()),
            _ => None,
        };
        let tries: HashMap<u32, u32> = get(modem, "UnlockRetries").unwrap_or_default();
        let lock = match (state, lock) {
            (2, SIM_PIN) => Some((Lock::Pin, tries.get(&SIM_PIN).copied())),
            (2, SIM_PUK) => Some((Lock::Puk, tries.get(&SIM_PUK).copied())),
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
            lock,
            trouble,
            operator,
            signal: quality.map_or(0, |quality| quality.0),
            own_number: numbers.into_iter().find(|number| !number.is_empty()),
            voice: interfaces.contains_key(VOICE),
            messaging: interfaces.contains_key(MESSAGING),
        }
    }

    fn proxy(&self, path: &str, interface: &'static str) -> Result<Proxy<'static>> {
        // Each is used once; a cache would subscribe and read everything for that.
        Ok(Builder::new(&self.bus)
            .destination(SERVICE)?
            .path(path.to_owned())?
            .interface(interface)?
            .cache_properties(CacheProperties::No)
            .build()?)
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
        let number = crate::dialable(number).context("This is not a phone number")?;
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
        let (received, report) = sms_kind(sms.get_property("PduType").ok(), state);
        Ok(Sms {
            path: path.to_owned(),
            number: sms.get_property("Number")?,
            text: sms.get_property("Text")?,
            timestamp: sms.get_property("Timestamp").unwrap_or_default(),
            received,
            report,
            state,
        })
    }

    /// The SIM card of the first modem.
    fn sim(&self) -> Result<Proxy<'static>> {
        let (_, interfaces) = self.first()?.context("There is no modem")?;
        let path: OwnedObjectPath =
            get(&interfaces[MODEM], "Sim").context("There is no SIM card")?;
        if path.as_str() == "/" {
            bail!("There is no SIM card");
        }
        self.proxy(path.as_str(), SIM)
    }

    /// Unlock the SIM card with its PIN.
    pub fn send_pin(&self, pin: &str) -> Result<()> {
        if !sim_code(pin, Lock::Pin) {
            bail!("A PIN has 4 to 8 digits");
        }
        // The service's own error may repeat what it was given; say our own.
        self.sim()?
            .call::<_, _, ()>("SendPin", &(pin,))
            .ok()
            .context("The PIN was not accepted")
    }

    /// Unlock the SIM card with its PUK, and give it a new PIN.
    pub fn send_puk(&self, puk: &str, pin: &str) -> Result<()> {
        if !sim_code(puk, Lock::Puk) {
            bail!("A PUK has 8 digits");
        }
        if !sim_code(pin, Lock::Pin) {
            bail!("A PIN has 4 to 8 digits");
        }
        self.sim()?
            .call::<_, _, ()>("SendPuk", &(puk, pin))
            .ok()
            .context("The PUK was not accepted")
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
        let number = crate::dialable(number).context("This is not a phone number")?;
        let messaging = self.proxy(&self.path()?, MESSAGING)?;
        let wish = HashMap::from([
            ("number", Value::from(number.as_str())),
            ("text", Value::from(text)),
        ]);
        let sms: OwnedObjectPath = messaging.call("Create", &(wish,))?;
        let sent: Result<(), zbus::Error> = self.proxy(sms.as_str(), SMS)?.call("Send", &());
        let _ = self.delete_sms(sms.as_str());
        sent.context("The message was not sent")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivery_reports_are_not_texts() {
        assert_eq!(sms_kind(Some(1), SMS_RECEIVED), (true, false));
        assert_eq!(sms_kind(Some(2), SMS_SENT), (false, false));
        assert_eq!(sms_kind(Some(3), SMS_RECEIVED), (false, true));
        // Services that do not say what it is: the state decides.
        assert_eq!(sms_kind(None, SMS_RECEIVED), (true, false));
        assert_eq!(sms_kind(Some(0), SMS_SENT), (false, false));
    }

    #[test]
    fn codes_that_cannot_be_right_use_up_no_try() {
        assert!(sim_code("1234", Lock::Pin) && sim_code("12345678", Lock::Pin));
        for bad in ["", "123", "123456789", "12a4", "١٢٣٤"] {
            assert!(!sim_code(bad, Lock::Pin), "{bad}");
        }
        assert!(sim_code("12345678", Lock::Puk) && !sim_code("1234", Lock::Puk));
    }
}
