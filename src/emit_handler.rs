use crate::event::{Event, KeyEvent};
use crate::event_handler::MODIFIER_KEYS;
use crate::KeyValue;
use evdev::KeyCode as Key;
use log::warn;

pub struct EmitHandler {
    // Physical modifiers that are down.
    physical_modifiers: Vec<Key>,
}

impl EmitHandler {
    pub fn new() -> EmitHandler {
        EmitHandler {
            physical_modifiers: vec![],
        }
    }

    #[cfg(test)]
    pub fn assert_base_state(&self) {
        assert!(self.physical_modifiers.is_empty());
    }

    pub fn map_output(&mut self, events: Vec<Event>) -> Vec<Event> {
        let mut result = vec![];

        for event in events {
            match event {
                Event::KeyEvent(..) => {
                    result.push(event);
                }
                // Extract the event, that operators have ignored.
                Event::ByPassLocal(device, key_event) => {
                    result.push(Event::KeyEvent(device, key_event));
                }
                // Will only happen with multiple expmaps. Because Event::ByPass
                //  is created first time by EmitHandler.
                Event::ByPass(_) => unreachable!(),
                Event::ExpmapActions { actions, device, value } => {
                    for key in actions.keys {
                        if actions.bypass {
                            // Later levels will ignore these events.
                            result.push(Event::ByPass(KeyEvent::new(key, value)));
                        } else {
                            // These events will be interpreted as 'physical' events by later levels.
                            result.push(Event::KeyEvent(device.clone(), KeyEvent::new(key, value)));
                        }
                    }
                }
                Event::RelativeEvent(..) | Event::OtherEvents(..) | Event::OverrideTimeout | Event::Tick => {
                    result.push(event);
                }
            };
        }

        result
    }

    pub fn on_event(&mut self, event: &Event) {
        update_modifier_state(&mut self.physical_modifiers, event)
    }
}

fn update_modifier_state(modifiers: &mut Vec<Key>, event: &Event) {
    if let Event::KeyEvent(_, key_event) = event {
        let key = key_event.key;

        if !MODIFIER_KEYS.contains(&key) {
            return;
        }

        match key_event.value {
            KeyValue::Press => {
                if modifiers.contains(&key) {
                    warn!("Pressed key pressed again: {:?}", key);
                } else {
                    modifiers.push(key);
                }
            }
            KeyValue::Release => {
                if !modifiers.contains(&key) {
                    warn!("Non-pressed key is released: {:?}", key);
                } else {
                    modifiers.retain(|&x| x != key);
                }
            }
            KeyValue::Repeat => {
                if !modifiers.contains(&key) {
                    warn!("Non-pressed key is repeated: {:?}", key);
                }
            }
        };
    }
}
