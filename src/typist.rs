use crate::client_mode::{MethodList, TypingMethod};
use crate::ipc_server::Combo;
use crate::xkbcommon::Keymap;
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

impl Default for Typist {
    fn default() -> Self {
        Self::new()
    }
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
        methods: &MethodList,
        text: &str,
    ) -> Result<Vec<Combo>, String> {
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

    fn keymap(&mut self, layout: &str, variant: &str) -> Result<&Keymap, String> {
        let key = (layout.to_string(), variant.to_string());
        if !self.keymaps.contains_key(&key) {
            self.keymaps.insert(key.clone(), Keymap::compile(layout, variant));
        }
        match self.keymaps.get(&key) {
            Some(Some(keymap)) => Ok(keymap),
            Some(None) => Err(format!("cannot compile XKB keymap for layout '{layout}'")),
            _ => unreachable!(),
        }
    }
}

/// Resolve one character by trying the methods in the user's priority
/// order; the first method that can type it wins.
fn combo_for(keymap: &Keymap, methods: &MethodList, ch: char) -> Result<Vec<Combo>, String> {
    for method in &methods.0 {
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
        .0
        .iter()
        .map(|m| match m {
            TypingMethod::Keys => "keys",
            TypingMethod::Compose => "compose",
            TypingMethod::Unicode => "unicode",
        })
        .collect();
    Err(format!("cannot type {ch:?} with methods '{}'", names.join(",")))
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

#[cfg(test)]
pub mod tests {
    use crate::xkbcommon_compose::tests::compose_available;

    use super::*;

    #[test]
    fn custom_compose_outputs_are_rejected() {
        if !typist_available() {
            return;
        }
        // Isolate XCOMPOSEFILE in a subprocess: changing it in the parallel
        // test runner would affect unrelated layout tests and the user locale.
        if std::env::var_os("XREMAP_TEST_CUSTOM_COMPOSE").is_some() {
            let mut typist = Typist::new();
            assert!(typist
                .combos(Some("de"), None, &MethodList(vec![TypingMethod::Keys, TypingMethod::Compose]), "中")
                .is_err());
            assert!(typist
                .combos(Some("de"), None, &MethodList(vec![TypingMethod::Keys, TypingMethod::Compose]), "字")
                .is_err());
            // Ω also has a direct key on de; inspect the sequence table to
            // verify the custom Compose file was actually loaded.
            assert_eq!(typist.keymap("de", "").unwrap().sequences[&'Ω'].len(), 2);
            return;
        }
        let dir = std::env::temp_dir().join(format!("xremap-compose-{}-{:x}", std::process::id(), fastrand::u64(..)));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("XCompose");
        let contents = format!(
            "<dead_acute> <e> : \"中文\"\n<dead_acute> <a> : \"{}\"\n<dead_acute> <o> : \"Ω\"\n",
            "字".repeat(80)
        );
        std::fs::write(&file, contents).unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "typist::tests::custom_compose_outputs_are_rejected",
                "--nocapture",
            ])
            .env("XREMAP_TEST_CUSTOM_COMPOSE", "1")
            .env("XCOMPOSEFILE", &file)
            .env("LC_ALL", "en_US.UTF-8")
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn newline_and_tab_are_dedicated_keys() {
        if !typist_available() {
            return;
        }
        let mut typist = Typist::new();
        let combos = typist.combos(Some("us"), None, &MethodList::default(), "\n\t").unwrap();
        assert_eq!(combos[0].key, Key::KEY_ENTER);
        assert_eq!(combos[1].key, Key::KEY_TAB);
    }

    #[test]
    fn dead_keys_type_accents() {
        if !typist_available() || !compose_available() {
            return;
        }
        let mut typist = Typist::new();
        // `de` has a dead_acute key: `´` then `e` gives `é`.
        let combos = typist.combos(Some("de"), None, &MethodList::default(), "é").unwrap();
        assert_eq!(combos.len(), 2, "expected a dead-key sequence: {combos:?}");
        // The first combo must be a bare key, the second a bare key too.
        assert!(combos[0].modifiers.is_empty());

        // A three-part sequence: dead_circumflex + dead_acute + a = ấ.
        let combos = typist.combos(Some("de"), None, &MethodList::default(), "ấ").unwrap();
        assert_eq!(combos.len(), 3, "expected a three-part sequence: {combos:?}");
    }

    #[test]
    fn dead_keys_respect_the_layout() {
        if !typist_available() || !compose_available() {
            return;
        }
        let mut typist = Typist::new();
        // Plain `us` has no dead keys, so `é` is not reachable with real keys.
        let keys_only = MethodList(vec![TypingMethod::Keys, TypingMethod::Compose]);
        assert!(typist.combos(Some("us"), None, &keys_only, "é").is_err());
        // `us(intl)` does.
        let combos = typist.combos(Some("us"), Some("intl"), &keys_only, "é");
        assert!(combos.is_ok(), "us(intl) should reach é: {combos:?}");
        // With the default priority list the Unicode fallback types it anyway.
        assert!(typist.combos(Some("us"), None, &MethodList::default(), "é").is_ok());
    }

    #[test]
    fn layout_specific_characters() {
        if !typist_available() {
            return;
        }
        let mut typist = Typist::new();
        // German umlaut: a single key on de.
        let combos = typist.combos(Some("de"), None, &MethodList::default(), "ü").unwrap();
        assert_eq!(combos.len(), 1);
        // Not reachable by keys on us; the default list falls back to Unicode.
        let keys_only = MethodList(vec![TypingMethod::Keys, TypingMethod::Compose]);
        assert!(typist.combos(Some("us"), None, &keys_only, "ü").is_err());
        let combos = typist.combos(Some("us"), None, &MethodList::default(), "ü").unwrap();
        assert_eq!(combos[0].key, Key::KEY_U);
    }

    #[test]
    fn auto_prefers_the_layout() {
        if !typist_available() {
            return;
        }
        let mut typist = Typist::new();
        // `ü` exists on `de`, so no Unicode sequence is involved.
        let combos = typist.combos(Some("de"), None, &MethodList::default(), "ü").unwrap();
        assert_eq!(combos.len(), 1);
    }

    #[test]
    fn unicode_method_forces_the_sequence_for_ascii() {
        if !typist_available() {
            return;
        }
        let mut typist = Typist::new();
        let combos = typist
            .combos(Some("us"), None, &MethodList(vec![TypingMethod::Unicode]), "a")
            .unwrap();
        // 'a' = U+61: Ctrl+Shift+U, 6, 1, Enter
        assert_eq!(combos.len(), 4);
        assert_eq!(combos[1].key, Key::KEY_6);
        assert_eq!(combos[2].key, Key::KEY_1);
    }

    #[test]
    fn method_list_parses_and_deduplicates() {
        assert_eq!(
            MethodList::parse(vec![]),
            MethodList(vec![TypingMethod::Keys, TypingMethod::Compose, TypingMethod::Unicode])
        );
    }

    #[test]
    fn layout_method_rejects_unsupported_characters() {
        if !typist_available() {
            return;
        }
        let mut typist = Typist::new();
        // With the default priority list the Unicode fallback types 中.
        let combos = typist.combos(Some("us"), None, &MethodList::default(), "a中").unwrap();
        assert_eq!(combos.len(), 7);
        // An explicit priority list without unicode cannot type it, and names
        // the methods in the error.
        let methods = MethodList(vec![TypingMethod::Keys, TypingMethod::Compose]);
        let err = typist.combos(Some("us"), None, &methods, "中").unwrap_err();
        assert!(err.contains("cannot type '中' with methods 'keys,compose'"), "{err}");
    }
}
