//! Text → key combos, using the actual keyboard layout.
//!
//! Resolving a character to a key requires the XKB layout: the same physical
//! key produces different characters per layout, and some characters need
//! Shift or AltGr. We compile an XKB keymap with libxkbcommon and pre-compute
//! a `char → (keycode, modifiers)` table once per (layout, variant).
//!
//! libxkbcommon is linked at build time (statically for musl targets), so
//! xremap needs `libxkbcommon` to be available when compiling, but has no
//! runtime library requirement. When keymap compilation fails (e.g. no
//! xkeyboard-config data), `type` reports an error instead of silently typing
//! the wrong characters.

use evdev::KeyCode as Key;
use std::collections::HashMap;
use std::ffi::CString;
use std::os::raw::c_char;
use std::ptr;
use xkbcommon::xkb::ffi::compose::{
    xkb_compose_state, xkb_compose_state_feed, xkb_compose_state_get_status, xkb_compose_state_get_utf8,
    xkb_compose_state_new, xkb_compose_state_reset, xkb_compose_state_unref, xkb_compose_table,
    xkb_compose_table_new_from_locale, xkb_compose_table_unref,
};
use xkbcommon::xkb::ffi::{
    xkb_context, xkb_context_new, xkb_context_unref, xkb_keymap, xkb_keymap_max_keycode, xkb_keymap_min_keycode,
    xkb_keymap_mod_get_index, xkb_keymap_new_from_names, xkb_keymap_unref, xkb_rule_names, xkb_state,
    xkb_state_key_get_one_sym, xkb_state_key_get_utf32, xkb_state_new, xkb_state_unref, xkb_state_update_mask,
    XKB_CONTEXT_NO_FLAGS, XKB_KEYMAP_COMPILE_NO_FLAGS,
};

/// Compose constants (the crate exposes flags only through its safe
/// wrapper; the FFI types are plain `u32`).
mod compose_status {
    pub const XKB_COMPOSE_COMPILE_NO_FLAGS: u32 = 0;
    pub const XKB_COMPOSE_STATE_NO_FLAGS: u32 = 0;
    pub const XKB_COMPOSE_COMPOSING: u32 = 1;
    pub const XKB_COMPOSE_COMPOSED: u32 = 2;
}
use compose_status::{
    XKB_COMPOSE_COMPILE_NO_FLAGS, XKB_COMPOSE_COMPOSED, XKB_COMPOSE_COMPOSING, XKB_COMPOSE_STATE_NO_FLAGS,
};

