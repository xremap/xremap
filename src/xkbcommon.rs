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

use crate::ipc_server::Combo;
use crate::xkbcommon_compose::build_sequences;
use evdev::KeyCode as Key;
use std::collections::HashMap;
use std::ffi::CString;
use std::os::raw::c_char;
use std::ptr;
use xkbcommon::xkb::ffi::*;

/// One (keysym, character, combo) combination the layout offers.
pub struct Candidate {
    pub keysym: u32,
    /// `None` for keys that produce no character on their own (dead keys).
    pub ch: Option<char>,
    pub combo: Combo,
}

/// Modifier keys for a libxkbcommon modifier mask.
#[derive(Clone, Copy, PartialEq, Default)]
struct Masks {
    shift: u32,
    altgr: u32,
    ctrl: u32,
    alt: u32,
}

pub struct Keymap {
    keymap: *mut xkb_keymap,
    state: *mut xkb_state,
    /// Characters produced by a single key press.
    pub chars: HashMap<char, Combo>,
    /// Characters that need a dead-key sequence (`´` then `e` for `é`).
    pub sequences: HashMap<char, Vec<Combo>>,
}

impl Drop for Keymap {
    fn drop(&mut self) {
        unsafe {
            xkb_state_unref(self.state);
            xkb_keymap_unref(self.keymap);
        }
    }
}

impl Keymap {
    pub fn compile(layout: &str, variant: &str) -> Option<Keymap> {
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

            let candidates = candidates(keymap, state, masks);
            let mut chars: HashMap<char, Combo> = HashMap::new();
            for candidate in &candidates {
                if let Some(ch) = candidate.ch {
                    // The simplest combination wins: `a` stays unshifted even
                    // if a later keycode can also produce it.
                    chars.entry(ch).or_insert_with(|| candidate.combo.clone());
                }
            }
            let sequences = build_sequences(context, &candidates);
            xkb_context_unref(context);
            Some(Keymap {
                keymap,
                state,
                chars,
                sequences,
            })
        }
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
            let combo = Combo {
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
