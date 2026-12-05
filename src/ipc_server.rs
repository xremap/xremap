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
use crate::client_mode::ClientCommand;
use crate::config::key::parse_key;
use crate::config::key_aliases::pre_load_key_aliases;
use crate::config::key_combo::parse_modifier_alias;
use crate::config::ConfigFiletype;
use crate::device::InputDeviceInfo;
use crate::event::{Event, KeyEvent, KeyValue};
use crate::typist::{TextMethod, Typist};
use evdev::KeyCode as Key;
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
//   {"command":"sleep","milliseconds":100}
//       Pause command processing for 1..=5000 ms.
//   {"command":"type","text":"hi","layout":"us","variant":"","method":"auto",
//    "paste":"ctrl+v","restore":false}
//       Type text through the layout (requires the `ipc-type` feature);
//       `method` is auto/layout/unicode/clipboard (clipboard pastes via
//       `paste`, restoring with `restore`).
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
    pub fn to_actions(&self, down: bool, up: bool) -> Vec<Action> {
        self.to_event_pairs(down, up)
            .into_iter()
            .map(|(key, value)| Action::KeyEvent(KeyEvent::new(key, value)))
            .collect()
    }

    /// Same sequence as `to_actions`, but as pipeline events for scopes that
    /// go through EventHandler. `device` is the synthetic IPC device identity.
    pub fn to_events(&self, device: Rc<InputDeviceInfo>, down: bool, up: bool) -> Vec<Event> {
        self.to_event_pairs(down, up)
            .into_iter()
            .map(|(key, value)| Event::KeyEvent(device.clone(), KeyEvent::new(key, value)))
            .collect()
    }

    fn to_event_pairs(&self, down: bool, up: bool) -> Vec<(Key, KeyValue)> {
        let mut pairs = Vec::with_capacity(self.modifiers.len() * 2 + 2);
        if down {
            for modifier in &self.modifiers {
                pairs.push((*modifier, KeyValue::Press));
            }
            pairs.push((self.key, KeyValue::Press));
        }
        if up {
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
#[derive(Debug, Clone, PartialEq)]
pub enum IpcCommand {
    SetMode(String),
    SendKey {
        scope: InjectScope,
        /// Simulated source device name; matches `device:` keymap conditions.
        device: Option<String>,
        combos: Vec<Combo>,
        phases: KeyPhases,
    },
    /// Pause command processing; maps to the existing Action::Delay.
    Sleep(std::time::Duration),
    /// Scroll by `amount` lines (REL_WHEEL) or columns (REL_HWHEEL).
    Wheel {
        horizontal: bool,
        amount: i32,
    },
    /// Move the pointer by x/y units, sent as one REL_X/REL_Y batch.
    MoveMouse {
        x: i32,
        y: i32,
    },
    /// Put text on the clipboard and send a paste keystroke.
    ClipboardPaste {
        text: String,
        paste: Combo,
        /// Restore the previous clipboard contents afterwards.
        restore: bool,
    },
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
    typist: &mut Typist,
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
            (Some(IpcCommand::Sleep(Duration::from_millis(milliseconds))), Reply::Ok)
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
            (
                Some(IpcCommand::Wheel {
                    horizontal: false,
                    amount,
                }),
                Reply::Ok,
            )
        }
        ClientCommand::Hwheel { amount } => {
            if !inject_enabled {
                return injection_disabled();
            }
            (
                Some(IpcCommand::Wheel {
                    horizontal: true,
                    amount,
                }),
                Reply::Ok,
            )
        }
        ClientCommand::Mousemove { x, y } => {
            if !inject_enabled {
                return injection_disabled();
            }
            (Some(IpcCommand::MoveMouse { x, y }), Reply::Ok)
        }
        ClientCommand::Type {
            text,
            layout,
            variant,
            method,
            paste,
            restore,
            stdin: _,
        } => {
            if !inject_enabled {
                return injection_disabled();
            }
            match parse_type_request(text, layout, variant, method, paste, restore, typist) {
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

/// `type` — resolve text to combos with the typist, or build a clipboard
/// paste. All fields arrive validated by serde; the domain checks live here.
fn parse_type_request(
    text: Vec<String>,
    layout: Option<String>,
    variant: Option<String>,
    method: Option<String>,
    paste: Option<String>,
    restore: bool,
    typist: &mut Typist,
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
    let method = match method.as_deref().map(TextMethod::parse) {
        None => TextMethod::Auto,
        Some(None) => {
            return Err("unknown method (expected auto, layout, unicode or clipboard)".to_string());
        }
        Some(Some(method)) => method,
    };
    if method == TextMethod::Clipboard {
        // Typing arbitrary Unicode needs the clipboard, and the paste
        // keystroke differs per application (Ctrl+V, Ctrl+Shift+V, C-y).
        let paste = match paste.as_deref() {
            None => Combo {
                modifiers: vec![Key::KEY_LEFTCTRL],
                key: Key::KEY_V,
            },
            Some(combo) => Combo::parse(combo).map_err(|err| format!("invalid paste combo: {err}"))?,
        };
        return Ok(IpcCommand::ClipboardPaste { text, paste, restore });
    }
    let combos: Vec<Combo> = typist
        .combos(layout.as_deref(), variant.as_deref(), method, &text)
        .map_err(|err| err.to_string())?
        .into_iter()
        .map(|combo| Combo {
            modifiers: combo.modifiers,
            key: combo.key,
        })
        .collect();
    Ok(IpcCommand::SendKey {
        scope: InjectScope::Raw,
        device: None,
        combos,
        phases: KeyPhases::Tap,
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

    fn cmd(line: &str, mode: &str, inject: bool) -> (Option<IpcCommand>, Reply) {
        handle_command(line, mode, inject, &mut Typist::new())
    }

    /// Build a one-line JSON request.
    fn request(command: &str, fields: &str) -> String {
        if fields.is_empty() {
            format!(r#"{{"command":"{command}"}}"#)
        } else {
            format!(r#"{{"command":"{command}",{fields}}}"#)
        }
    }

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

    #[test]
    fn framing_preserves_partial_lines_and_rejects_invalid_utf8() {
        let dir = SocketDir::new();
        let path = dir.0.join("control.sock");
        let mut server = IpcServer::new(&path).unwrap();
        let mut client = UnixStream::connect(&path).unwrap();
        server.accept();
        let fd = *server.connections.keys().next().unwrap();
        client.write_all(b"pi").unwrap();
        assert!(server.handle_readable(fd).is_none());
        client.write_all(b"ng\n\xff\nping\n").unwrap();
        let batch = server.handle_readable(fd).unwrap();
        assert_eq!(batch.lines, [Ok("ping".into()), Err("invalid UTF-8".into()), Ok("ping".into())]);
    }

    #[test]
    fn overlong_lines_are_replied_to_then_closed() {
        let dir = SocketDir::new();
        let path = dir.0.join("control.sock");
        let mut server = IpcServer::new(&path).unwrap();
        let mut client = UnixStream::connect(&path).unwrap();
        client.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        server.accept();
        let fd = *server.connections.keys().next().unwrap();
        client.write_all(&vec![b'a'; MAX_LINE_LEN + 1]).unwrap();
        client.write_all(b"\n").unwrap();
        // A read returns at most 4096 bytes, so a line above the cap spans
        // several reads; only the last one can report it as overlong.
        let mut batch = loop {
            if let Some(batch) = server.handle_readable(fd) {
                break batch;
            }
        };
        assert_eq!(batch.lines, [Err("line too long".into())]);
        batch.reply(&Reply::Err("line too long".into())).unwrap();
        drop(batch);
        let mut reply = String::new();
        client.read_to_string(&mut reply).unwrap();
        assert_eq!(reply, "err line too long\n");
    }

    #[test]
    fn ping() {
        assert_eq!(cmd(&request("ping", ""), "insert", false), (None, Reply::Pong));
    }

    #[test]
    fn get_mode() {
        assert_eq!(cmd(&request("get-mode", ""), "normal", false), (None, Reply::Mode("normal".into())));
    }

    #[test]
    fn set_mode() {
        assert_eq!(
            cmd(&request("set-mode", r#""mode":"normal""#), "insert", false),
            (Some(IpcCommand::SetMode("normal".into())), Reply::Ok)
        );
    }

    #[test]
    fn parse_errors_are_reported_as_err_replies() {
        for line in [
            "",
            "ping",
            "{}",
            "[]",
            "{not json}",
            r#"{"command":"explode"}"#,
            r#"{"command":"set-mode"}"#,
            r#"{"command":"set-mode","mode":"x","extra":1}"#,
            r#"{"command":"sleep"}"#,
        ] {
            assert!(matches!(cmd(line, "insert", false).1, Reply::Err(_)), "{line:?}");
        }
        // Line/column positions are stripped; the reason stays on one line.
        assert_eq!(
            cmd(r#"{"command":"explode"}"#, "insert", false).1,
            Reply::Err("unknown variant `explode`, expected one of `ping`, `get-mode`, `set-mode`, `key`, `keydown`, `keyup`, `sleep`, `click`, `wheel`, `hwheel`, `mousemove`, `type`".into())
        );
    }

    #[test]
    fn set_mode_rejects_bad_names() {
        for mode in ["", "with space", " Semi；colon", &"x".repeat(MAX_MODE_LEN + 1)] {
            let line = serde_json::json!({"command": "set-mode", "mode": mode}).to_string();
            assert_eq!(cmd(&line, "insert", false).1, Reply::Err("invalid mode name".into()), "{mode:?}");
        }
    }

    #[test]
    fn key_disabled_by_default() {
        assert_eq!(
            cmd(&request("key", r#""combos":["f13"]"#), "insert", false).1,
            Reply::Err("injection disabled".into())
        );
        assert_eq!(
            cmd(&request("sleep", r#""milliseconds":100"#), "insert", false).1,
            Reply::Err("injection disabled".into())
        );
    }

    #[test]
    fn key_single_combo_defaults_to_raw() {
        assert_eq!(
            cmd(&request("key", r#""combos":["f13"]"#), "insert", true),
            (
                Some(IpcCommand::SendKey {
                    scope: InjectScope::Raw,
                    device: None,
                    combos: vec![Combo {
                        modifiers: vec![],
                        key: Key::KEY_F13
                    }],
                    phases: KeyPhases::Tap,
                }),
                Reply::Ok
            )
        );
    }

    #[test]
    fn key_scope_and_multiple_combos() {
        assert_eq!(
            cmd(&request("key", r#""scope":"remap","combos":["ctrl+shift+a","f13"]"#), "insert", true),
            (
                Some(IpcCommand::SendKey {
                    scope: InjectScope::Remap,
                    device: None,
                    combos: vec![
                        Combo {
                            modifiers: vec![Key::KEY_LEFTCTRL, Key::KEY_LEFTSHIFT],
                            key: Key::KEY_A
                        },
                        Combo {
                            modifiers: vec![],
                            key: Key::KEY_F13
                        }
                    ],
                    phases: KeyPhases::Tap,
                }),
                Reply::Ok
            )
        );
        // Only raw and remap exist; removed entry-layer scopes are rejected.
        assert!(matches!(
            cmd(&request("key", r#""scope":"expmap","combos":["x"]"#), "insert", true).1,
            Reply::Err(_)
        ));
    }

    #[test]
    fn key_device_option() {
        assert_eq!(
            cmd(&request("key", r#""device":"my-kbd","combos":["f13"]"#), "insert", true),
            (
                Some(IpcCommand::SendKey {
                    scope: InjectScope::Raw,
                    device: Some("my-kbd".into()),
                    combos: vec![Combo {
                        modifiers: vec![],
                        key: Key::KEY_F13
                    }],
                    phases: KeyPhases::Tap,
                }),
                Reply::Ok
            )
        );
        assert_eq!(
            cmd(
                &request("key", &format!(r#""device":"{}","combos":["f13"]"#, "x".repeat(MAX_MODE_LEN + 1))),
                "insert",
                true
            )
            .1,
            Reply::Err("device name too long".into())
        );
    }

    #[test]
    fn key_missing_combos() {
        assert_eq!(cmd(&request("key", r#""combos":[]"#), "insert", true).1, Reply::Err("missing combos".into()));
        assert_eq!(cmd(&request("keydown", r#""combos":[]"#), "insert", true).1, Reply::Err("missing combos".into()));
        assert_eq!(cmd(&request("keyup", r#""combos":[]"#), "insert", true).1, Reply::Err("missing combos".into()));
    }

    #[test]
    fn key_repeat_suffix() {
        let down = || Combo {
            modifiers: vec![],
            key: Key::KEY_DOWN,
        };
        assert_eq!(
            cmd(&request("key", r#""combos":["Down*3"]"#), "insert", true),
            (
                Some(IpcCommand::SendKey {
                    scope: InjectScope::Raw,
                    device: None,
                    combos: vec![down(), down(), down()],
                    phases: KeyPhases::Tap,
                }),
                Reply::Ok
            )
        );
        assert_eq!(
            cmd(&request("key", r#""combos":["Down*0"]"#), "insert", true).1,
            Reply::Err("repeat count must be 1..=16".into())
        );
        assert_eq!(
            cmd(&request("key", r#""combos":["Down*17"]"#), "insert", true).1,
            Reply::Err("repeat count must be 1..=16".into())
        );
    }

    #[test]
    fn keydown_keyup_phases() {
        let combo = vec![Combo {
            modifiers: vec![],
            key: Key::KEY_F13,
        }];
        for (command, phases) in [("keydown", KeyPhases::Down), ("keyup", KeyPhases::Up)] {
            assert_eq!(
                cmd(&request(command, r#""combos":["f13"]"#), "insert", true),
                (
                    Some(IpcCommand::SendKey {
                        scope: InjectScope::Raw,
                        device: None,
                        combos: combo.clone(),
                        phases,
                    }),
                    Reply::Ok
                )
            );
        }
    }

    #[test]
    fn lone_modifier_combo_uses_the_left_key() {
        // `keydown shift` holds LEFTSHIFT until a matching `keyup shift`.
        assert_eq!(
            cmd(&request("keydown", r#""combos":["shift"]"#), "insert", true),
            (
                Some(IpcCommand::SendKey {
                    scope: InjectScope::Raw,
                    device: None,
                    combos: vec![Combo {
                        modifiers: vec![],
                        key: Key::KEY_LEFTSHIFT
                    }],
                    phases: KeyPhases::Down,
                }),
                Reply::Ok
            )
        );
        // Modifier names elsewhere still require an explicit left/right key.
        assert!(matches!(cmd(&request("key", r#""combos":["ctrl+shift"]"#), "insert", true).1, Reply::Err(_)));
    }

    #[test]
    fn key_down_up_actions_halves() {
        let combo = Combo::parse("ctrl+a").unwrap();
        let keys = |actions: Vec<Action>| -> Vec<(Key, KeyValue)> {
            actions
                .iter()
                .map(|a| match a {
                    Action::KeyEvent(e) => (e.key, e.value),
                    _ => panic!("unexpected"),
                })
                .collect()
        };
        assert_eq!(
            keys(combo.to_actions(true, false)),
            vec![(Key::KEY_LEFTCTRL, KeyValue::Press), (Key::KEY_A, KeyValue::Press)]
        );
        assert_eq!(
            keys(combo.to_actions(false, true)),
            vec![(Key::KEY_A, KeyValue::Release), (Key::KEY_LEFTCTRL, KeyValue::Release)]
        );
    }

    #[test]
    fn key_rejects_bad_combos() {
        for fields in [
            r#""combos":["foo+bar"]"#,
            r#""combos":["ctrl+"]"#,
            r#""combos":["warp"]"#,
        ] {
            let reply = cmd(&request("key", fields), "insert", true).1;
            assert!(matches!(reply, Reply::Err(_)), "{fields:?} → {reply:?}");
        }
    }

    #[test]
    fn combo_modifiers_reuse_the_config_parser() {
        // Same aliases and case-insensitivity as `modmap`/`keymap` sources.
        let combo = Combo::parse("S+a").unwrap();
        assert_eq!(combo.modifiers, vec![Key::KEY_LEFTSHIFT]);
        assert_eq!(combo.key, Key::KEY_A);
        assert_eq!(Combo::parse("super+f13").unwrap().modifiers, vec![Key::KEY_LEFTMETA]);
        assert_eq!(Combo::parse("control+alt+x").unwrap().modifiers, vec![Key::KEY_LEFTCTRL, Key::KEY_LEFTALT]);
        // Exact keys work too, and a lone alias is the left-hand key.
        assert_eq!(Combo::parse("KEY_RIGHTALT+x").unwrap().modifiers, vec![Key::KEY_RIGHTALT]);
        assert_eq!(Combo::parse("shift").unwrap().key, Key::KEY_LEFTSHIFT);
    }

    #[test]
    fn combo_accepts_config_dash_separator() {
        // The config `-` separator is accepted too, so IPC and config files
        // share the same combo notation.
        let combo = Combo::parse("ctrl-shift-a").unwrap();
        assert_eq!(combo.modifiers, vec![Key::KEY_LEFTCTRL, Key::KEY_LEFTSHIFT]);
        assert_eq!(combo.key, Key::KEY_A);
        assert_eq!(Combo::parse("super-f13").unwrap().modifiers, vec![Key::KEY_LEFTMETA]);
    }

    #[test]
    fn combo_to_actions_press_release_order() {
        let combo = Combo::parse("ctrl+a").unwrap();
        let actions = combo.to_actions(true, true);
        let keys: Vec<(Key, KeyValue)> = actions
            .iter()
            .map(|action| match action {
                Action::KeyEvent(event) => (event.key, event.value),
                _ => panic!("unexpected action"),
            })
            .collect();
        assert_eq!(
            keys,
            vec![
                (Key::KEY_LEFTCTRL, KeyValue::Press),
                (Key::KEY_A, KeyValue::Press),
                (Key::KEY_A, KeyValue::Release),
                (Key::KEY_LEFTCTRL, KeyValue::Release),
            ]
        );
    }

    #[test]
    fn click_command() {
        let raw = |combos| {
            Some(IpcCommand::SendKey {
                scope: InjectScope::Raw,
                device: None,
                combos,
                phases: KeyPhases::Tap,
            })
        };
        let button = |key| Combo { modifiers: vec![], key };
        assert_eq!(
            cmd(&request("click", r#""buttons":["left"]"#), "insert", true),
            (raw(vec![button(Key::BTN_LEFT)]), Reply::Ok)
        );
        assert_eq!(
            cmd(&request("click", r#""buttons":["left","middle","right"]"#), "insert", true),
            (raw(vec![button(Key::BTN_LEFT), button(Key::BTN_MIDDLE), button(Key::BTN_RIGHT)]), Reply::Ok)
        );
        // Numeric aliases and injection gating.
        assert_eq!(
            cmd(&request("click", r#""buttons":["3"]"#), "insert", true),
            (raw(vec![button(Key::BTN_RIGHT)]), Reply::Ok)
        );
        assert_eq!(
            cmd(&request("click", r#""buttons":["left"]"#), "insert", false).1,
            Reply::Err("injection disabled".into())
        );
        assert_eq!(
            cmd(&request("click", r#""buttons":["up"]"#), "insert", true).1,
            Reply::Err("unknown button: up (left/middle/right)".into())
        );
        assert_eq!(
            cmd(&request("click", r#""buttons":[]"#), "insert", true).1,
            Reply::Err("click requires a button (left/middle/right)".into())
        );
    }

    #[test]
    fn wheel_and_mousemove_commands() {
        assert_eq!(
            cmd(&request("wheel", r#""amount":-2"#), "insert", true),
            (
                Some(IpcCommand::Wheel {
                    horizontal: false,
                    amount: -2
                }),
                Reply::Ok
            )
        );
        assert_eq!(
            cmd(&request("hwheel", r#""amount":1"#), "insert", true),
            (
                Some(IpcCommand::Wheel {
                    horizontal: true,
                    amount: 1
                }),
                Reply::Ok
            )
        );
        assert_eq!(
            cmd(&request("mousemove", r#""x":4,"y":-4"#), "insert", true),
            (Some(IpcCommand::MoveMouse { x: 4, y: -4 }), Reply::Ok)
        );
        assert_eq!(cmd(&request("wheel", r#""amount":1"#), "insert", false).1, Reply::Err("injection disabled".into()));
        // serde reports missing/wrongly typed fields as err replies.
        assert!(matches!(cmd(&request("hwheel", ""), "insert", true).1, Reply::Err(_)));
        assert!(matches!(cmd(&request("mousemove", r#""x":1"#), "insert", true).1, Reply::Err(_)));
        assert!(matches!(cmd(&request("mousemove", r#""x":"a","y":2"#), "insert", true).1, Reply::Err(_)));
    }

    #[test]
    fn sleep_command() {
        assert_eq!(
            cmd(&request("sleep", r#""milliseconds":100"#), "insert", true),
            (Some(IpcCommand::Sleep(Duration::from_millis(100))), Reply::Ok)
        );
        assert_eq!(
            cmd(&request("sleep", r#""milliseconds":0"#), "insert", true).1,
            Reply::Err("sleep takes 1..=5000 milliseconds".into())
        );
        assert_eq!(
            cmd(&request("sleep", r#""milliseconds":5001"#), "insert", true).1,
            Reply::Err("sleep takes 1..=5000 milliseconds".into())
        );
    }

    #[test]
    fn unknown_and_empty() {
        assert!(matches!(cmd("explode", "insert", false).1, Reply::Err(_)));
        assert!(matches!(cmd("", "insert", false).1, Reply::Err(_)));
    }

    #[test]
    fn replies_encode_to_single_lines() {
        assert_eq!(Reply::Ok.encode(), "ok\n");
        assert_eq!(Reply::Mode("normal".into()).encode(), "normal\n");
        assert_eq!(Reply::Mode("one\\ntwo\nthree\rfour".into()).encode(), "one\\\\ntwo\\nthree\\rfour\n");
        assert_eq!(Reply::Pong.encode(), "pong\n");
        assert_eq!(Reply::Err("boom".into()).encode(), "err boom\n");
        assert_eq!(Reply::Err("one\ntwo\rthree".into()).encode(), "err one\\ntwo\\rthree\n");
        // Backslashes are escaped first, so escaped-looking input stays literal.
        assert_eq!(Reply::Err("bad \\n here".into()).encode(), "err bad \\\\n here\n");
        assert_eq!(Reply::Mode("win\\path".into()).encode(), "win\\\\path\n");
    }

    #[test]
    fn end_to_end_socket() {
        let dir = std::env::temp_dir().join(format!("xremap-ipc-test-{}", std::process::id()));
        let path = dir.join("test.sock");
        std::fs::create_dir_all(&dir).unwrap();
        let mut server = IpcServer::new(&path).unwrap();

        let mut client = UnixStream::connect(&path).unwrap();
        // Accept the connection, then find the server-side fd of the connection
        // (different from the client-side fd in this single-process test).
        server.handle_readable(server.listener.as_fd().as_raw_fd());
        let listener_fd = server.listener.as_fd().as_raw_fd();
        let conn_fd = server
            .fds()
            .map(|fd| fd.as_raw_fd())
            .find(|fd| *fd != listener_fd)
            .unwrap();

        client
            .write_all(
                b"{\"command\":\"set-mode\",\"mode\":\"normal\"}\n{\"command\":\"get-mode\"}\n{\"command\":\"ping\"}\n",
            )
            .unwrap();
        let mut batch = server.handle_readable(conn_fd).unwrap();
        // Framing must not acknowledge commands that have not executed yet.
        client.set_nonblocking(true).unwrap();
        let mut buf = [0u8; 64];
        assert_eq!(client.read(&mut buf).unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
        client.set_nonblocking(false).unwrap();

        let mut mode = "insert".to_string();
        for line in std::mem::take(&mut batch.lines) {
            let (command, reply) = cmd(&line.unwrap(), &mode, false);
            if let Some(IpcCommand::SetMode(new_mode)) = command {
                mode = new_mode;
            }
            batch.reply(&reply).unwrap();
        }
        let mut output = [0u8; 15];
        client.read_exact(&mut output).unwrap();
        assert_eq!(&output, b"ok\nnormal\npong\n");
        drop(batch);

        drop(client);
        drop(server);
        assert!(!path.exists(), "socket file should be removed on drop");
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    #[cfg(feature = "ipc-type")]
    fn type_requires_injection_enabled() {
        assert_eq!(
            cmd(&request("type", r#""text":"hello""#), "insert", false).1,
            Reply::Err("injection disabled".into())
        );
    }

    #[test]
    #[cfg(feature = "ipc-type")]
    fn type_requires_text() {
        assert_eq!(cmd(&request("type", r#""text":"""#), "insert", true).1, Reply::Err("type requires text".into()));
        assert!(
            matches!(cmd("{\"command\":\"type\"}", "insert", true).1, Reply::Err(_)),
            "missing text is a parse error"
        );
    }

    #[test]
    #[cfg(feature = "ipc-type")]
    fn type_rejects_long_text() {
        let text = "a".repeat(MAX_TYPE_CHARS + 1);
        assert_eq!(
            cmd(&request("type", &format!(r#""text":"{text}""#)), "insert", true).1,
            Reply::Err(format!("text too long (max {MAX_TYPE_CHARS} characters)"))
        );
    }

    #[test]
    #[cfg(feature = "ipc-type")]
    fn type_builds_raw_combos() {
        if !crate::typist::available() {
            return;
        }
        let (command, reply) = cmd(&request("type", r#""text":"aA","layout":"us""#), "insert", true);
        assert_eq!(reply, Reply::Ok);
        match command.unwrap() {
            IpcCommand::SendKey {
                scope,
                device,
                combos,
                phases,
            } => {
                assert_eq!(scope, InjectScope::Raw);
                assert_eq!(device, None);
                assert_eq!(phases, KeyPhases::Tap);
                assert_eq!(combos.len(), 2);
                assert_eq!(combos[0].key, Key::KEY_A);
                assert!(combos[0].modifiers.is_empty());
                assert_eq!(combos[1].key, Key::KEY_A);
                assert_eq!(combos[1].modifiers, vec![Key::KEY_LEFTSHIFT]);
            }
            other => panic!("expected SendKey, got {other:?}"),
        }
    }

    #[test]
    #[cfg(feature = "ipc-type")]
    fn type_reports_unsupported_character_with_layout_method() {
        if !crate::typist::available() {
            return;
        }
        let (command, reply) =
            cmd(&request("type", r#""text":"hej中","layout":"us","method":"layout""#), "insert", true);
        assert!(command.is_none());
        let Reply::Err(reason) = reply else {
            panic!("expected err")
        };
        assert!(reason.contains("not available on layout"), "{reason}");
    }

    #[test]
    #[cfg(feature = "ipc-type")]
    fn type_falls_back_to_unicode_by_default() {
        if !crate::typist::available() {
            return;
        }
        // 中 = U+4E2D → Ctrl+Shift+U 4 e 2 d Enter
        let (command, reply) = cmd(&request("type", r#""text":"中","layout":"us""#), "insert", true);
        assert_eq!(reply, Reply::Ok);
        let IpcCommand::SendKey { combos, .. } = command.unwrap() else {
            panic!()
        };
        assert_eq!(combos.len(), 6);
        assert_eq!(combos[0].modifiers, vec![Key::KEY_LEFTCTRL, Key::KEY_LEFTSHIFT]);
        assert_eq!(combos[0].key, Key::KEY_U);
        assert_eq!(combos[1].key, Key::KEY_4);
        assert_eq!(combos[5].key, Key::KEY_ENTER);
    }

    #[test]
    #[cfg(feature = "ipc-type")]
    fn type_method_option() {
        assert_eq!(
            cmd(&request("type", r#""text":"x","method":"bogus""#), "insert", true).1,
            Reply::Err("unknown method (expected auto, layout, unicode or clipboard)".into())
        );
    }

    #[test]
    #[cfg(feature = "ipc-type")]
    fn type_clipboard_method_builds_a_paste() {
        let (command, reply) = cmd(&request("type", r#""text":"中文","method":"clipboard""#), "insert", true);
        assert_eq!(reply, Reply::Ok);
        let IpcCommand::ClipboardPaste { text, paste, restore } = command.unwrap() else {
            panic!()
        };
        assert_eq!(text, "中文");
        assert_eq!(paste.key, Key::KEY_V);
        assert_eq!(paste.modifiers, vec![Key::KEY_LEFTCTRL]);
        assert!(!restore, "clipboard restore is opt-in");
    }

    #[test]
    #[cfg(feature = "ipc-type")]
    fn type_clipboard_paste_combo_is_configurable() {
        // Terminals need Ctrl+Shift+V, Emacs Ctrl+Y.
        let (command, _) =
            cmd(&request("type", r#""text":"hi","method":"clipboard","paste":"ctrl+shift+v""#), "insert", true);
        let IpcCommand::ClipboardPaste { paste, .. } = command.unwrap() else {
            panic!()
        };
        assert_eq!(paste.key, Key::KEY_V);
        assert_eq!(paste.modifiers, vec![Key::KEY_LEFTCTRL, Key::KEY_LEFTSHIFT]);

        let (command, _) =
            cmd(&request("type", r#""text":"hi","method":"clipboard","paste":"ctrl+y""#), "insert", true);
        let IpcCommand::ClipboardPaste { paste, .. } = command.unwrap() else {
            panic!()
        };
        assert_eq!(paste.key, Key::KEY_Y);
    }

    #[test]
    #[cfg(feature = "ipc-type")]
    fn type_clipboard_restore_flag() {
        let (command, _) = cmd(&request("type", r#""text":"hi","method":"clipboard","restore":true"#), "insert", true);
        let IpcCommand::ClipboardPaste { text, restore, .. } = command.unwrap() else {
            panic!()
        };
        assert_eq!(text, "hi");
        assert!(restore);
    }

    #[test]
    #[cfg(feature = "ipc-type")]
    fn type_clipboard_rejects_bad_paste_combo() {
        let reply = cmd(&request("type", r#""text":"hi","method":"clipboard","paste":"nope+hi""#), "insert", true).1;
        assert!(matches!(reply, Reply::Err(_)), "{reply:?}");
    }

    #[test]
    #[cfg(feature = "ipc-type")]
    fn type_keeps_whitespace_verbatim() {
        if !crate::typist::available() {
            return;
        }
        // JSON carries the text verbatim, including leading and trailing
        // spaces, without a separator word to consume.
        let (command, _) = cmd(&request("type", r#""text":" a b ","layout":"us""#), "insert", true);
        let IpcCommand::SendKey { combos, .. } = command.unwrap() else {
            panic!()
        };
        // ' ' + 'a' + ' ' + 'b' + ' '
        assert_eq!(combos.len(), 5);
        assert_eq!(combos[0].key, Key::KEY_SPACE);
        assert_eq!(combos[4].key, Key::KEY_SPACE);
    }

    #[test]
    #[cfg(feature = "ipc-type")]
    fn long_type_text_fits_the_line_cap() {
        if !crate::typist::available() {
            return;
        }
        let text = "a".repeat(MAX_TYPE_CHARS);
        let line = request("type", &format!(r#""text":"{text}","layout":"us""#));
        assert!(line.len() <= MAX_LINE_LEN, "a maximal command must fit the line cap");
        let (command, reply) = cmd(&line, "insert", true);
        assert_eq!(reply, Reply::Ok);
        let IpcCommand::SendKey { combos, .. } = command.unwrap() else {
            panic!()
        };
        assert_eq!(combos.len(), MAX_TYPE_CHARS);
    }

    #[test]
    #[cfg(feature = "ipc-type")]
    fn type_carries_newlines_and_unicode_verbatim() {
        if !crate::typist::available() {
            return;
        }
        // JSON escaping carries newlines without any protocol-level escape.
        let line = serde_json::json!({"command": "type", "text": "a\nb", "layout": "us"}).to_string();
        let (command, reply) = cmd(&line, "insert", true);
        assert_eq!(reply, Reply::Ok);
        let IpcCommand::SendKey { combos, .. } = command.unwrap() else {
            panic!()
        };
        assert_eq!(combos.len(), 3);
        assert_eq!(combos[0].key, Key::KEY_A);
        assert_eq!(combos[1].key, Key::KEY_ENTER);
        assert_eq!(combos[2].key, Key::KEY_B);
    }

    #[test]
    #[cfg(not(feature = "ipc-type"))]
    fn type_is_reported_as_not_compiled_in() {
        assert_eq!(
            cmd(&request("type", r#""text":"hi""#), "insert", true).1,
            Reply::Err("type support is not compiled in (build with `--features ipc-type`)".into())
        );
    }
}
