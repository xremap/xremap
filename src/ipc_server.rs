#[cfg(any(target_os = "linux", target_os = "android"))]
use nix::sys::socket::sockopt::PeerCredentials;
use nix::sys::socket::{connect, socket, AddressFamily, SockFlag, SockType, UnixAddr};
use nix::sys::time::{TimeVal, TimeValLike};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::action::Action;
use crate::client_mode::{ClientCommand, TypingMethod};
use crate::config::key::parse_key;
use crate::config::key_aliases::pre_load_key_aliases;
use crate::config::key_combo::parse_modifier_alias;
use crate::config::ConfigFiletype;
use crate::device::InputDeviceInfo;
use crate::event::{Event, KeyEvent, KeyValue, RelativeEvent};
use evdev::{KeyCode as Key, RelativeAxisCode};
use std::rc::Rc;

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

pub const MAX_LINE_LEN: usize = 16384;
const MAX_MODE_LEN: usize = 64;
const MAX_COMBOS: usize = 16;
const MAX_TYPE_CHARS: usize = 4096;
const MAX_SLEEP_MS: u64 = 5000;
const MAX_CONNECTIONS: usize = 64;
const ACCEPT_BACKOFF: Duration = Duration::from_millis(500);

/// Whether injected keys bypass remapping or go through it.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum InjectScope {
    /// Straight to the app; no rule applies. Same semantics as dotool.
    Raw,
    /// Through the normal remapping pipeline (experimental_map → modmap →
    /// keymap), exactly like a physical key. Whether rules apply is still
    /// controllable with `mode`, `device:` and the usual conditions.
    Remap,
}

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
    input.split(|c| c == '+' || c == '-').collect()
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
            .map(|(key, value)| Event::KeyEvent(device.clone(), KeyEvent::new(key, value)))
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

// ── Transport ───────────────────────────────────────────────────────────────

/// Default socket location: $XDG_RUNTIME_DIR (per-user, 0700), with a
/// uid-suffixed temp dir fallback.
pub fn default_socket_path() -> PathBuf {
    if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
        if !dir.is_empty() {
            return Path::new(&dir).join("xremap.sock");
        }
    }
    let uid = nix::unistd::getuid();
    std::env::temp_dir().join(format!("xremap-{uid}.sock"))
}

/// Unparsed lines from one connection. Parsing and execution belong to the
/// main loop: a later line must observe the effects of an earlier command.
/// The cloned stream keeps the connection usable even when a config reload
/// replaces the listener.
pub struct IpcBatch {
    pub lines: Vec<Result<String, String>>,
    stream: UnixStream,
    close_after_reply: bool,
}

impl IpcBatch {
    pub fn reply(&mut self, reply: &Reply) -> std::io::Result<()> {
        let result = self.stream.write_all(reply.encode().as_bytes());
        if result.is_err() {
            // Do not leave a partially written reply on a reusable connection.
            let _ = self.stream.shutdown(std::net::Shutdown::Both);
        }
        result
    }
}

impl Drop for IpcBatch {
    fn drop(&mut self) {
        if self.close_after_reply {
            let _ = self.stream.shutdown(std::net::Shutdown::Both);
        }
    }
}

pub struct IpcServer {
    listener: UnixListener,
    path: PathBuf,
    identity: (u64, u64, i64, i64),
    accept_retry_at: Option<Instant>,
    connections: HashMap<RawFd, UnixStream>,
    buffers: HashMap<RawFd, Vec<u8>>,
}

