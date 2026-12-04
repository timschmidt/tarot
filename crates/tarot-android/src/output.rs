//! The phone's scale, as its compositor reports it.
use anyhow::{Context, Result, ensure};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_output, wl_registry},
};
use wayland_protocols::xdg::xdg_output::zv1::client::{
    zxdg_output_manager_v1::ZxdgOutputManagerV1, zxdg_output_v1,
};

#[derive(Default)]
struct Output {
    /// Pixels, whichever way the phone is held.
    mode: (i32, i32),
    /// The compositor's units, as the phone is held now.
    logical: (i32, i32),
}

impl Output {
    /// Android's units are 1/160 inch on a screen of this density. Making them the
    /// compositor's units gives Android apps the same scale as all others. The
    /// shorter sides are compared, because only one of the sizes turns.
    fn density(&self) -> Result<u32> {
        let (pixels, units) = (
            self.mode.0.min(self.mode.1),
            self.logical.0.min(self.logical.1),
        );
        ensure!(pixels > 0 && units > 0, "the screen has no size");
        let density = (160.0 * f64::from(pixels) / f64::from(units)).round() as u32;
        // What Android accepts.
        Ok(density.clamp(72, 1000))
    }
}

/// The pixel density that Android should assume, in dots per inch.
pub fn density() -> Result<u32> {
    let connection = Connection::connect_to_env().context("no Wayland session")?;
    let (globals, mut queue) = registry_queue_init::<Output>(&connection)?;
    let handle = queue.handle();
    let output: wl_output::WlOutput = globals.bind(&handle, 1..=3, ())?;
    let manager: ZxdgOutputManagerV1 = globals.bind(&handle, 1..=3, ())?;
    manager.get_xdg_output(&output, &handle, ());
    let mut state = Output::default();
    queue.roundtrip(&mut state)?;
    state.density()
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Output {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_output::WlOutput, ()> for Output {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_output::Event::Mode { width, height, .. } = event {
            state.mode = (width, height);
        }
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, ()> for Output {
    fn event(
        state: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_output_v1::Event::LogicalSize { width, height } = event {
            state.logical = (width, height);
        }
    }
}

delegate_noop!(Output: ZxdgOutputManagerV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn androids_units_are_the_compositors_units() {
        for (mode, logical, expected) in [
            ((480, 854), (320, 569), 240),
            ((480, 854), (569, 320), 240),
            ((720, 1440), (360, 720), 320),
            ((720, 1440), (720, 1440), 160),
        ] {
            assert_eq!(Output { mode, logical }.density().unwrap(), expected);
        }
        assert!(Output::default().density().is_err());
    }
}
