//! Stand-in for builds without the `ipc-type` feature: `type` reports that it
//! is not compiled in instead of linking libxkbcommon. The other IPC commands
//! are unaffected.

use evdev::KeyCode as Key;

/// This build has no `type` command (see the `ipc-type` feature).
pub const AVAILABLE: bool = false;

pub fn typist_available() -> bool {
    false
}

/// How characters would be produced; kept so the request parser and the
/// client keep one wire format across builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypingMethod {
    Keys,
    Compose,
    Unicode,
}

impl TypingMethod {
    pub fn parse(word: &str) -> Option<TypingMethod> {
        match word {
            "keys" => Some(TypingMethod::Keys),
            "compose" => Some(TypingMethod::Compose),
            "unicode" => Some(TypingMethod::Unicode),
            _ => None,
        }
    }
}

/// The user's priority order; `keys,compose,unicode` is the default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MethodList(pub Vec<TypingMethod>);

impl MethodList {
    pub fn parse(words: &[String]) -> Result<MethodList, String> {
        let mut methods = Vec::with_capacity(words.len());
        for word in words {
            let method = TypingMethod::parse(word)
                .ok_or_else(|| format!("unknown method '{word}' (expected keys, compose or unicode)"))?;
            if !methods.contains(&method) {
                methods.push(method);
            }
        }
        Ok(MethodList(methods))
    }
}

impl Default for MethodList {
    fn default() -> Self {
        MethodList(vec![TypingMethod::Keys, TypingMethod::Compose, TypingMethod::Unicode])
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
        _methods: &MethodList,
        _text: &str,
    ) -> Result<Vec<CharCombo>, String> {
        Err("type support is not compiled in (build with `--features ipc-type`)".to_string())
    }
}
