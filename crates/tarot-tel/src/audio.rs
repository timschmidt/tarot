//! The call's sound: speaker or earpiece, and the microphone. This is the CallAudio
//! interface that Linux phones' call services offer, on the session bus or on the
//! system bus.
use anyhow::{Context, Result};
use zbus::{
    blocking::{Connection, Proxy, proxy::Builder},
    proxy::CacheProperties,
};

const NAME: &str = "org.mobian_project.CallAudio";
const PATH: &str = "/org/mobian_project/CallAudio";

pub struct CallAudio {
    proxy: Proxy<'static>,
}

impl CallAudio {
    pub fn find() -> Option<Self> {
        let session = Connection::session().ok();
        let system = crate::modem::bus().ok();
        for bus in [session, system].into_iter().flatten() {
            // Read fresh each time: a cached state is only as good as the
            // service's change signals.
            let proxy = Builder::<Proxy<'static>>::new(&bus)
                .destination(NAME)
                .and_then(|builder| builder.path(PATH))
                .and_then(|builder| builder.interface(NAME))
                .map(|builder| builder.cache_properties(CacheProperties::No))
                .and_then(|builder| builder.build());
            let Ok(proxy) = proxy else { continue };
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
