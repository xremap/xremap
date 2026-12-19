use crate::ipc_server::Combo;
use crate::xkbcommon::Candidate;
use std::collections::HashMap;
use std::ffi::CString;
use std::os::raw::c_char;
use std::ptr;
use xkbcommon::xkb::ffi::compose::*;
use xkbcommon::xkb::ffi::*;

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

#[derive(PartialEq)]
enum ComposeStep {
    Other,
    Composing,
    Composed(char),
}

/// Characters that no single key produces but that a dead-key sequence
/// does, resolved through the system Compose table: `´` then `e` gives
/// `é`, and three-part sequences such as `^` `´` `a` give `ấ`.
pub unsafe fn build_sequences(context: *mut xkb_context, candidates: &[Candidate]) -> HashMap<char, Vec<Combo>> {
    let mut sequences: HashMap<char, Vec<Combo>> = HashMap::new();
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

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Dead-key sequences are resolved through the system Compose table; when
    /// no Compose file is installed (some FreeBSD images, minimal containers)
    /// those tests cannot produce the composed characters.
    pub fn compose_available() -> bool {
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
}