fn socket_identity(meta: &std::fs::Metadata) -> (u64, u64, i64, i64) {
    (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
}

/// Never unlink an ordinary file, symlink, foreign socket, or live listener.
fn remove_stale_socket(path: &Path) -> anyhow::Result<()> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err.into()),
    };
    anyhow::ensure!(meta.file_type().is_socket(), "IPC path already exists and is not a socket: {}", path.display());
    anyhow::ensure!(
        meta.uid() == nix::unistd::geteuid().as_raw(),
        "IPC socket belongs to another user: {}",
        path.display()
    );
    let probe = socket(AddressFamily::Unix, SockType::Stream, SockFlag::SOCK_NONBLOCK, None)?;
    match connect(probe.as_raw_fd(), &UnixAddr::new(path)?) {
        Err(nix::errno::Errno::ECONNREFUSED) => {
            let current = std::fs::symlink_metadata(path)?;
            anyhow::ensure!(
                socket_identity(&current) == socket_identity(&meta),
                "IPC socket changed while checking ownership"
            );
            std::fs::remove_file(path)?;
            Ok(())
        }
        Err(nix::errno::Errno::ENOENT) => Ok(()),
        _ => anyhow::bail!("IPC socket is in use or cannot be safely removed: {}", path.display()),
    }
}

impl IpcServer {
    pub fn new(path: &Path) -> anyhow::Result<Self> {
        remove_stale_socket(path)?;
        let listener = UnixListener::bind(path)?;
        // The socket is owner-only; connection peers are additionally checked
        // with SO_PEERCRED.
        std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        anyhow::ensure!(
            (listener.as_raw_fd() as usize) < nix::sys::select::FD_SETSIZE,
            "IPC listener fd exceeds select limit"
        );
        let identity = socket_identity(&std::fs::symlink_metadata(path)?);
        Ok(Self {
            listener,
            path: path.to_path_buf(),
            identity,
            accept_retry_at: None,
            connections: HashMap::new(),
            buffers: HashMap::new(),
        })
    }

