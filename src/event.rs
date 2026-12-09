use crate::config::expmap_actions::ExpmapActions;
use crate::device::InputDeviceInfo;
use crate::event_handler::DISGUISED_EVENT_OFFSETTER;
use evdev::{EventType, InputEvent, KeyCode as Key};
use std::fmt::Display;
use std::rc::Rc;

// Input to EventHandler. This should only contain things that are easily testable.
#[derive(Debug, Clone)]
pub enum Event {
    // InputEvent (EventType::KEY) sent from evdev
    KeyEvent(Rc<InputDeviceInfo>, KeyEvent),
    // InputEvent (EventType::Relative) sent from evdev
    RelativeEvent(Rc<InputDeviceInfo>, RelativeEvent),
    // Any other InputEvent type sent from evdev
    OtherEvents(InputEvent),
    // Timer for nested override reached its timeout
    OverrideTimeout,
    // Ticks for operators
    Tick,
    // By pass active operators and static operators on the same level.
    //  This has the meaning, that the emitted operator has handled the event, created
    //  this synthetic event, that must not have effect on the same level.
    // This event is never emitted from EmitHandler, so it's strictly local to the level.
    ByPassLocal(Rc<InputDeviceInfo>, KeyEvent),
    // Bypass all further processing in event_handler, which means bypass: expmap, modmap and keymap.
    // ThrottleEmit in actions_dispatcher is not bypassed.
    // Bypass will not interrupt any active operators like MultiPurposeKey.
    // It will still be buffered by operators like DoubleTap, and keep its position in the stream.
    // Bypassed modifier keys will still be used in determining whether key combos match.
    // Keys declared as virtual modifiers will also be emitted with bypass=true. Normally they're never emitted.
    ByPass(KeyEvent),
    // Handled by nearest emit_handler. It lets operators easily
    // emit actions, that are ignored by others on the same level. EmitHandler
    // unpacks the actions when the action leaves the level, into fx keys.
    ExpmapActions {
        actions: ExpmapActions,
        device: Rc<InputDeviceInfo>,
        value: KeyValue,
    },
}

impl Event {
    // Convert evdev's raw InputEvent to xremap's internal Event
    pub fn new(device: Rc<InputDeviceInfo>, event: InputEvent) -> Event {
        match event.event_type() {
            EventType::KEY => Event::KeyEvent(device, KeyEvent::new_with(event.code(), event.value())),
            EventType::RELATIVE => Event::RelativeEvent(device, RelativeEvent::new_with(event.code(), event.value())),
            _ => Event::OtherEvents(event),
        }
    }

    #[allow(warnings)]
    pub fn key_release2(device: Rc<InputDeviceInfo>, code: Key) -> Event {
        Event::KeyEvent(device, KeyEvent::new(code, KeyValue::Release))
    }
    pub fn key_event2(device: Rc<InputDeviceInfo>, key_event: KeyEvent) -> Event {
        Event::KeyEvent(device, key_event)
    }

    #[cfg(test)]
    pub fn key_release(code: Key) -> Event {
        Event::KeyEvent(crate::tests::get_input_device_info(), KeyEvent::new(code, KeyValue::Release))
    }
    #[cfg(test)]
    pub fn key_press(code: Key) -> Event {
        Event::KeyEvent(crate::tests::get_input_device_info(), KeyEvent::new(code, KeyValue::Press))
    }
    #[cfg(test)]
    pub fn key_repeat(code: Key) -> Event {
        Event::KeyEvent(crate::tests::get_input_device_info(), KeyEvent::new(code, KeyValue::Repeat))
    }
    #[cfg(test)]
    pub fn relative(code: u16, value: i32) -> Event {
        Event::RelativeEvent(crate::tests::get_input_device_info(), RelativeEvent { code, value })
    }
}

#[derive(Debug, Clone)]
pub struct KeyEvent {
    pub key: Key,
    pub value: KeyValue,
}

impl KeyEvent {
    pub fn new(key: Key, value: KeyValue) -> KeyEvent {
        KeyEvent { key, value }
    }

    // From raw data, so private to reduce usage.
    fn new_with(code: u16, value: i32) -> KeyEvent {
        KeyEvent {
            key: Key::new(code),
            value: KeyValue::new(value),
        }
    }

    pub fn to_event(&self) -> InputEvent {
        InputEvent::new_now(EventType::KEY.0, self.key.code(), self.value.value())
    }
}

#[derive(Debug, Clone)]
pub struct RelativeEvent {
    code: u16,
    value: i32,
}

// constructor for relative events.
impl RelativeEvent {
    pub fn new_with(code: u16, value: i32) -> RelativeEvent {
        RelativeEvent { code, value }
    }

    pub fn to_event(&self) -> InputEvent {
        InputEvent::new(EventType::RELATIVE.0, self.code, self.value)
    }

    // The relative event keycodes 1 and 2 is REL_X and REL_Y. Meaning mouse move.
    pub fn is_mouse_movement(&self) -> bool {
        self.code <= 2
    }

    /// Creates the pseudo keycode from an evdev releative event.
    /// This corresponds to the mapping of pseudo keynames created in `config::key::parse_key`.
    /// Note: There is no sensitivity to the value of the relative event. This means
    ///       that REL_WHEEL will transform into an unpreditable amount of XUPSCROLL
    ///       depending on how the device batches up the events.
    pub fn to_disguised_key(&self) -> Key {
        // evdev relative events are turned into two events depending on their value
        // being positive or negative. For this reason is the keycode multiplied by two.
        let code = match self.value {
            // Positive values are turned into even numbers
            1..=i32::MAX => (self.code * 2) + DISGUISED_EVENT_OFFSETTER,
            // Negative values are turned into odd numbers
            i32::MIN..=-1 => (self.code * 2) + 1 + DISGUISED_EVENT_OFFSETTER,

            0 => {
                println!("This event has a value of zero : {self:?}");
                // A value of zero would be unexpected for a relative event,
                // since changing something by zero is kinda useless.
                // Just in case it can actually happen (and also because match arms need the same output type),
                // we'll just act like the value of the event was a positive.
                (self.code * 2) + DISGUISED_EVENT_OFFSETTER
            }
        };
        Key(code)
    }

    #[cfg(test)]
    pub fn serialize(&self) -> String {
        format!(
            "RelativeEvent::new_with(RelativeAxisCode::{:?}.0, {})",
            evdev::RelativeAxisCode(self.code),
            self.value
        )
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum KeyValue {
    Press,
    Release,
    Repeat,
}

impl KeyValue {
    // From raw data, so private to reduce usage.
    fn new(value: i32) -> KeyValue {
        match value {
            0 => KeyValue::Release,
            1 => KeyValue::Press,
            2 => KeyValue::Repeat,
            // Fallback if invalid event was received
            _ => KeyValue::Release,
        }
    }

    fn value(&self) -> i32 {
        match self {
            KeyValue::Release => 0,
            KeyValue::Press => 1,
            KeyValue::Repeat => 2,
        }
    }

    pub fn display(&self) -> impl Display {
        self.value()
    }
}
