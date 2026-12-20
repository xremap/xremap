use crate::action::Action;
use crate::client_mode::{ClientCommand, InjectScope, TypingMethod};
use crate::config::key::parse_key;
use crate::config::key_aliases::pre_load_key_aliases;
use crate::config::key_combo::parse_modifier_alias;
use crate::config::ConfigFiletype;
use crate::device::InputDeviceInfo;
use crate::event::{Event, KeyEvent, KeyValue, RelativeEvent};
use evdev::{KeyCode as Key, RelativeAxisCode};
use std::rc::Rc;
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

/// Parse one combo part as a modifier, reusing the config parser: the same
/// aliases (S/C/A/M/SUPER/WIN/..., case-insensitive) and exact keys
/// (KEY_RIGHTALT, CODE_...) as `modmap`/`keymap` source modifiers.
fn parse_combo_modifier(part: &str) -> Option<Key> {
    parse_modifier_alias(part)
        .map(|modifier| modifier.to_key())
        .or_else(|| parse_key(part).ok())
}

/// Split a key-combo string on `+` or `-`. Both are accepted as separators:
/// config files traditionally use `-` (e.g. `ctrl-a`), the IPC uses `+`
/// (e.g. `ctrl+a`). Key names contain neither character, so the two
/// separators are unambiguous.
pub fn split_key_combo(input: &str) -> Vec<&str> {
    input.split(['+', '-']).collect()
}