    /// All fds the server wants select(2)ed on: the listener plus connections.
    pub fn fds(&self) -> impl Iterator<Item = BorrowedFd<'_>> {
        std::iter::once(self.listener.as_fd())
            .filter(|_| self.accept_retry_delay().is_none())
            .chain(self.connections.values().map(AsFd::as_fd))
    }

    /// Wake select when accept can be retried; a resource error must not cause
    /// a hot readable-listener loop or prevent physical input processing.
    /// Snapshot the retry delay before collecting fds, so an expiring backoff
    /// cannot leave a select call with neither a listener nor a wakeup timeout.
    pub fn accept_retry_delay(&self) -> Option<TimeVal> {
        self.accept_retry_at
            .and_then(|at| at.checked_duration_since(Instant::now()))
            .map(|delay| TimeVal::microseconds(delay.as_micros() as i64))
    }

    fn check_peer(stream: &UnixStream) -> anyhow::Result<()> {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            let cred = nix::sys::socket::getsockopt(&stream, PeerCredentials)?;
            let euid = nix::unistd::getuid();
            // A root peer is always accepted. Otherwise the peer must run as
            // the same user as xremap. When xremap itself runs as root this
            // comparison admits every uid, so access control then rests on the
            // socket's 0600 mode and its parent directory, not on peer
            // credentials.
            if cred.uid() != 0 && euid.as_raw() != 0 && cred.uid() != euid.as_raw() {
                anyhow::bail!("rejected peer uid {}", cred.uid());
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        {
            // No SO_PEERCRED here: access is restricted by the 0600 socket.
            let _ = stream;
        }
        Ok(())
    }

    /// Read and frame lines without parsing them or acknowledging execution.
    /// Each caller must execute a line before parsing/replying to the next.
    pub fn handle_readable(&mut self, fd: RawFd) -> Option<IpcBatch> {
        if fd == self.listener.as_raw_fd() {
            self.accept();
            return None;
        }
        let stream = self.connections.get_mut(&fd)?;
        let mut chunk = [0u8; 4096];
        let n = match stream.read(&mut chunk) {
            Ok(0) => {
                self.drop_connection(fd);
                return None;
            }
            Ok(n) => n,
            Err(err) if matches!(err.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) => {
                return None;
            }
            Err(err) => {
                eprintln!("xremap ipc: connection read failed: {err}");
                self.drop_connection(fd);
                return None;
            }
        };
        let reply_stream = match stream.try_clone() {
            Ok(stream) => stream,
            Err(err) => {
                eprintln!("xremap ipc: failed to retain reply stream: {err}");
                self.drop_connection(fd);
                return None;
            }
        };
        self.buffers.entry(fd).or_default().extend_from_slice(&chunk[..n]);
        let buffer = self.buffers.get_mut(&fd).unwrap();
        let mut lines = Vec::new();
        let mut close_after_reply = false;
        while let Some(pos) = buffer.iter().position(|&b| b == b'\n') {
            if pos > MAX_LINE_LEN {
                lines.push(Err("line too long".to_string()));
                close_after_reply = true;
                break;
            }
            let mut line: Vec<u8> = buffer.drain(..=pos).collect();
            line.pop();
            lines.push(String::from_utf8(line).map_err(|_| "invalid UTF-8".to_string()));
        }
        if !close_after_reply && buffer.len() > MAX_LINE_LEN {
            lines.push(Err("line too long".to_string()));
            close_after_reply = true;
        }
        if close_after_reply {
            self.drop_connection(fd);
        }
        if lines.is_empty() {
            None
        } else {
            Some(IpcBatch {
                lines,
                stream: reply_stream,
                close_after_reply,
            })
        }
    }

    fn accept(&mut self) {
        self.accept_retry_at = None;

        match self.listener.accept() {
            Ok((stream, _)) => {
                if self.connections.len() >= MAX_CONNECTIONS
                    || (stream.as_raw_fd() as usize) >= nix::sys::select::FD_SETSIZE
                {
                    return;
                }
                if let Err(err) = Self::check_peer(&stream) {
                    eprintln!("xremap ipc: {err}");
                    return;
                }
                if let Err(err) = stream.set_nonblocking(true) {
                    eprintln!("xremap ipc: failed to configure connection: {err}");
                    return;
                }
                self.buffers.insert(stream.as_raw_fd(), Vec::new());
                self.connections.insert(stream.as_raw_fd(), stream);
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(err) => {
                eprintln!("xremap ipc: accept failed, will retry: {err}");
                self.accept_retry_at = Some(Instant::now() + ACCEPT_BACKOFF);
            }
        }
    }

    fn drop_connection(&mut self, fd: RawFd) {
        self.connections.remove(&fd);
        self.buffers.remove(&fd);
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        if let Ok(meta) = std::fs::symlink_metadata(&self.path) {
            if meta.file_type().is_socket() && socket_identity(&meta) == self.identity {
                let _ = std::fs::remove_file(&self.path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct SocketDir(PathBuf);

    impl SocketDir {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("xremap-socket-{}-{:x}", std::process::id(), fastrand::u64(..)));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for SocketDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn live_socket_is_not_unlinked() {
        let dir = SocketDir::new();
        let path = dir.0.join("control.sock");
        let _server = IpcServer::new(&path).unwrap();
        assert!(IpcServer::new(&path).is_err());
        assert!(UnixStream::connect(&path).is_ok());
    }

    #[test]
    fn ordinary_file_is_not_unlinked() {
        let dir = SocketDir::new();
        let path = dir.0.join("control.sock");
        std::fs::write(&path, "keep this file").unwrap();
        assert!(IpcServer::new(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "keep this file");
    }

    #[test]
    fn stale_owned_socket_can_be_replaced() {
        let dir = SocketDir::new();
        let path = dir.0.join("stale.sock");
        drop(UnixListener::bind(&path).unwrap());
        let server = IpcServer::new(&path).unwrap();
        assert!(UnixStream::connect(&path).is_ok());
        drop(server);
        assert!(!path.exists());
    }

    #[test]
    fn drop_leaves_a_replaced_path_alone() {
        let dir = SocketDir::new();
        let path = dir.0.join("control.sock");
        let server = IpcServer::new(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, "replacement").unwrap();
        drop(server);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "replacement");
    }
}
