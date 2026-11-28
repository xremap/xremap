use crate::event_handler::MODIFIER_KEYS;
use crate::KeyValue;
use evdev::KeyCode;
use log::debug;
use std::collections::HashMap;
use std::thread::sleep;
use std::time::{Duration, Instant};

pub struct ThrottleEmit {
    delay: Duration,
    // When any modifier was last either pressed or released.
    last_mod: Instant,
    // When any ordinary key was last pressed.
    last_key_press: Instant,
    last_specific_key_press: HashMap<KeyCode, Instant>,
}

/// Delay (if needed) between press and release of the same key. But not the other way around.
/// Delay (if needed) between press of ordinary key and press/release of modifier key.
/// Delay (if needed) between press/release of modifier key and press of ordinary key.
impl ThrottleEmit {
    pub fn new(delay: Duration) -> ThrottleEmit {
        ThrottleEmit {
            delay,
            last_mod: Instant::now(),
            last_key_press: Instant::now(),
            last_specific_key_press: HashMap::new(),
        }
    }

    pub fn sleep_if_needed(&mut self, key: KeyCode, value: KeyValue) {
        if MODIFIER_KEYS.contains(&key) {
            match value {
                KeyValue::Press | KeyValue::Release => {
                    self.sleep(self.last_key_press.elapsed());

                    self.last_mod = Instant::now();
                }
                KeyValue::Repeat => {}
            };
        } else {
            match value {
                KeyValue::Press => {
                    self.sleep(self.last_mod.elapsed());

                    self.last_key_press = Instant::now();
                    self.last_specific_key_press.insert(key, Instant::now());
                }
                KeyValue::Release => {
                    match self.last_specific_key_press.get(&key) {
                        Some(last_press) => self.sleep(last_press.elapsed()),
                        None => {
                            // nothing to do
                        }
                    }
                }
                KeyValue::Repeat => {}
            };
        };
    }

    fn sleep(&self, elapsed: Duration) {
        if elapsed < self.delay {
            debug!("Delay: {:?}", self.delay - elapsed);
            sleep(self.delay - elapsed);
        }
    }
}