impl Combo {
    /// `ctrl+shift+a` → modifiers [LCTRL, LSHIFT], key A. The config `-`
    /// separator is accepted too (`ctrl-shift-a`). Key names go through
    /// the same `parse_key` used by the config (F13, KEY_F13, CODE_191, ...).
    /// A lone modifier name (`shift`) is the left-hand key, so `keydown shift`
    /// can hold a modifier that survives across commands.
    pub fn parse(input: &str) -> Result<Combo, String> {
        pre_load_key_aliases("", ConfigFiletype::Yaml).map_err(|err| err.to_string())?;
        let parts: Vec<&str> = split_key_combo(input);
        let (key_part, modifier_parts) = parts.split_last().ok_or("empty combo")?;
        let mut modifiers = Vec::new();
        for part in modifier_parts {
            let key = parse_combo_modifier(part).ok_or_else(|| format!("unknown modifier: {part}"))?;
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
    pub fn parse_with_repeat(input: &str) -> Result<Vec<Combo>, String> {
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
        let combo = Combo::parse(base)?;
        Ok(vec![combo; repeat])
    }

    /// Modifier presses, key press/release, modifier releases in reverse order.
    /// `down`/`up` select which halves are produced (keydown/keyup commands).
    pub fn to_actions(&self, phases: KeyPhases) -> Vec<Action> {
        self.to_event_pairs(phases)
            .into_iter()
            .map(|(key, value)| Action::KeyEvent(KeyEvent::new(key, value)))
            .collect()
    }

    /// Same sequence as `to_actions`, but as pipeline events for scopes that
    /// go through EventHandler. `device` is the synthetic IPC device identity.
    pub fn to_events(&self, device: Rc<InputDeviceInfo>, phases: KeyPhases) -> Vec<Event> {
        self.to_event_pairs(phases)
            .into_iter()
            .map(|(key, value)| Event::Key(device.clone(), KeyEvent::new(key, value)))
            .collect()
    }

    fn to_event_pairs(&self, phases: KeyPhases) -> Vec<(Key, KeyValue)> {
        let mut pairs = Vec::with_capacity(self.modifiers.len() * 2 + 2);
        if phases == KeyPhases::Tap || phases == KeyPhases::Down {
            for modifier in &self.modifiers {
                pairs.push((*modifier, KeyValue::Press));
            }
            pairs.push((self.key, KeyValue::Press));
        }
        if phases == KeyPhases::Tap || phases == KeyPhases::Up {
            pairs.push((self.key, KeyValue::Release));
            for modifier in self.modifiers.iter().rev() {
                pairs.push((*modifier, KeyValue::Release));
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
    SetMode(String),
    SendKey {
        scope: InjectScope,
        /// Simulated source device name; matches `device:` keymap conditions.
        device: Option<String>,
        combos: Vec<Combo>,
        phases: KeyPhases,
    },
    /// Put text on the clipboard and send a paste combo.
    Paste {
        text: String,
        paste: Combo,
        /// Restore the previous clipboard contents afterwards.
        restore: bool,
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
pub enum Reply {
    Ok,
    Mode(String),
    Pong,
    Err(String),
}

impl Reply {
    pub fn encode(&self) -> String {
        match self {
            Reply::Ok => "ok\n".to_string(),
            // Config/keymap modes need not satisfy the IPC set-mode syntax.
            // The mode name is the whole reply; clients tell replies apart by
            // order, and a failure is any line starting with `err`.
            Reply::Mode(mode) => format!("{}\n", escape_reply_text(mode)),
            Reply::Pong => "pong\n".to_string(),
            // Errors may come from multiline config/parser diagnostics.
            Reply::Err(reason) => format!("err {}\n", escape_reply_text(reason)),
        }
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
fn describe_parse_error(err: serde_json::Error) -> String {
    let message = err.to_string();
    match message.find(" at line ") {
        Some(pos) => message[..pos].to_string(),
        None => message,
    }
}

fn injection_disabled() -> (Option<IpcCommand>, Reply) {
    (None, Reply::Err("injection disabled".into()))
}

/// Pure command handling, testable without a socket.
/// Returns the command to apply in the main loop (if any) and the reply.
pub fn handle_command(
    line: &str,
    current_mode: &str,
    inject_enabled: bool,
    enable_wheel: bool,
) -> (Option<IpcCommand>, Reply) {
    let request: ClientCommand = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(err) => return (None, Reply::Err(describe_parse_error(err))),
    };
    match request {
        ClientCommand::Ping => (None, Reply::Pong),
        ClientCommand::GetMode => (None, Reply::Mode(current_mode.to_string())),
        ClientCommand::SetMode { mode } => {
            if !valid_mode_name(&mode) {
                return (None, Reply::Err("invalid mode name".to_string()));
            }
            (Some(IpcCommand::SetMode(mode)), Reply::Ok)
        }
        ClientCommand::Key { scope, device, combos } => {
            if !inject_enabled {
                return injection_disabled();
            }
            match parse_key_request(scope, device, &combos, KeyPhases::Tap) {
                Ok(command) => (Some(command), Reply::Ok),
                Err(reason) => (None, Reply::Err(reason)),
            }
        }
        ClientCommand::Keydown { scope, device, combos } => {
            if !inject_enabled {
                return injection_disabled();
            }
            match parse_key_request(scope, device, &combos, KeyPhases::Down) {
                Ok(command) => (Some(command), Reply::Ok),
                Err(reason) => (None, Reply::Err(reason)),
            }
        }
        ClientCommand::Keyup { scope, device, combos } => {
            if !inject_enabled {
                return injection_disabled();
            }
            match parse_key_request(scope, device, &combos, KeyPhases::Up) {
                Ok(command) => (Some(command), Reply::Ok),
                Err(reason) => (None, Reply::Err(reason)),
            }
        }
        ClientCommand::Sleep { milliseconds } => {
            if !inject_enabled {
                return injection_disabled();
            }
            if !(1..=MAX_SLEEP_MS).contains(&milliseconds) {
                return (None, Reply::Err(format!("sleep takes 1..={MAX_SLEEP_MS} milliseconds")));
            }
            (Some(IpcCommand::Action(Action::Delay(Duration::from_millis(milliseconds)))), Reply::Ok)
        }
        ClientCommand::Click { buttons } => {
            if !inject_enabled {
                return injection_disabled();
            }
            match parse_click_request(&buttons) {
                Ok(command) => (Some(command), Reply::Ok),
                Err(reason) => (None, Reply::Err(reason)),
            }
        }
        ClientCommand::Wheel { amount } => {
            if !inject_enabled {
                return injection_disabled();
            }
            // Without `enable_wheel` the output device has no REL_WHEEL/HWHEEL
            // axis, and emitting an unregistered axis is silently dropped by
            // the kernel. Fail loudly instead of replying `ok` for no effect.
            if !enable_wheel {
                return (
                    None,
                    Reply::Err("wheel events are disabled (set `enable_wheel: true` to inject them)".into()),
                );
            }
            (
                Some(IpcCommand::Action(Action::RelativeEvent(RelativeEvent::new_with(
                    RelativeAxisCode::REL_WHEEL.0,
                    amount,
                )))),
                Reply::Ok,
            )
        }
        ClientCommand::Hwheel { amount } => {
            if !inject_enabled {
                return injection_disabled();
            }
            if !enable_wheel {
                return (
                    None,
                    Reply::Err("wheel events are disabled (set `enable_wheel: true` to inject them)".into()),
                );
            }
            (
                Some(IpcCommand::Action(Action::RelativeEvent(RelativeEvent::new_with(
                    RelativeAxisCode::REL_HWHEEL.0,
                    amount,
                )))),
                Reply::Ok,
            )
        }
        ClientCommand::Mousemove { x, y } => {
            if !inject_enabled {
                return injection_disabled();
            }
            (
                Some(IpcCommand::Action(Action::MouseMovementEventCollection(vec![
                    RelativeEvent::new_with(RelativeAxisCode::REL_X.0, x),
                    RelativeEvent::new_with(RelativeAxisCode::REL_Y.0, y),
                ]))),
                Reply::Ok,
            )
        }
        ClientCommand::Paste {
            text,
            paste,
            restore,
            stdin: _,
        } => {
            if !inject_enabled {
                return injection_disabled();
            }
            let text = text.join(" ");
            if text.is_empty() {
                return (None, Reply::Err("paste requires text".into()));
            }
            let parsed = match paste.as_deref() {
                None => Ok(Combo {
                    modifiers: vec![Key::KEY_LEFTCTRL],
                    key: Key::KEY_V,
                }),
                Some(combo) => Combo::parse(combo).map_err(|err| format!("invalid paste combo: {err}")),
            };
            match parsed {
                Ok(paste) => (Some(IpcCommand::Paste { text, paste, restore }), Reply::Ok),
                Err(reason) => (None, Reply::Err(reason)),
            }
        }
        ClientCommand::Type {
            text,
            layout,
            variant,
            method,
            stdin: _,
        } => {
            if !inject_enabled {
                return injection_disabled();
            }
            match parse_type_request(text, layout, variant, method) {
                Ok(command) => (Some(command), Reply::Ok),
                Err(reason) => (None, Reply::Err(reason)),
            }
        }
    }
}

/// Validate the shared fields of `key`/`keydown`/`keyup`.
fn parse_key_request(
    scope: Option<InjectScope>,
    device: Option<String>,
    combos: &[String],
    phases: KeyPhases,
) -> Result<IpcCommand, String> {
    if combos.is_empty() {
        return Err("missing combos".to_string());
    }
    if let Some(device) = &device {
        if device.len() > MAX_MODE_LEN {
            return Err("device name too long".to_string());
        }
    }
    let mut parsed = Vec::new();
    for combo in combos {
        parsed.extend(Combo::parse_with_repeat(combo)?);
    }
    if parsed.len() > MAX_COMBOS {
        return Err(format!("too many combos (max {MAX_COMBOS})"));
    }
    Ok(IpcCommand::SendKey {
        scope: scope.unwrap_or(InjectScope::Raw),
        device,
        combos: parsed,
        phases,
    })
}

/// `click` — button names map to the evdev BTN_* keys, so the command is a
/// plain raw `key` tap and reuses the SendKey execution path.
fn parse_click_request(buttons: &[String]) -> Result<IpcCommand, String> {
    if buttons.is_empty() {
        return Err("click requires a button (left/middle/right)".to_string());
    }
    let mut combos = Vec::with_capacity(buttons.len());
    for button in buttons {
        let key = match button.as_str() {
            "left" | "1" => Key::BTN_LEFT,
            "middle" | "2" => Key::BTN_MIDDLE,
            "right" | "3" => Key::BTN_RIGHT,
            _ => return Err(format!("unknown button: {button} (left/middle/right)")),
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

/// `type` — resolve text to combos with the typist. All fields arrive
/// validated by serde; the domain checks live here.
fn parse_type_request(
    text: Vec<String>,
    layout: Option<String>,
    variant: Option<String>,
    method: Option<Vec<TypingMethod>>,
) -> Result<IpcCommand, String> {
    if !crate::typist::AVAILABLE {
        return Err("type support is not compiled in (build with `--features ipc-type`)".to_string());
    }
    let text = text.join(" ");
    if text.is_empty() {
        return Err("type requires text".to_string());
    }
    if text.chars().count() > MAX_TYPE_CHARS {
        return Err(format!("text too long (max {MAX_TYPE_CHARS} characters)"));
    }
    Ok(IpcCommand::Type {
        layout,
        variant,
        method,
        text,
    })
}
