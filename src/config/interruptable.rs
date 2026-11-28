use crate::config::key::{XDOWNCURSOR, XLEFTCURSOR, XRIGHTCURSOR, XUPCURSOR};
use crate::config::modmap_operator::Keys;
use evdev::KeyCode as Key;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Interruptable {
    All(bool),
    Only { only: Keys },
    Not { not: Keys },
}

impl Interruptable {
    pub fn is_interrupted_by(&self, key: Key) -> bool {
        match self {
            Interruptable::All(all) => *all,
            Interruptable::Only { only: Keys::Key(only) } => key == *only,
            Interruptable::Only { only: Keys::Keys(only) } => only.iter().any(|k| key == *k),
            Interruptable::Not { not: Keys::Key(not) } => key != *not,
            Interruptable::Not { not: Keys::Keys(not) } => not.iter().all(|k| key != *k),
        }
    }
}

impl Default for Interruptable {
    fn default() -> Self {
        Interruptable::Not {
            // Multipurpose key is not interrupted by mouse movement by default.
            not: Keys::Keys(vec![XRIGHTCURSOR, XLEFTCURSOR, XDOWNCURSOR, XUPCURSOR]),
        }
    }
}
