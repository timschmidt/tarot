//! The call's sound: speaker or earpiece, and the microphone. This is the CallAudio
//! interface that Linux phones' call services offer, on the session bus or on the
//! system bus.
use anyhow::{Context, Result};
use zbus::blocking::{Connection, Proxy};

const NAME: &str = "org.mobian_project.CallAudio";
const PATH: &str = "/org/mobian_project/CallAudio";

pub struct CallAudio {
    proxy: Proxy<'static>,
}

impl CallAudio {
    pub fn find() -> Option<Self> {
        let session = Connection::session().ok();
        let system = super::modem::bus().ok();
        for bus in [session, system].into_iter().flatten() {
            let Ok(proxy) = Proxy::new(&bus, NAME, PATH, NAME) else {
                continue;
            };
            if proxy.get_property::<u32>("SpeakerState").is_ok() {
                return Some(Self { proxy });
            }
        }
        None
    }

    /// The speaker, rather than the earpiece.
    pub fn speaker(&self) -> bool {
        self.proxy
            .get_property::<u32>("SpeakerState")
            .is_ok_and(|state| state == 1)
    }

    pub fn muted(&self) -> bool {
        self.proxy
            .get_property::<u32>("MicState")
            .is_ok_and(|state| state == 1)
    }

    pub fn set_speaker(&self, on: bool) -> Result<()> {
        let done: bool = self.proxy.call("EnableSpeaker", &(on,))?;
        done.then_some(())
            .context("The speaker could not be switched")
    }

    pub fn set_muted(&self, muted: bool) -> Result<()> {
        let done: bool = self.proxy.call("MuteMic", &(muted,))?;
        done.then_some(())
            .context("The microphone could not be switched")
    }
}
