use crate::client_mode::TypingMethod;
use crate::ipc_protocol::Combo;
use crate::xkbcommon::Keymap;
use anyhow::bail;
use evdev::KeyCode as Key;
use std::collections::HashMap;

/// Whether this build supports the IPC `type` command (it is compiled in).
pub const AVAILABLE: bool = true;

pub fn typist_available() -> bool {
    Keymap::compile("us", "").is_some()
}

/// Characters typed as dedicated keys on every layout.
fn literal_key(ch: char) -> Option<Key> {
    match ch {
        '\n' => Some(Key::KEY_ENTER),
        '\t' => Some(Key::KEY_TAB),
        _ => None,
    }
}

pub struct Typist {
    /// Compiled per (layout, variant); `None` caches a failed compilation.
    keymaps: HashMap<(String, String), Option<Keymap>>,
    /// Default layout
    layout: String,
    /// Default layout variant
    variant: String,
}

impl Typist {
    pub fn new() -> Self {
        let layout = std::env::var("XKB_DEFAULT_LAYOUT")
            .ok()
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| "us".to_string());
        let variant = std::env::var("XKB_DEFAULT_VARIANT").ok().unwrap_or_default();
        Self {
            keymaps: HashMap::new(),
            layout,
            variant,
        }
    }

    /// Turn `text` into a list of combos for the given layout.
    /// `layout` defaults to `$XKB_DEFAULT_LAYOUT`, then `"us"`, matching the
    /// environment xkbcommon itself uses.
    pub fn combos(
        &mut self,
        layout: Option<&str>,
        variant: Option<&str>,
        methods: &Vec<TypingMethod>,
        text: &str,
    ) -> anyhow::Result<Vec<Combo>> {
        let layout = layout.map(str::to_string).unwrap_or_else(|| self.layout.clone());
        let variant = variant.map(str::to_string).unwrap_or_else(|| self.variant.clone());
        let keymap = self.keymap(&layout, &variant)?;

        let mut combos = Vec::with_capacity(text.chars().count());
        for ch in text.chars() {
            // Newline and tab are dedicated keys on every layout.
            if let Some(key) = literal_key(ch) {
                combos.push(Combo { modifiers: vec![], key });
                continue;
            }
            combos.extend(combo_for(keymap, methods, ch)?);
        }
        Ok(combos)
    }

    fn keymap(&mut self, layout: &str, variant: &str) -> anyhow::Result<&Keymap> {
        let key = (layout.to_string(), variant.to_string());
        if !self.keymaps.contains_key(&key) {
            self.keymaps.insert(key.clone(), Keymap::compile(layout, variant));
        }
        match self.keymaps.get(&key) {
            Some(Some(keymap)) => Ok(keymap),
            Some(None) => bail!("cannot compile XKB keymap for layout '{layout}'"),
            _ => unreachable!(),
        }
    }
}

/// Resolve one character by trying the methods in the user's priority
/// order; the first method that can type it wins.
fn combo_for(keymap: &Keymap, methods: &Vec<TypingMethod>, ch: char) -> anyhow::Result<Vec<Combo>> {
    for method in methods {
        match method {
            TypingMethod::Keys => {
                if let Some(combo) = keymap.chars.get(&ch) {
                    return Ok(vec![combo.clone()]);
                }
            }
            TypingMethod::Compose => {
                // A dead-key sequence: `´` then `e` types `é`.
                if let Some(sequence) = keymap.sequences.get(&ch) {
                    return Ok(sequence.to_vec());
                }
            }
            TypingMethod::Unicode => {
                if let Some(sequence) = unicode_combo(keymap, ch) {
                    return Ok(sequence);
                }
            }
        }
    }
    // Nothing in the user's list can type it.
    let names: Vec<&str> = methods
        .iter()
        .map(|m| match m {
            TypingMethod::Keys => "keys",
            TypingMethod::Compose => "compose",
            TypingMethod::Unicode => "unicode",
        })
        .collect();
    bail!("cannot type {ch:?} with methods '{}'", names.join(","))
}

/// `Ctrl+Shift+U`, the hex digits of the codepoint, then Enter.
/// This is the X11/XKB Unicode input convention that GTK, Qt, Chromium and
/// Electron-based applications implement.
fn unicode_combo(keymap: &Keymap, ch: char) -> Option<Vec<Combo>> {
    let digits = format!("{:x}", ch as u32);
    let mut combos = Vec::with_capacity(digits.len() + 2);
    // Note: on layouts where `u` sits on the AltGr level this produces
    // Ctrl+Shift+AltGr+u, which some applications do not recognize. Use
    // `--method clipboard` there instead.
    let u = keymap.chars.get(&'u')?;
    let mut modifiers = u.modifiers.clone();
    for modifier in [Key::KEY_LEFTCTRL, Key::KEY_LEFTSHIFT] {
        if !modifiers.contains(&modifier) {
            modifiers.push(modifier);
        }
    }
    combos.push(Combo { modifiers, key: u.key });
    for digit in digits.chars() {
        combos.push(keymap.chars.get(&digit)?.clone());
    }
    combos.push(Combo {
        modifiers: vec![],
        key: Key::KEY_ENTER,
    });
    Some(combos)
}
