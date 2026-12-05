//! fprintd's D-Bus interface, which phones with a fingerprint reader offer: fprintd
//! itself, or a port's service in its place. A claim belongs to the connection that
//! made it, so each operation has a connection of its own.
use anyhow::{Context, Result};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::Relaxed},
};
use zbus::blocking::{Connection, MessageIterator, Proxy};

const NAME: &str = "net.reactivated.Fprint";
const DEVICE: &str = "net.reactivated.Fprint.Device";

/// Fingers as fprintd names them, with how they are shown.
pub const FINGERS: [(&str, &str); 10] = [
    ("right-thumb", "Right thumb"),
    ("right-index-finger", "Right index finger"),
    ("right-middle-finger", "Right middle finger"),
    ("right-ring-finger", "Right ring finger"),
    ("right-little-finger", "Right little finger"),
    ("left-thumb", "Left thumb"),
    ("left-index-finger", "Left index finger"),
    ("left-middle-finger", "Left middle finger"),
    ("left-ring-finger", "Left ring finger"),
    ("left-little-finger", "Left little finger"),
];

pub fn shown(finger: &str) -> &str {
    FINGERS
        .iter()
        .find(|(name, _)| *name == finger)
        .map_or(finger, |(_, shown)| shown)
}

/// fprintd's errors, said plainly.
fn plain(error: zbus::Error) -> anyhow::Error {
    let text = match &error {
        zbus::Error::MethodError(name, message, _) => match name.as_str().rsplit('.').next() {
            Some("PermissionDenied") => "This account may not change fingerprints".into(),
            Some("AlreadyInUse") => "The reader is busy".into(),
            Some("NoEnrolledPrints") => "No fingerprints are kept".into(),
            Some("ServiceUnknown") => "This phone has no fingerprint reader".into(),
            _ => message.clone().unwrap_or_else(|| name.to_string()),
        },
        _ => error.to_string(),
    };
    anyhow::anyhow!(text)
}

fn device(bus: &Connection) -> Result<Proxy<'static>> {
    let manager = Proxy::new(
        bus,
        NAME,
        "/net/reactivated/Fprint/Manager",
        "net.reactivated.Fprint.Manager",
    )?;
    let path: zbus::zvariant::OwnedObjectPath =
        manager.call("GetDefaultDevice", &()).map_err(plain)?;
    Ok(Proxy::new_owned(bus.clone(), NAME, path, DEVICE)?)
}

/// The kept fingers, in fprintd's names; none when there is no reader.
pub fn list() -> Result<Vec<String>> {
    let bus = Connection::system()?;
    let device = device(&bus)?;
    match device.call::<_, _, Vec<String>>("ListEnrolledFingers", &("",)) {
        Ok(fingers) => Ok(fingers),
        Err(zbus::Error::MethodError(name, ..)) if name.as_str().ends_with("NoEnrolledPrints") => {
            Ok(Vec::new())
        }
        Err(error) => Err(plain(error)),
    }
}

/// Claim the reader, do this, and let it go again.
fn claimed<T>(work: impl FnOnce(&Connection, &Proxy) -> Result<T>) -> Result<T> {
    let bus = Connection::system()?;
    let device = device(&bus)?;
    device.call::<_, _, ()>("Claim", &("",)).map_err(plain)?;
    let result = work(&bus, &device);
    let _ = device.call::<_, _, ()>("Release", &());
    result
}

pub fn delete(finger: &str) -> Result<()> {
    claimed(|_, device| {
        device
            .call::<_, _, ()>("DeleteEnrolledFinger", &(finger,))
            .map_err(plain)
    })
}

/// What an enrollment or check says as it goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// A touch was taken: this many of how many.
    Progress(u32, Option<u32>),
    /// The touch was not good enough; the words say why.
    Again(&'static str),
    Done(Result<(), String>),
}

