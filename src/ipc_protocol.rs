use crate::action::Action;
use crate::client_mode::{ClientCommand, InjectScope, TypingMethod};
use crate::config::key::parse_key;
use crate::config::key_aliases::pre_load_key_aliases;
use crate::config::key_combo::parse_modifier_alias;
use crate::config::{Config, ConfigFiletype};
use crate::event::{KeyEvent, RelativeEvent};
use crate::KeyValue;
use evdev::{KeyCode as Key, RelativeAxisCode};
use std::time::Duration;

// ── Protocol ────────────────────────────────────────────────────────────────
//
// One command per line: a single JSON object (JSON Lines). Requests are
// deserialized with serde, so the server keeps no hand-written parsing.
// The server replies with a single plain-text line per command.
//
// Requests:
//   {"command":"set-mode","mode":MODE}   Switch the active keymap mode.
//   {"command":"get-mode"}               Query the active mode.
//   {"command":"ping"}                   Liveness check.
//
//   Injection (gated behind `ipc.inject: true`):
//   {"command":"key","scope":"raw","device":"my-kbd","combos":["ctrl+a","Down*3"]}
//       scope: raw (default) emits straight to the app; remap feeds the combos
//       through the normal remapping pipeline (experimental_map, modmap and
//       keymap), exactly like a physical key.
//       A combo is `MODIFIER+...+KEY` (or `MODIFIER-...-KEY`) with an
//       optional `*N` repeat suffix.
//   {"command":"keydown","combos":["shift"]} / {"command":"keyup",...}
//       Only the press / only the release half.
//   {"command":"click","buttons":["left","middle","right"]}
//   {"command":"wheel","amount":-2} / {"command":"hwheel","amount":1}
//   {"command":"mousemove","x":4,"y":-4}
//   {"command":"paste","text":"hi","paste":"ctrl+v","restore":false}
//       Put text on the clipboard and send the paste combo (no layout
//       involved; works without the `ipc-type` feature).
//   {"command":"sleep","milliseconds":100}
//       Pause command processing for 1..=5000 ms.
//   {"command":"type","text":"hi","layout":"us","variant":"","method":"keys,compose,unicode"}
//       Type text through the layout (requires the `ipc-type` feature);
//       `method` is the comma-separated priority order of keys/compose/unicode.
//
// Replies: "ok\n", "MODE\n", "pong\n", "err REASON\n".

const MAX_MODE_LEN: usize = 64;
const MAX_COMBOS: usize = 16;
const MAX_TYPE_CHARS: usize = 4096;
const MAX_SLEEP_MS: u64 = 5000;

/// A parsed `MODIFIER+...+KEY` combo. Modifiers are emitted around the key.
#[derive(Debug, Clone, PartialEq)]
pub struct Combo {
    pub modifiers: Vec<Key>,
    pub key: Key,
}

impl Combo {
    /// `ctrl+shift+a` → modifiers [LCTRL, LSHIFT], key A. The config `-`
    /// separator is accepted too (`ctrl-shift-a`). Key names go through
    /// the same `parse_key` used by the config (F13, KEY_F13, CODE_191, ...).
    /// A lone modifier name (`shift`) is the left-hand key, so `keydown shift`
    /// can hold a modifier that survives across commands.
    fn parse(input: &str) -> Result<Combo, String> {
        pre_load_key_aliases("", ConfigFiletype::Yaml).map_err(|err| err.to_string())?;
        // Split a key-combo string on `+` or `-`. Both are accepted as separators.
        let parts: Vec<&str> = input.split(['+', '-']).collect();
        let (key_part, modifier_parts) = parts.split_last().ok_or("empty combo")?;
        let mut modifiers = Vec::new();
        for part in modifier_parts {
            let key = parse_modifier_alias(part)
                .map(|modifier| modifier.to_key())
                .or_else(|| parse_key(part).ok())
                .ok_or_else(|| format!("unknown modifier: {part}"))?;
            modifiers.push(key);
        }
        let key = match parse_key(key_part) {
            Ok(key) => key,
            // The config rejects ambiguous modifier names as keys; for a
            // lone modifier combo the left-hand key is the intended one.
            Err(err) if modifier_parts.is_empty() => parse_modifier_alias(key_part)
                .map(|modifier| modifier.to_key())
                .ok_or_else(|| format!("invalid key: {err}"))?,
            Err(err) => return Err(format!("invalid key: {err}")),
        };
        Ok(Combo { modifiers, key })
    }

    /// Parse a combo with an optional `*N` repeat suffix (`Down*3`).
    fn parse_with_repeat(input: &str) -> Result<Vec<Combo>, String> {
        let (base, repeat) = match input.rsplit_once('*') {
            Some((base, count)) => {
                let count: usize = count.parse().map_err(|_| format!("invalid repeat count: {count}"))?;
                if count == 0 || count > MAX_COMBOS {
                    return Err(format!("repeat count must be 1..={MAX_COMBOS}"));
                }
                (base, count)
            }
            None => (input, 1),
        };
        Ok(vec![Combo::parse(base)?; repeat])
    }

