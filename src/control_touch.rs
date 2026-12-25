//! Fingers for the development control socket. Private test displays have no touchscreen, and
//! drags, gestures and keyboards behave differently under a mouse. These events take the
//! same path as a real touchscreen's.
use crate::Compositor;
use smithay::backend::input::{
    AbsolutePositionEvent, Device, DeviceCapability, Event, InputBackend, InputEvent,
    TouchCancelEvent, TouchDownEvent, TouchEvent, TouchMotionEvent, TouchSlot, TouchUpEvent,
    UnusedEvent,
};

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Down,
    Motion,
    Up,
    Cancel,
}

struct Script;

#[derive(PartialEq, Eq, Hash)]
struct Screen;

impl Device for Screen {
    fn id(&self) -> String {
        "control".into()
    }
    fn name(&self) -> String {
        "development control".into()
    }
    fn has_capability(&self, capability: DeviceCapability) -> bool {
        capability == DeviceCapability::Touch
    }
    fn usb_id(&self) -> Option<(u32, u32)> {
        None
    }
    fn syspath(&self) -> Option<std::path::PathBuf> {
        None
    }
}

/// One finger, at a fraction of the panel's width and height.
struct Finger {
    slot: u32,
    time: u64,
    position: (f64, f64),
}

impl Event<Script> for Finger {
    fn time(&self) -> u64 {
        self.time
    }
    fn device(&self) -> Screen {
        Screen
    }
}
impl AbsolutePositionEvent<Script> for Finger {
    fn x(&self) -> f64 {
        self.position.0
    }
    fn y(&self) -> f64 {
        self.position.1
    }
    fn x_transformed(&self, width: i32) -> f64 {
        self.position.0 * f64::from(width)
    }
    fn y_transformed(&self, height: i32) -> f64 {
        self.position.1 * f64::from(height)
    }
}
impl TouchEvent<Script> for Finger {
    fn slot(&self) -> TouchSlot {
        Some(self.slot).into()
    }
}
impl TouchDownEvent<Script> for Finger {}
impl TouchMotionEvent<Script> for Finger {}
impl TouchUpEvent<Script> for Finger {}
impl TouchCancelEvent<Script> for Finger {}

impl InputBackend for Script {
    type Device = Screen;
    type KeyboardKeyEvent = UnusedEvent;
    type PointerAxisEvent = UnusedEvent;
    type PointerButtonEvent = UnusedEvent;
    type PointerMotionEvent = UnusedEvent;
    type PointerMotionAbsoluteEvent = UnusedEvent;
    type GestureSwipeBeginEvent = UnusedEvent;
    type GestureSwipeUpdateEvent = UnusedEvent;
    type GestureSwipeEndEvent = UnusedEvent;
    type GesturePinchBeginEvent = UnusedEvent;
    type GesturePinchUpdateEvent = UnusedEvent;
    type GesturePinchEndEvent = UnusedEvent;
    type GestureHoldBeginEvent = UnusedEvent;
    type GestureHoldEndEvent = UnusedEvent;
    type TouchDownEvent = Finger;
    type TouchUpEvent = Finger;
    type TouchMotionEvent = Finger;
    type TouchCancelEvent = Finger;
    type TouchFrameEvent = UnusedEvent;
    type TabletToolAxisEvent = UnusedEvent;
    type TabletToolProximityEvent = UnusedEvent;
    type TabletToolTipEvent = UnusedEvent;
    type TabletToolButtonEvent = UnusedEvent;
    type SwitchToggleEvent = UnusedEvent;
    type SpecialEvent = ();
}

impl Compositor {
    /// `x` and `y` are in the shell's units, on an upright screen.
    pub fn control_touch(&mut self, phase: Phase, slot: u32, x: f64, y: f64) {
        let (width, height) = self.output_geometry.logical_size();
        let event = Finger {
            slot,
            time: self.start_time.elapsed().as_micros() as u64,
            position: (x / width, y / height),
        };
        self.process_input_event::<Script>(match phase {
            Phase::Down => InputEvent::TouchDown { event },
            Phase::Motion => InputEvent::TouchMotion { event },
            Phase::Up => InputEvent::TouchUp { event },
            Phase::Cancel => InputEvent::TouchCancel { event },
        });
        self.redraw = true;
    }
}
