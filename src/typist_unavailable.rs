//! Stand-in for builds without the `ipc-type` feature: `type` reports that it
//! is not compiled in instead of linking libxkbcommon. The other IPC commands
//! are unaffected.

use evdev::KeyCode as Key;

/// This build has no `type` command (see the `ipc-type` feature).
pub const AVAILABLE: bool = false;

/// How characters would be produced; kept so the request parser and the
/// client keep one wire format across builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextMethod {
    Auto,
    Layout,
    Unicode,
    Clipboard,
}

impl TextMethod {
    pub fn parse(word: &str) -> Option<TextMethod> {
        match word {
            "auto" => Some(TextMethod::Auto),
            "layout" => Some(TextMethod::Layout),
            "unicode" => Some(TextMethod::Unicode),
            "clipboard" => Some(TextMethod::Clipboard),
            _ => None,
        }
    }
}

/// A character that can be typed: the key to press and the modifiers to hold.
#[derive(Debug, Clone, PartialEq)]
pub struct CharCombo {
    pub modifiers: Vec<Key>,
    pub key: Key,
}

pub struct Typist;

impl Typist {
    pub fn new() -> Self {
        Typist
    }

    /// Unreachable: the command layer rejects `type` before calling this.
    pub fn combos(
        &mut self,
        _layout: Option<&str>,
        _variant: Option<&str>,
        _method: TextMethod,
        _text: &str,
    ) -> Result<Vec<CharCombo>, String> {
        Err("type support is not compiled in (build with `--features ipc-type`)".to_string())
    }
}
