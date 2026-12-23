use crate::ipc_protocol::Combo;
use evdev::KeyCode;
use log::warn;
use std::collections::HashMap;

pub struct Keymap {
    /// Characters produced by a single key press.
    pub chars: HashMap<char, Combo>,
    /// Characters that need a dead-key sequence (`´` then `e` for `é`).
    pub sequences: HashMap<char, Vec<Combo>>,
}

impl Keymap {
    pub fn compile(_: &str, _: &str) -> Option<Keymap> {
        warn!("Using fixed layout when xremap isn't compiled with the ipc-type feature.");
        Some(Keymap {
            chars: char_to_key_combo(),
            sequences: HashMap::new(),
        })
    }
}

macro_rules! shift_combo {
    ($arg:tt) => {{
        Combo {
            key: KeyCode::$arg,
            modifiers: vec![KeyCode::KEY_LEFTSHIFT],
        }
    }};
}

// Hardcoded keymap layout mirroring 'default evdev', which is layout=us,variant=intl.
// https://en.wikipedia.org/wiki/British_and_American_keyboards#/media/File:KB_US-International.svg
pub fn char_to_key_combo() -> HashMap<char, Combo> {
    HashMap::from([
        ('a', KeyCode::KEY_A.into()),
        ('b', KeyCode::KEY_B.into()),
        ('c', KeyCode::KEY_C.into()),
        ('d', KeyCode::KEY_D.into()),
        ('e', KeyCode::KEY_E.into()),
        ('f', KeyCode::KEY_F.into()),
        ('g', KeyCode::KEY_G.into()),
        ('h', KeyCode::KEY_H.into()),
        ('i', KeyCode::KEY_I.into()),
        ('j', KeyCode::KEY_J.into()),
        ('k', KeyCode::KEY_K.into()),
        ('l', KeyCode::KEY_L.into()),
        ('m', KeyCode::KEY_M.into()),
        ('n', KeyCode::KEY_N.into()),
        ('o', KeyCode::KEY_O.into()),
        ('p', KeyCode::KEY_P.into()),
        ('q', KeyCode::KEY_Q.into()),
        ('r', KeyCode::KEY_R.into()),
        ('s', KeyCode::KEY_S.into()),
        ('t', KeyCode::KEY_T.into()),
        ('u', KeyCode::KEY_U.into()),
        ('v', KeyCode::KEY_V.into()),
        ('w', KeyCode::KEY_W.into()),
        ('x', KeyCode::KEY_X.into()),
        ('y', KeyCode::KEY_Y.into()),
        ('z', KeyCode::KEY_Z.into()),
        ('1', KeyCode::KEY_1.into()),
        ('2', KeyCode::KEY_2.into()),
        ('3', KeyCode::KEY_3.into()),
        ('4', KeyCode::KEY_4.into()),
        ('5', KeyCode::KEY_5.into()),
        ('6', KeyCode::KEY_6.into()),
        ('7', KeyCode::KEY_7.into()),
        ('8', KeyCode::KEY_8.into()),
        ('9', KeyCode::KEY_9.into()),
        ('0', KeyCode::KEY_0.into()),
        ('-', KeyCode::KEY_MINUS.into()),
        ('=', KeyCode::KEY_EQUAL.into()),
        ('[', KeyCode::KEY_LEFTBRACE.into()),
        (']', KeyCode::KEY_RIGHTBRACE.into()),
        (';', KeyCode::KEY_SEMICOLON.into()),
        ('\'', KeyCode::KEY_APOSTROPHE.into()),
        ('\\', KeyCode::KEY_BACKSLASH.into()),
        (',', KeyCode::KEY_COMMA.into()),
        ('.', KeyCode::KEY_DOT.into()),
        ('/', KeyCode::KEY_SLASH.into()),
        (' ', KeyCode::KEY_SPACE.into()),
        ('A', shift_combo!(KEY_A)),
        ('B', shift_combo!(KEY_B)),
        ('C', shift_combo!(KEY_C)),
        ('D', shift_combo!(KEY_D)),
        ('E', shift_combo!(KEY_E)),
        ('F', shift_combo!(KEY_F)),
        ('G', shift_combo!(KEY_G)),
        ('H', shift_combo!(KEY_H)),
        ('I', shift_combo!(KEY_I)),
        ('J', shift_combo!(KEY_J)),
        ('K', shift_combo!(KEY_K)),
        ('L', shift_combo!(KEY_L)),
        ('M', shift_combo!(KEY_M)),
        ('N', shift_combo!(KEY_N)),
        ('O', shift_combo!(KEY_O)),
        ('P', shift_combo!(KEY_P)),
        ('Q', shift_combo!(KEY_Q)),
        ('R', shift_combo!(KEY_R)),
        ('S', shift_combo!(KEY_S)),
        ('T', shift_combo!(KEY_T)),
        ('U', shift_combo!(KEY_U)),
        ('V', shift_combo!(KEY_V)),
        ('W', shift_combo!(KEY_W)),
        ('X', shift_combo!(KEY_X)),
        ('Y', shift_combo!(KEY_Y)),
        ('Z', shift_combo!(KEY_Z)),
        ('!', shift_combo!(KEY_1)),
        ('"', shift_combo!(KEY_2)),
        ('£', shift_combo!(KEY_3)),
        ('$', shift_combo!(KEY_4)),
        ('%', shift_combo!(KEY_5)),
        ('&', shift_combo!(KEY_7)),
        ('*', shift_combo!(KEY_8)),
        ('(', shift_combo!(KEY_9)),
        (')', shift_combo!(KEY_0)),
        ('_', shift_combo!(KEY_MINUS)),
        ('+', shift_combo!(KEY_EQUAL)),
        ('{', shift_combo!(KEY_LEFTBRACE)),
        ('}', shift_combo!(KEY_RIGHTBRACE)),
        (':', shift_combo!(KEY_SEMICOLON)),
        ('@', shift_combo!(KEY_APOSTROPHE)),
        ('|', shift_combo!(KEY_BACKSLASH)),
        ('<', shift_combo!(KEY_COMMA)),
        ('>', shift_combo!(KEY_DOT)),
        ('?', shift_combo!(KEY_SLASH)),
    ])
}