fn again(result: &str) -> Option<&'static str> {
    Some(
        match result.rsplit_once('-').map_or(result, |(_, last)| last) {
            "scan" => "Touch the reader again",
            "short" => "Touch for a little longer",
            "centered" => "Place your finger in the middle",
            "retry" => "Lift your finger and touch again",
            _ => return None,
        },
    )
}

/// Enroll a finger, telling each step; stops early when `stop` is set.
pub fn enroll(finger: &str, stop: Arc<AtomicBool>, tell: impl Fn(Step)) -> Result<()> {
    claimed(|bus, device| {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(DEVICE)?
            .member("EnrollStatus")?
            .build();
        let signals = MessageIterator::for_match_rule(rule, bus, Some(32))?;
        let stages = device
            .get_property::<i32>("num-enroll-stages")
            .ok()
            .filter(|stages| *stages > 0);
        device
            .call::<_, _, ()>("EnrollStart", &(finger,))
            .map_err(plain)?;
        let mut passed = 0;
        tell(Step::Progress(0, stages.map(|stages| stages as u32)));
        // The signals are read on this thread; a stop is noticed between them.
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for message in signals.flatten() {
                if let Ok((result, done)) = message.body().deserialize::<(String, bool)>()
                    && sender.send((result, done)).is_err()
                {
                    break;
                }
            }
        });
        loop {
            if stop.load(Relaxed) {
                let _ = device.call::<_, _, ()>("EnrollStop", &());
                return Ok(());
            }
            let Ok((result, done)) = receiver.recv_timeout(std::time::Duration::from_millis(200))
            else {
                continue;
            };
            match result.as_str() {
                "enroll-completed" => {
                    tell(Step::Done(Ok(())));
                    return Ok(());
                }
                "enroll-stage-passed" => {
                    passed += 1;
                    let stages = device
                        .get_property::<i32>("num-enroll-stages")
                        .ok()
                        .filter(|stages| *stages > 0);
                    tell(Step::Progress(passed, stages.map(|stages| stages as u32)));
                }
                other if !done => tell(Step::Again(
                    again(other).unwrap_or("Touch the reader again"),
                )),
                other => {
                    let words = match other {
                        "enroll-data-full" => "The reader has no room for another fingerprint",
                        "enroll-failed" => "That took too long; try again",
                        "enroll-duplicate" => "That finger is kept already",
                        _ => "The reader stopped",
                    };
                    tell(Step::Done(Err(words.into())));
                    return Ok(());
                }
            }
        }
    })
}

/// Touch to check: true for a kept finger.
pub fn check(stop: Arc<AtomicBool>) -> Result<Option<bool>> {
    claimed(|bus, device| {
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(DEVICE)?
            .member("VerifyStatus")?
            .build();
        let signals = MessageIterator::for_match_rule(rule, bus, Some(16))?;
        device
            .call::<_, _, ()>("VerifyStart", &("any",))
            .map_err(plain)?;
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for message in signals.flatten() {
                if let Ok((result, done)) = message.body().deserialize::<(String, bool)>()
                    && sender.send((result, done)).is_err()
                {
                    break;
                }
            }
        });
        loop {
            if stop.load(Relaxed) {
                let _ = device.call::<_, _, ()>("VerifyStop", &());
                return Ok(None);
            }
            let Ok((result, done)) = receiver.recv_timeout(std::time::Duration::from_millis(200))
            else {
                continue;
            };
            if done {
                return match result.as_str() {
                    "verify-match" => Ok(Some(true)),
                    "verify-no-match" => Ok(Some(false)),
                    _ => Err(anyhow::anyhow!("The reader stopped")).context("Not checked"),
                };
            }
        }
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn retries_are_said_plainly() {
        assert_eq!(
            super::again("enroll-retry-scan"),
            Some("Touch the reader again")
        );
        assert_eq!(
            super::again("verify-swipe-too-short"),
            Some("Touch for a little longer")
        );
        assert_eq!(super::shown("left-thumb"), "Left thumb");
    }
}
