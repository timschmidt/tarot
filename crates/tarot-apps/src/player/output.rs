//! The sound server. PipeWire and PulseAudio both speak this protocol.
use super::RATE;
use anyhow::{Result, ensure};
use std::{ffi::CString, ptr, time::Duration};

pub trait Sink {
    /// Blocks until there is room, which paces the player.
    fn write(&mut self, samples: &[u8]) -> Result<()>;
    /// What has been written and not been heard.
    fn delay(&self) -> Duration;
    fn drain(&mut self);
    fn discard(&mut self);
}

pub type OpenSink = Box<dyn Fn() -> Result<Box<dyn Sink>> + Send + Sync>;

pub struct Pulse {
    stream: ptr::NonNull<libpulse_simple_sys::pa_simple>,
}

impl Pulse {
    pub fn open(app: &str) -> Result<Box<dyn Sink>> {
        Self::open_at(app, RATE)
    }

    /// Stereo, signed 16-bit, at this rate.
    pub fn open_at(app: &str, rate: u32) -> Result<Box<dyn Sink>> {
        use libpulse_sys as pulse;
        let name = CString::new(app)?;
        let stream = CString::new("Playback")?;
        let format = pulse::pa_sample_spec {
            format: pulse::PA_SAMPLE_S16LE,
            rate,
            channels: 2,
        };
        let bytes = |milliseconds: u32| rate / 1000 * 4 * milliseconds;
        let buffer = pulse::pa_buffer_attr {
            maxlength: u32::MAX,
            // Long enough to let the processor rest, short enough for a command.
            tlength: bytes(250),
            prebuf: u32::MAX,
            minreq: u32::MAX,
            fragsize: u32::MAX,
        };
        let mut error = 0;
        // SAFETY: the pointers live through the call, and null is allowed for the rest.
        let opened = unsafe {
            libpulse_simple_sys::pa_simple_new(
                ptr::null(),
                name.as_ptr(),
                pulse::PA_STREAM_PLAYBACK,
                ptr::null(),
                stream.as_ptr(),
                &format,
                ptr::null(),
                &buffer,
                &mut error,
            )
        };
        let stream = ptr::NonNull::new(opened)
            .ok_or_else(|| anyhow::anyhow!("There is no sound output (error {error})"))?;
        Ok(Box::new(Self { stream }))
    }
}

impl Sink for Pulse {
    fn write(&mut self, samples: &[u8]) -> Result<()> {
        let mut error = 0;
        // SAFETY: the stream is open and the length is that of the samples.
        let result = unsafe {
            libpulse_simple_sys::pa_simple_write(
                self.stream.as_ptr(),
                samples.as_ptr().cast(),
                samples.len(),
                &mut error,
            )
        };
        ensure!(result == 0, "The sound output stopped (error {error})");
        Ok(())
    }

    fn delay(&self) -> Duration {
        let mut error = 0;
        // SAFETY: the stream is open.
        let delay =
            unsafe { libpulse_simple_sys::pa_simple_get_latency(self.stream.as_ptr(), &mut error) };
        // After an error the value means nothing. No sensible delay is this long.
        if error == 0 && delay < 5_000_000 {
            Duration::from_micros(delay)
        } else {
            Duration::ZERO
        }
    }

    fn drain(&mut self) {
        // SAFETY: the stream is open, and the error may be ignored.
        unsafe { libpulse_simple_sys::pa_simple_drain(self.stream.as_ptr(), ptr::null_mut()) };
    }

    fn discard(&mut self) {
        // SAFETY: as above.
        unsafe { libpulse_simple_sys::pa_simple_flush(self.stream.as_ptr(), ptr::null_mut()) };
    }
}

impl Drop for Pulse {
    fn drop(&mut self) {
        // SAFETY: nothing uses the stream after this.
        unsafe { libpulse_simple_sys::pa_simple_free(self.stream.as_ptr()) };
    }
}
