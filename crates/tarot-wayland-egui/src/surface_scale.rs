//! Buffer sizing for one surface: the compositor's exact fractional scale when
//! it offers one, otherwise the output's whole-number scale.
use tarot_core::scale::Scale;
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{wl_registry::WlRegistry, wl_surface::WlSurface},
};
use wayland_protocols::wp::{
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        wp_fractional_scale_v1::{Event, WpFractionalScaleV1},
    },
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};

/// Implemented by a client's dispatch state, which owns one scaled surface.
pub trait ScaleHandler {
    fn surface_scale(&mut self) -> &mut SurfaceScale;
    /// The effective scale changed and the surface needs a new buffer.
    fn scale_changed(&mut self);
}

#[derive(Debug, Default)]
pub struct SurfaceScale {
    manager: Option<WpFractionalScaleManagerV1>,
    viewporter: Option<WpViewporter>,
    objects: Option<(WpFractionalScaleV1, WpViewport)>,
    preferred: Option<Scale>,
    integer: Scale,
}

impl SurfaceScale {
    /// Binds this global if it is one of the two used here.
    pub fn bind<D>(
        &mut self,
        registry: &WlRegistry,
        name: u32,
        interface: &str,
        queue: &QueueHandle<D>,
    ) where
        D: Dispatch<WpFractionalScaleManagerV1, ()> + Dispatch<WpViewporter, ()> + 'static,
    {
        match interface {
            "wp_fractional_scale_manager_v1" => {
                self.manager = Some(registry.bind(name, 1, queue, ()));
            }
            "wp_viewporter" => self.viewporter = Some(registry.bind(name, 1, queue, ())),
            _ => {}
        }
    }

    /// Call after creating the surface and before its first commit.
    pub fn attach<D>(&mut self, surface: &WlSurface, queue: &QueueHandle<D>)
    where
        D: Dispatch<WpFractionalScaleV1, ()> + Dispatch<WpViewport, ()> + 'static,
    {
        self.detach();
        if let (Some(manager), Some(viewporter)) = (&self.manager, &self.viewporter) {
            self.objects = Some((
                manager.get_fractional_scale(surface, queue, ()),
                viewporter.get_viewport(surface, queue, ()),
            ));
        }
    }

    /// Call before destroying the surface.
    pub fn detach(&mut self) {
        if let Some((fractional, viewport)) = self.objects.take() {
            fractional.destroy();
            viewport.destroy();
        }
        self.preferred = None;
    }

    /// Records `wl_output.scale`; reports whether the effective scale changed.
    pub fn output_scale(&mut self, factor: i32) -> bool {
        let previous = self.scale();
        self.integer = Scale::from_integer(factor.clamp(1, 4) as u32).unwrap_or_default();
        self.scale() != previous
    }

    pub fn scale(&self) -> Scale {
        self.preferred.unwrap_or(self.integer)
    }

    /// Sets the surface's pending scale state; returns the buffer size to draw.
    pub fn apply(&self, surface: &WlSurface, width: u32, height: u32) -> (u32, u32) {
        let scale = self.scale();
        if let (Some(_), Some((_, viewport))) = (self.preferred, &self.objects) {
            surface.set_buffer_scale(1);
            viewport.set_destination(width as i32, height as i32);
        } else {
            surface.set_buffer_scale(scale.integer_ceil() as i32);
        }
        (scale.buffer(width), scale.buffer(height))
    }
}

impl<D> Dispatch<WpFractionalScaleV1, (), D> for SurfaceScale
where
    D: Dispatch<WpFractionalScaleV1, ()> + ScaleHandler,
{
    fn event(
        state: &mut D,
        object: &WpFractionalScaleV1,
        event: Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        let Event::PreferredScale { scale } = event else {
            return;
        };
        let current = state.surface_scale();
        // A replaced surface's late event must not resize its successor.
        if current.objects.as_ref().map(|(own, _)| own) != Some(object) {
            return;
        }
        let previous = current.scale();
        current.preferred = Scale::from_120ths(scale);
        if current.scale() != previous {
            state.scale_changed();
        }
    }
}

macro_rules! no_events {
    ($($interface:ty),+) => {$(
        impl<D: Dispatch<$interface, ()>> Dispatch<$interface, (), D> for SurfaceScale {
            fn event(
                _: &mut D,
                _: &$interface,
                _: <$interface as wayland_client::Proxy>::Event,
                _: &(),
                _: &Connection,
                _: &QueueHandle<D>,
            ) {
            }
        }
    )+};
}
no_events!(WpFractionalScaleManagerV1, WpViewporter, WpViewport);

/// Routes the scaling protocols' events from a client's queue to [`SurfaceScale`].
#[macro_export]
macro_rules! delegate_surface_scale {
    ($state:ty) => {
        $crate::wayland_client::delegate_dispatch!($state: [
            $crate::protocols::WpFractionalScaleManagerV1: ()
        ] => $crate::surface_scale::SurfaceScale);
        $crate::wayland_client::delegate_dispatch!($state: [
            $crate::protocols::WpFractionalScaleV1: ()
        ] => $crate::surface_scale::SurfaceScale);
        $crate::wayland_client::delegate_dispatch!($state: [
            $crate::protocols::WpViewporter: ()
        ] => $crate::surface_scale::SurfaceScale);
        $crate::wayland_client::delegate_dispatch!($state: [
            $crate::protocols::WpViewport: ()
        ] => $crate::surface_scale::SurfaceScale);
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_output_scale_applies_until_a_fractional_one_is_preferred() {
        let mut scale = SurfaceScale::default();
        assert_eq!(scale.scale(), Scale::ONE);
        assert!(scale.output_scale(2));
        assert!(!scale.output_scale(2));
        assert_eq!(scale.scale().buffer(320), 640);
        scale.preferred = Scale::from_120ths(180);
        assert!(!scale.output_scale(3), "the exact scale keeps priority");
        assert_eq!(scale.scale().buffer(570), 855);
        scale.detach();
        assert_eq!(scale.scale(), Scale::from_integer(3).unwrap());
        assert!(scale.output_scale(-7));
        assert_eq!(scale.scale(), Scale::ONE);
    }
}