/// One way a character can be typed, tried in the user's priority order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypingMethod {
    /// A key of the layout itself (with Shift/AltGr when needed).
    Keys,
    /// A dead-key / Compose sequence of the layout.
    Compose,
    /// The `Ctrl+Shift+U` Unicode input sequence.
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
    /// Parse a comma-separated `--method` value; empty means the default.
    pub fn parse(words: &[String]) -> Result<MethodList, String> {
        if words.is_empty() {
            return Ok(Self::default());
        }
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

/// One (keysym, character, combo) combination the layout offers.
struct Candidate {
    keysym: u32,
    /// `None` for keys that produce no character on their own (dead keys).
    ch: Option<char>,
    combo: CharCombo,
}

#[derive(PartialEq)]
enum ComposeStep {
    Other,
    Composing,
    Composed(char),
}

/// Open the Compose table for the current locale, falling back to the locales
/// that every desktop installs.
unsafe fn load_compose_table(context: *mut xkb_context) -> *mut xkb_compose_table {
    let from_env = ["LC_ALL", "LC_CTYPE", "LANG"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.is_empty());
    let mut locales: Vec<String> = from_env.into_iter().collect();
    locales.push("en_US.UTF-8".to_string());
    locales.push("C.UTF-8".to_string());
    for locale in locales {
        let Ok(locale) = CString::new(locale) else { continue };
        let table =
            xkb_compose_table_new_from_locale(context, locale.as_ptr() as *const c_char, XKB_COMPOSE_COMPILE_NO_FLAGS);
        if !table.is_null() {
            return table;
        }
    }
    ptr::null_mut()
}

/// Reset `state`, feed `keysyms`, and return the resulting compose step.
unsafe fn compose_eval(state: *mut xkb_compose_state, keysyms: &[u32]) -> ComposeStep {
    xkb_compose_state_reset(state);
    for keysym in keysyms {
        xkb_compose_state_feed(state, *keysym);
    }
    match xkb_compose_state_get_status(state) {
        XKB_COMPOSE_COMPOSING => ComposeStep::Composing,
        XKB_COMPOSE_COMPOSED => {
            let mut buffer = [0u8; 64];
            let required = xkb_compose_state_get_utf8(state, buffer.as_mut_ptr().cast::<c_char>(), buffer.len());
            // The API reports the required size, not the number actually
            // copied. Oversized/multicharacter results are not single-char
            // mappings and must not be entered into the typing table.
            composed_character(&buffer, required).map_or(ComposeStep::Other, ComposeStep::Composed)
        }
        _ => ComposeStep::Other,
    }
}

fn composed_character(buffer: &[u8], required: i32) -> Option<char> {
    let required = usize::try_from(required).ok()?;
    if required == 0 || required >= buffer.len() {
        return None;
    }
    let text = std::str::from_utf8(&buffer[..required]).ok()?;
    let mut chars = text.chars();
    let ch = chars.next()?;
    (chars.next().is_none() && !ch.is_control()).then_some(ch)
}

/// Characters typed as dedicated keys on every layout.
fn literal_key(ch: char) -> Option<Key> {
    match ch {
        '\n' => Some(Key::KEY_ENTER),
        '\t' => Some(Key::KEY_TAB),
        _ => None,
    }
}

/// Modifier keys for a libxkbcommon modifier mask.
#[derive(Clone, Copy, PartialEq, Default)]
struct Masks {
    shift: u32,
    altgr: u32,
    ctrl: u32,
    alt: u32,
}

pub struct Typist {
    /// Compiled per (layout, variant); `None` caches a failed compilation.
    keymaps: HashMap<(String, String), Option<Keymap>>,
}

struct Keymap {
    keymap: *mut xkb_keymap,
    state: *mut xkb_state,
    /// Characters produced by a single key press.
    chars: HashMap<char, CharCombo>,
    /// Characters that need a dead-key sequence (`´` then `e` for `é`).
    sequences: HashMap<char, Vec<CharCombo>>,
}

impl Drop for Keymap {
    fn drop(&mut self) {
        unsafe {
            xkb_state_unref(self.state);
            xkb_keymap_unref(self.keymap);
        }
    }
}

impl Default for Typist {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether this build supports the IPC `type` command (it is compiled in).
pub const AVAILABLE: bool = true;

/// Whether keymap compilation works in this environment. libxkbcommon is
/// linked at build time, so the only runtime prerequisite left is the system
/// keymap data (xkeyboard-config); when it is missing, injection commands
/// report an error instead of typing wrong characters.
#[cfg(test)]
pub fn available() -> bool {
    Keymap::compile("us", "").is_some()
}

impl Typist {
    pub fn new() -> Self {
        Self {
            keymaps: HashMap::new(),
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
    ) -> Result<Vec<CharCombo>, String> {
        let layout = layout
            .map(str::to_string)
            .or_else(|| std::env::var("XKB_DEFAULT_LAYOUT").ok().filter(|l| !l.is_empty()))
            .unwrap_or_else(|| "us".to_string());
        let variant = variant
            .map(str::to_string)
            .or_else(|| std::env::var("XKB_DEFAULT_VARIANT").ok())
            .unwrap_or_default();

        let keymap = self
            .keymap(&layout, &variant)?
            .ok_or_else(|| format!("cannot compile XKB keymap for layout '{layout}'"))?
            .clone();
        let mut combos = Vec::with_capacity(text.chars().count());
        for ch in text.chars() {
            // Newline and tab are dedicated keys on every layout.
            if let Some(key) = literal_key(ch) {
                combos.push(CharCombo { modifiers: vec![], key });
                continue;
            }
            combos.extend(keymap.combo_for(methods, ch)?);
        }
        Ok(combos)
    }

    fn keymap(&mut self, layout: &str, variant: &str) -> Result<Option<&Keymap>, String> {
        let key = (layout.to_string(), variant.to_string());
        if !self.keymaps.contains_key(&key) {
            let compiled = Keymap::compile(layout, variant);
            self.keymaps.insert(key.clone(), compiled);
        }
        Ok(self.keymaps.get(&key).and_then(|km| km.as_ref()))
    }
}

impl Keymap {
    /// Resolve one character by trying the methods in the user's priority
    /// order; the first method that can type it wins.
    fn combo_for(&self, methods: &MethodList, ch: char) -> Result<Vec<CharCombo>, String> {
        for method in &methods.0 {
            match method {
                TypingMethod::Keys => {
                    if let Some(combo) = self.chars.get(&ch) {
                        return Ok(vec![combo.clone()]);
                    }
                }
                TypingMethod::Compose => {
                    // A dead-key sequence: `´` then `e` types `é`.
                    if let Some(sequence) = self.sequences.get(&ch) {
                        return Ok(sequence.to_vec());
                    }
                }
                TypingMethod::Unicode => {
                    if let Some(sequence) = self.unicode_combo(ch) {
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
}

fn unicode_error(ch: char) -> String {
    format!("cannot type {ch:?}: the layout has no key for it and the Ctrl+Shift+U sequence is not available")
}

impl Keymap {
    /// `Ctrl+Shift+U`, the hex digits of the codepoint, then Enter.
    /// This is the X11/XKB Unicode input convention that GTK, Qt, Chromium and
    /// Electron-based applications implement.
    fn unicode_combo(&self, ch: char) -> Option<Vec<CharCombo>> {
        let digits = format!("{:x}", ch as u32);
        let mut combos = Vec::with_capacity(digits.len() + 2);
        // Note: on layouts where `u` sits on the AltGr level this produces
        // Ctrl+Shift+AltGr+u, which some applications do not recognize. Use
        // `--method clipboard` there instead.
        let u = self.chars.get(&'u')?;
        let mut modifiers = u.modifiers.clone();
        for modifier in [Key::KEY_LEFTCTRL, Key::KEY_LEFTSHIFT] {
            if !modifiers.contains(&modifier) {
                modifiers.push(modifier);
            }
        }
        combos.push(CharCombo { modifiers, key: u.key });
        for digit in digits.chars() {
            combos.push(self.chars.get(&digit)?.clone());
        }
        combos.push(CharCombo {
            modifiers: vec![],
            key: Key::KEY_ENTER,
        });
        Some(combos)
    }

    fn compile(layout: &str, variant: &str) -> Option<Keymap> {
        let layout_c = CString::new(layout).ok()?;
        let variant_c = CString::new(variant).ok()?;
        unsafe {
            let context: *mut xkb_context = xkb_context_new(XKB_CONTEXT_NO_FLAGS);
            if context.is_null() {
                return None;
            }
            let rules = xkb_rule_names {
                rules: ptr::null(),
                model: ptr::null(),
                layout: layout_c.as_ptr() as *const c_char,
                variant: if variant.is_empty() {
                    ptr::null()
                } else {
                    variant_c.as_ptr() as *const c_char
                },
                options: ptr::null(),
            };
            let keymap: *mut xkb_keymap = xkb_keymap_new_from_names(context, &rules, XKB_KEYMAP_COMPILE_NO_FLAGS);
            if keymap.is_null() {
                xkb_context_unref(context);
                return None;
            }
            let state: *mut xkb_state = xkb_state_new(keymap);
            if state.is_null() {
                xkb_keymap_unref(keymap);
                xkb_context_unref(context);
                return None;
            }

            let mut masks = Masks::default();
            for (name, slot) in [
                ("Shift", &mut masks.shift),
                ("Mod5", &mut masks.altgr),
                ("Control", &mut masks.ctrl),
                ("Mod1", &mut masks.alt),
            ] {
                if let Ok(name) = CString::new(name) {
                    let index = xkb_keymap_mod_get_index(keymap, name.as_ptr());
                    if index != u32::MAX {
                        *slot = 1 << index;
                    }
                }
            }

            let candidates = Self::candidates(keymap, state, masks);
            let mut chars: HashMap<char, CharCombo> = HashMap::new();
            for candidate in &candidates {
                if let Some(ch) = candidate.ch {
                    // The simplest combination wins: `a` stays unshifted even
                    // if a later keycode can also produce it.
                    chars.entry(ch).or_insert_with(|| candidate.combo.clone());
                }
            }
            let sequences = Self::build_sequences(context, &candidates);
            xkb_context_unref(context);
            Some(Keymap {
                keymap,
                state,
                chars,
                sequences,
            })
        }
    }

    /// Walk every keycode and the modifier combinations we can synthesize,
    /// recording the keysym and the character each combination produces.
    /// Characters that need Ctrl or Alt are skipped: they are usually control
    /// sequences, not text.
    unsafe fn candidates(keymap: *mut xkb_keymap, state: *mut xkb_state, masks: Masks) -> Vec<Candidate> {
        // Only modifiers we can actually press are considered.
        let combinations: [(&[Key], u32); 4] = [
            (&[], 0),
            (&[Key::KEY_LEFTSHIFT], masks.shift),
            (&[Key::KEY_RIGHTALT], masks.altgr),
            (&[Key::KEY_LEFTSHIFT, Key::KEY_RIGHTALT], masks.shift | masks.altgr),
        ];
        let skip = masks.ctrl | masks.alt;

        let mut seen: HashMap<u32, usize> = HashMap::new();
        let mut candidates: Vec<Candidate> = Vec::new();
        let min = xkb_keymap_min_keycode(keymap);
        let max = xkb_keymap_max_keycode(keymap);
        for keycode in min..=max {
            for (modifier_keys, mask) in combinations {
                if mask & skip != 0 {
                    continue;
                }
                xkb_state_update_mask(state, mask, 0, 0, 0, 0, 0);
                let keysym = xkb_state_key_get_one_sym(state, keycode);
                if keysym == 0 {
                    continue;
                }
                let ch = match xkb_state_key_get_utf32(state, keycode) {
                    0 => None,
                    utf32 => char::from_u32(utf32).filter(|ch| !ch.is_control()),
                };
                let combo = CharCombo {
                    modifiers: modifier_keys.to_vec(),
                    key: Key::new(keycode.saturating_sub(8) as u16),
                };
                // The same keysym can sit on several keys (and be reachable
                // with several modifier sets). Keep the first, simplest one.
                match seen.get(&keysym) {
                    Some(&index) => {
                        if candidates[index].ch.is_none() && ch.is_some() {
                            candidates[index].ch = ch;
                        }
                    }
                    None => {
                        seen.insert(keysym, candidates.len());
                        candidates.push(Candidate { keysym, ch, combo });
                    }
                }
            }
        }
        xkb_state_update_mask(state, 0, 0, 0, 0, 0, 0);
        candidates
    }

    /// Characters that no single key produces but that a dead-key sequence
    /// does, resolved through the system Compose table: `´` then `e` gives
    /// `é`, and three-part sequences such as `^` `´` `a` give `ấ`.
    unsafe fn build_sequences(context: *mut xkb_context, candidates: &[Candidate]) -> HashMap<char, Vec<CharCombo>> {
        let mut sequences: HashMap<char, Vec<CharCombo>> = HashMap::new();
        let table = load_compose_table(context);
        if table.is_null() {
            return sequences;
        }
        let state = xkb_compose_state_new(table, XKB_COMPOSE_STATE_NO_FLAGS);
        if state.is_null() {
            xkb_compose_table_unref(table);
            return sequences;
        }
        // Keys that leave the compose state in `COMPOSING` introduce a
        // sequence: dead keys, and the compose key itself.
        let prefixes: Vec<&Candidate> = candidates
            .iter()
            .filter(|candidate| compose_eval(state, &[candidate.keysym]) == ComposeStep::Composing)
            .collect();

        for prefix in &prefixes {
            for candidate in candidates {
                let keysyms = [prefix.keysym, candidate.keysym];
                match compose_eval(state, &keysyms) {
                    ComposeStep::Composed(ch) => {
                        sequences
                            .entry(ch)
                            .or_insert_with(|| vec![prefix.combo.clone(), candidate.combo.clone()]);
                    }
                    ComposeStep::Composing => {
                        // Still composing: this pair needs a third key.
                        for third in candidates {
                            let keysyms = [prefix.keysym, candidate.keysym, third.keysym];
                            if let ComposeStep::Composed(ch) = compose_eval(state, &keysyms) {
                                sequences.entry(ch).or_insert_with(|| {
                                    vec![prefix.combo.clone(), candidate.combo.clone(), third.combo.clone()]
                                });
                            }
                        }
                    }
                    ComposeStep::Other => {}
                }
            }
        }

        xkb_compose_state_unref(state);
        xkb_compose_table_unref(table);
        sequences
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typist_available() -> bool {
        available()
    }

    /// Dead-key sequences are resolved through the system Compose table; when
    /// no Compose file is installed (some FreeBSD images, minimal containers)
    /// those tests cannot produce the composed characters.
    fn compose_available() -> bool {
        unsafe {
            let context = xkb_context_new(XKB_CONTEXT_NO_FLAGS);
            if context.is_null() {
                return false;
            }
            let table = load_compose_table(context);
            let available = !table.is_null();
            if !table.is_null() {
                xkb_compose_table_unref(table);
            }
            xkb_context_unref(context);
            available
        }
    }

    #[test]
    fn compose_only_maps_complete_single_characters() {
        assert_eq!(composed_character("é\0".as_bytes(), 2), Some('é'));
        assert_eq!(composed_character("😀\0".as_bytes(), 4), Some('😀'));
        assert_eq!(composed_character(b"ab\0", 2), None);
        assert_eq!(composed_character(b"\xff\0", 1), None);
        assert_eq!(composed_character(b"\n\0", 1), None);
        assert_eq!(composed_character(&[0; 64], 63), None);
        assert_eq!(composed_character(&[0; 64], 64), None);
        assert_eq!(composed_character(&[0; 64], 1000), None);
        assert_eq!(composed_character(&[0; 64], -1), None);
    }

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
                .combos(Some("de"), None, &MethodList::parse(&["keys".into(), "compose".into()]).unwrap(), "中")
                .is_err());
            assert!(typist
                .combos(Some("de"), None, &MethodList::parse(&["keys".into(), "compose".into()]).unwrap(), "字")
                .is_err());
            // Ω also has a direct key on de; inspect the sequence table to
            // verify the custom Compose file was actually loaded.
            assert_eq!(typist.keymap("de", "").unwrap().unwrap().sequences[&'Ω'].len(), 2);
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
    fn types_ascii_letters_with_shift() {
        if !typist_available() {
            return;
        }
        let mut typist = Typist::new();
        let combos = typist.combos(Some("us"), None, &MethodList::default(), "aA").unwrap();
        assert_eq!(
            combos[0],
            CharCombo {
                modifiers: vec![],
                key: Key::KEY_A
            }
        );
        assert_eq!(
            combos[1],
            CharCombo {
                modifiers: vec![Key::KEY_LEFTSHIFT],
                key: Key::KEY_A
            }
        );
    }

    #[test]
    fn types_digits_and_symbols() {
        if !typist_available() {
            return;
        }
        let mut typist = Typist::new();
        let combos = typist.combos(Some("us"), None, &MethodList::default(), "1!").unwrap();
        assert_eq!(
            combos[0],
            CharCombo {
                modifiers: vec![],
                key: Key::KEY_1
            }
        );
        assert_eq!(
            combos[1],
            CharCombo {
                modifiers: vec![Key::KEY_LEFTSHIFT],
                key: Key::KEY_1
            }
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
        let keys_only = MethodList::parse(&["keys".into(), "compose".into()]).unwrap();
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
        let keys_only = MethodList::parse(&["keys".into(), "compose".into()]).unwrap();
        assert!(typist.combos(Some("us"), None, &keys_only, "ü").is_err());
        let combos = typist.combos(Some("us"), None, &MethodList::default(), "ü").unwrap();
        assert_eq!(combos[0].key, Key::KEY_U);
    }

    #[test]
    fn auto_falls_back_to_ctrl_shift_u() {
        if !typist_available() {
            return;
        }
        let mut typist = Typist::new();
        // 中 = U+4E2D: Ctrl+Shift+U, 4, e, 2, d, Enter
        let combos = typist.combos(Some("us"), None, &MethodList::default(), "中").unwrap();
        assert_eq!(combos.len(), 6);
        assert_eq!(
            combos[0],
            CharCombo {
                modifiers: vec![Key::KEY_LEFTCTRL, Key::KEY_LEFTSHIFT],
                key: Key::KEY_U
            }
        );
        assert_eq!(combos[1].key, Key::KEY_4);
        assert_eq!(combos[2].key, Key::KEY_E);
        assert_eq!(combos[3].key, Key::KEY_2);
        assert_eq!(combos[4].key, Key::KEY_D);
        assert_eq!(
            combos[5],
            CharCombo {
                modifiers: vec![],
                key: Key::KEY_ENTER
            }
        );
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
            .combos(Some("us"), None, &MethodList::parse(&["unicode".into()]).unwrap(), "a")
            .unwrap();
        // 'a' = U+61: Ctrl+Shift+U, 6, 1, Enter
        assert_eq!(combos.len(), 4);
        assert_eq!(combos[1].key, Key::KEY_6);
        assert_eq!(combos[2].key, Key::KEY_1);
    }

    #[test]
    fn method_list_parses_and_deduplicates() {
        assert_eq!(
            MethodList::parse(&[]).unwrap(),
            MethodList(vec![TypingMethod::Keys, TypingMethod::Compose, TypingMethod::Unicode])
        );
        assert_eq!(
            MethodList::parse(&["compose".into(), "keys".into(), "keys".into()]).unwrap(),
            MethodList(vec![TypingMethod::Compose, TypingMethod::Keys])
        );
        assert!(MethodList::parse(&["bogus".into()]).is_err());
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
        let methods = MethodList::parse(&["keys".into(), "compose".into()]).unwrap();
        let err = typist.combos(Some("us"), None, &methods, "中").unwrap_err();
        assert!(err.contains("cannot type '中' with methods 'keys,compose'"), "{err}");
    }
}