    pub fn tap(&self) -> Vec<KeyEvent> {
        self.to_events(KeyPhases::Tap)
    }

    pub fn to_events(&self, phases: KeyPhases) -> Vec<KeyEvent> {
        let mut pairs = Vec::with_capacity(self.modifiers.len() * 2 + 2);
        if phases == KeyPhases::Tap || phases == KeyPhases::Down {
            for modifier in &self.modifiers {
                pairs.push(KeyEvent::new(*modifier, KeyValue::Press));
            }
            pairs.push(KeyEvent::new(self.key, KeyValue::Press));
        }
        if phases == KeyPhases::Tap || phases == KeyPhases::Up {
            pairs.push(KeyEvent::new(self.key, KeyValue::Release));
            for modifier in self.modifiers.iter().rev() {
                pairs.push(KeyEvent::new(*modifier, KeyValue::Release));
            }
        }
        pairs
    }
}

/// Which halves of the press/release cycle a `key`-family command emits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum KeyPhases {
    /// keydown + keyup (the `key` command).
    Tap,
    /// keydown only (the `keydown` command).
    Down,
    /// keyup only (the `keyup` command).
    Up,
}

/// Commands that must be applied by the main loop (they touch
/// EventHandler / ActionDispatcher / MainAction, which the IPC server must not own).
#[derive(Debug)]
pub enum IpcCommand {
    Reply(Reply),
    GetMode,
    SetMode(String),
    SendKey {
        scope: InjectScope,
        /// Simulated source device name; matches `device:` keymap conditions.
        device: Option<String>,
        combos: Vec<Combo>,
        phases: KeyPhases,
    },
    Type {
        text: String,
        layout: Option<String>,
        variant: Option<String>,
        method: Option<Vec<TypingMethod>>,
    },
    Action(Action),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reply(String);

impl Reply {
    pub fn ok() -> Self {
        Self("ok\n".to_string())
    }
    // Mode and errors may come from multiline config/parser diagnostics.
    pub fn msg(msg: &str) -> Self {
        Self(format!("{}\n", escape_reply_text(msg)))
    }
    pub fn err(err: &str) -> Self {
        Self(format!("err {}\n", escape_reply_text(&err)))
    }
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl Into<IpcCommand> for Reply {
    fn into(self) -> IpcCommand {
        IpcCommand::Reply(self)
    }
}

/// Keep free-form reply text (`MODE` and `REASON`) on a single line.
/// Backslashes are escaped first, so a literal `\n` stays `\\n` instead of
/// looking like the line break that terminates the reply.
fn escape_reply_text(text: &str) -> String {
    text.replace('\\', "\\\\").replace('\r', "\\r").replace('\n', "\\n")
}

fn valid_mode_name(mode: &str) -> bool {
    !mode.is_empty()
        && mode.len() <= MAX_MODE_LEN
        && mode.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The part of a serde_json error after the line/column suffix; requests are
/// always single lines, so those positions carry no information.
fn describe_parse_error(err: serde_json::Error) -> Reply {
    let message = err.to_string();
    match message.find(" at line ") {
        Some(pos) => Reply::err(&message[..pos]),
        None => Reply::err(&message),
    }
}

/// Pure command handling, testable without a socket.
/// Returns the command to apply in the main loop (if any) and the reply.
pub fn prepare_command(line: &str, inject_enabled: bool, config: &Config) -> Result<IpcCommand, Reply> {
    let request: ClientCommand = serde_json::from_str(line).map_err(describe_parse_error)?;
    // Check permission
    match &request {
        ClientCommand::Ping | ClientCommand::GetMode | ClientCommand::SetMode { .. } => {}
        ClientCommand::Key { .. }
        | ClientCommand::Keydown { .. }
        | ClientCommand::Keyup { .. }
        | ClientCommand::Sleep { .. }
        | ClientCommand::Click { .. }
        | ClientCommand::Wheel { .. }
        | ClientCommand::Hwheel { .. }
        | ClientCommand::Mousemove { .. }
        | ClientCommand::Paste { .. }
        | ClientCommand::Type { .. } => {
            if !inject_enabled {
                return Ok(Reply::err("injection disabled").into());
            }
        }
    };
    match request {
        ClientCommand::Ping => Ok(Reply::msg("pong").into()),
        ClientCommand::GetMode => Ok(IpcCommand::GetMode),
        ClientCommand::SetMode { mode } => {
            if !valid_mode_name(&mode) {
                return Ok(Reply::err("invalid mode name").into());
            }
            Ok(IpcCommand::SetMode(mode))
        }
        ClientCommand::Key { scope, device, combos } => Ok(parse_key_request(scope, device, &combos, KeyPhases::Tap)),
        ClientCommand::Keydown { scope, device, combos } => {
            Ok(parse_key_request(scope, device, &combos, KeyPhases::Down))
        }
        ClientCommand::Keyup { scope, device, combos } => Ok(parse_key_request(scope, device, &combos, KeyPhases::Up)),
        ClientCommand::Sleep { milliseconds } => {
            if !(1..=MAX_SLEEP_MS).contains(&milliseconds) {
                return Ok(Reply::err(&format!("sleep takes 1..={MAX_SLEEP_MS} milliseconds")).into());
            }
            Ok(IpcCommand::Action(Action::Delay(Duration::from_millis(milliseconds))))
        }
        ClientCommand::Click { buttons } => {
            if buttons.is_empty() {
                return Ok(Reply::err("click requires a button (left/middle/right)").into());
            }
            let mut combos = Vec::with_capacity(buttons.len());
            for button in buttons {
                let key = match button.as_str() {
                    "left" | "1" => Key::BTN_LEFT,
                    "middle" | "2" => Key::BTN_MIDDLE,
                    "right" | "3" => Key::BTN_RIGHT,
                    _ => return Ok(Reply::err(&format!("unknown button: {button} (left/middle/right)")).into()),
                };
                combos.push(Combo { modifiers: vec![], key });
            }
            Ok(IpcCommand::SendKey {
                scope: InjectScope::Raw,
                device: None,
                combos,
                phases: KeyPhases::Tap,
            })
        }
        ClientCommand::Wheel { amount } => {
            // Without `enable_wheel` the output device has no REL_WHEEL/HWHEEL
            // axis, and emitting an unregistered axis is silently dropped by
            // the kernel. Fail loudly instead of replying `ok` for no effect.
            if !config.enable_wheel {
                Ok(Reply::err("wheel events are disabled (set `enable_wheel: true` to inject them)").into())
            } else {
                Ok(IpcCommand::Action(Action::RelativeEvent(RelativeEvent::new_with(
                    RelativeAxisCode::REL_WHEEL.0,
                    amount,
                ))))
            }
        }
        ClientCommand::Hwheel { amount } => {
            if !config.enable_wheel {
                Ok(Reply::err("wheel events are disabled (set `enable_wheel: true` to inject them)").into())
            } else {
                Ok(IpcCommand::Action(Action::RelativeEvent(RelativeEvent::new_with(
                    RelativeAxisCode::REL_HWHEEL.0,
                    amount,
                ))))
            }
        }
        ClientCommand::Mousemove { x, y } => Ok(IpcCommand::Action(Action::MouseMovementEventCollection(vec![
            RelativeEvent::new_with(RelativeAxisCode::REL_X.0, x),
            RelativeEvent::new_with(RelativeAxisCode::REL_Y.0, y),
        ]))),
        ClientCommand::Paste {
            text,
            paste,
            restore,
            stdin,
        } => {
            debug_assert!(!stdin);
            let text = text.join(" ");
            if text.is_empty() {
                return Ok(Reply::err("paste requires text").into());
            }
            let combo = match paste.as_deref() {
                None => Combo {
                    modifiers: vec![Key::KEY_LEFTCTRL],
                    key: Key::KEY_V,
                },
                Some(combo) => match Combo::parse(combo) {
                    Ok(combo) => combo,
                    Err(err) => {
                        return Ok(Reply::err(&format!("invalid paste combo: {err}")).into());
                    }
                },
            };
            Ok(IpcCommand::Action(Action::Paste { text, combo, restore }))
        }
        ClientCommand::Type {
            text,
            layout,
            variant,
            method,
            stdin,
        } => {
            debug_assert!(!stdin);
            if !crate::typist::AVAILABLE {
                return Ok(Reply::err("type support is not compiled in (build with `--features ipc-type`)").into());
            }
            let text = text.join(" ");
            if text.is_empty() {
                return Ok(Reply::err("type requires text").into());
            }
            if text.chars().count() > MAX_TYPE_CHARS {
                return Ok(Reply::err(&format!("text too long (max {MAX_TYPE_CHARS} characters)")).into());
            }
            Ok(IpcCommand::Type {
                layout,
                variant,
                method,
                text,
            })
        }
    }
}

/// Validate the shared fields of `key`/`keydown`/`keyup`.
fn parse_key_request(
    scope: Option<InjectScope>,
    device: Option<String>,
    combos: &[String],
    phases: KeyPhases,
) -> IpcCommand {
    if combos.is_empty() {
        return Reply::err("missing combos").into();
    }
    if let Some(device) = &device {
        if device.len() > MAX_MODE_LEN {
            return Reply::err("device name too long").into();
        }
    }
    let mut parsed = Vec::new();
    for combo in combos {
        match Combo::parse_with_repeat(combo) {
            Ok(combos) => parsed.extend(combos),
            Err(err) => return Reply::err(&err).into(),
        };
    }
    if parsed.len() > MAX_COMBOS {
        return Reply::err(&format!("too many combos (max {MAX_COMBOS})")).into();
    }
    IpcCommand::SendKey {
        scope: scope.unwrap_or(InjectScope::Raw),
        device,
        combos: parsed,
        phases,
    }
}
