use anyhow::{anyhow, Context};
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

/// Client-side IPC subcommands (`xremap <command>`). Each serializes to one
/// JSON request line of the socket protocol; the server replies once per
/// command. Variant and field names are the wire format.
#[derive(Subcommand, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "kebab-case", deny_unknown_fields)]
pub enum ClientCommand {
    /// Liveness check.
    Ping,
    /// Query the active keymap mode.
    GetMode,
    /// Switch the active keymap mode.
    SetMode {
        /// Mode name to switch to.
        mode: String,
    },
    /// Inject key combos, each a press and a release. Requires `ipc.inject`.
    Key {
        /// Simulated source device name (matches `device:` keymap conditions).
        #[arg(long)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<String>,
        #[arg(long)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope: Option<crate::ipc_server::InjectScope>,
        /// Combos like `ctrl+a`, `f13` or `Down*3` (repeat suffix).
        #[arg(required = true, num_args = 1.., trailing_var_arg = true, allow_hyphen_values = true)]
        combos: Vec<String>,
    },
    /// Press and hold the given combos. Requires `ipc.inject`.
    Keydown {
        /// Simulated source device name (matches `device:` keymap conditions).
        #[arg(long)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<String>,
        #[arg(long)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope: Option<crate::ipc_server::InjectScope>,
        /// Combos like `ctrl+a`, `f13` or `Down*3` (repeat suffix).
        #[arg(required = true, num_args = 1.., trailing_var_arg = true, allow_hyphen_values = true)]
        combos: Vec<String>,
    },
    /// Release the given combos. Requires `ipc.inject`.
    Keyup {
        /// Simulated source device name (matches `device:` keymap conditions).
        #[arg(long)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        device: Option<String>,
        #[arg(long)]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope: Option<crate::ipc_server::InjectScope>,
        /// Combos like `ctrl+a`, `f13` or `Down*3` (repeat suffix).
        #[arg(required = true, num_args = 1.., trailing_var_arg = true, allow_hyphen_values = true)]
        combos: Vec<String>,
    },
    /// Pause command processing (1-5000 ms). Blocks xremap's event loop. Requires `ipc.inject`.
    Sleep {
        /// Milliseconds to pause.
        milliseconds: u64,
    },
    /// Press and release mouse buttons (`left`, `middle`, `right`). Requires `ipc.inject`.
    Click {
        /// Buttons to click, e.g. `left middle right`.
        #[arg(required = true, num_args = 1.., value_name = "BUTTON")]
        buttons: Vec<String>,
    },
    /// Scroll vertically (REL_WHEEL). Requires `ipc.inject`.
    Wheel {
        /// Positive scrolls up, negative down.
        #[arg(allow_hyphen_values = true)]
        amount: i32,
    },
    /// Scroll horizontally (REL_HWHEEL). Requires `ipc.inject`.
    #[serde(rename = "hwheel")]
    Hwheel {
        /// Positive scrolls right, negative left.
        #[arg(allow_hyphen_values = true)]
        amount: i32,
    },
    /// Move the pointer by X/Y units (REL_X / REL_Y). Requires `ipc.inject`.
    #[serde(rename = "mousemove")]
    Mousemove { x: i32, y: i32 },
    /// Write text to the clipboard and send a paste combo. Requires `ipc.inject`.
    Paste {
        /// Combo that pastes from the clipboard (default: ctrl+v).
        #[arg(long, value_name = "COMBO")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        paste: Option<String>,
        /// Restore the previous clipboard contents after pasting.
        #[arg(long)]
        #[serde(default)]
        restore: bool,
        /// Read the text from stdin instead of the arguments.
        #[arg(long, conflicts_with = "text")]
        #[serde(skip)]
        stdin: bool,
        /// Text to put on the clipboard; words are joined with single spaces.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, value_name = "TEXT")]
        #[serde(serialize_with = "join_text_words", deserialize_with = "text_words_from_string")]
        text: Vec<String>,
    },
    /// Type text using the keyboard layout. Requires `ipc.inject` and the
    /// daemon to be built with the `ipc-type` feature.
    Type {
        /// XKB layout name (default: $XKB_DEFAULT_LAYOUT, then `us`).
        #[arg(long, value_name = "LAYOUT")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layout: Option<String>,
        /// XKB variant name.
        #[arg(long, value_name = "VARIANT")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        variant: Option<String>,
        /// Comma-separated methods to try, in priority order:
        /// `keys` (the layout's own keys), `compose` (dead-key sequences),
        /// `unicode` (the Ctrl+Shift+U sequence). Default: `keys,compose,unicode`.
        #[arg(long, value_delimiter = ',', value_name = "METHODS")]
        #[serde(default, skip_serializing_if = "Option::is_none")]
        method: Option<Vec<String>>,
        /// Read the text from stdin instead of the arguments.
        #[arg(long, conflicts_with = "text")]
        #[serde(skip)]
        stdin: bool,
        /// Text to type; words are joined with single spaces.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, value_name = "TEXT")]
        #[serde(serialize_with = "join_text_words", deserialize_with = "text_words_from_string")]
        text: Vec<String>,
    },
}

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

/// Clap collects `type` text as words; the wire format is one string, with
/// words joined by single spaces (matching shell word splitting).
fn join_text_words<S>(text: &Vec<String>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    serializer.serialize_str(&text.join(" "))
}

/// The wire format carries `type` text as one string; the CLI keeps it as
/// words so unquoted arguments can be joined.
fn text_words_from_string<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let text = String::deserialize(deserializer)?;
    Ok(vec![text])
}

fn read_stdin_text() -> anyhow::Result<String> {
    let mut bytes = Vec::new();
    std::io::stdin().read_to_end(&mut bytes)?;
    String::from_utf8(bytes).map_err(|_| anyhow!("stdin is not valid UTF-8"))
}

/// CRLF and lone CR become LF: xremap can inject Enter but has no CR key.
fn normalize_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Send one subcommand to a running xremap and print the reply. Exit code is
/// non-zero when the command fails.
pub fn run(command: ClientCommand, socket: Option<PathBuf>) -> anyhow::Result<()> {
    let path = socket
        .or_else(|| std::env::var("XREMAP_SOCKET").ok().map(PathBuf::from))
        .unwrap_or_else(crate::ipc_server::default_socket_path);

    let mut stream = UnixStream::connect(&path).with_context(|| {
        format!("cannot connect to xremap IPC socket {} (is `ipc.socket` enabled in the config?)", path.display())
    })?;

    // `type --stdin` reads the text here; JSON strings carry newlines, so no
    // protocol-level escaping is needed.
    let command = match command {
        ClientCommand::Paste {
            paste,
            restore,
            stdin,
            text,
        } => {
            let text = if stdin {
                vec![normalize_newlines(&read_stdin_text()?)]
            } else if text.is_empty() {
                anyhow::bail!("missing TEXT (or use --stdin)");
            } else {
                text
            };
            ClientCommand::Paste {
                paste,
                restore,
                stdin: false,
                text,
            }
        }
        ClientCommand::Type {
            layout,
            variant,
            method,
            stdin,
            text,
        } => {
            let text = if stdin {
                vec![normalize_newlines(&read_stdin_text()?)]
            } else if text.is_empty() {
                anyhow::bail!("missing TEXT (or use --stdin)");
            } else {
                text
            };
            ClientCommand::Type {
                layout,
                variant,
                method,
                stdin: false,
                text,
            }
        }
        command => command,
    };

    let line = serde_json::to_string(&command)?;
    stream.write_all(line.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut reply = String::new();
    reader.read_line(&mut reply)?;
    if reply.is_empty() {
        anyhow::bail!("xremap closed the connection before replying");
    }
    print!("{reply}");
    std::io::stdout().flush()?;
    // Replies are "ok", "pong", the bare mode name of get-mode, or
    // "err REASON". Any reply that is not an error succeeded.
    if reply.starts_with("err") {
        anyhow::bail!("the command failed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_line_matches_the_server_protocol() {
        assert_eq!(serde_json::to_string(&ClientCommand::Ping).unwrap(), r#"{"command":"ping"}"#);
        assert_eq!(serde_json::to_string(&ClientCommand::GetMode).unwrap(), r#"{"command":"get-mode"}"#);
        assert_eq!(
            serde_json::to_string(&ClientCommand::SetMode {
                mode: "normal".to_string()
            })
            .unwrap(),
            r#"{"command":"set-mode","mode":"normal"}"#
        );
        assert_eq!(
            serde_json::to_string(&ClientCommand::Key {
                device: None,
                scope: None,
                combos: vec!["ctrl+a".to_string(), "Down*3".to_string()]
            })
            .unwrap(),
            r#"{"command":"key","combos":["ctrl+a","Down*3"]}"#
        );
        assert_eq!(
            serde_json::to_string(&ClientCommand::Key {
                device: Some("my-kbd".to_string()),
                scope: Some(crate::ipc_server::InjectScope::Remap),
                combos: vec!["f13".to_string()]
            })
            .unwrap(),
            r#"{"command":"key","device":"my-kbd","scope":"remap","combos":["f13"]}"#
        );
        assert_eq!(
            serde_json::to_string(&ClientCommand::Sleep { milliseconds: 100 }).unwrap(),
            r#"{"command":"sleep","milliseconds":100}"#
        );
        assert_eq!(
            serde_json::to_string(&ClientCommand::Click {
                buttons: vec!["left".to_string()]
            })
            .unwrap(),
            r#"{"command":"click","buttons":["left"]}"#
        );
        assert_eq!(
            serde_json::to_string(&ClientCommand::Wheel { amount: -2 }).unwrap(),
            r#"{"command":"wheel","amount":-2}"#
        );
        assert_eq!(
            serde_json::to_string(&ClientCommand::Hwheel { amount: 1 }).unwrap(),
            r#"{"command":"hwheel","amount":1}"#
        );
        assert_eq!(
            serde_json::to_string(&ClientCommand::Mousemove { x: 4, y: -4 }).unwrap(),
            r#"{"command":"mousemove","x":4,"y":-4}"#
        );
        assert_eq!(
            serde_json::to_string(&ClientCommand::Paste {
                paste: None,
                restore: true,
                stdin: false,
                text: vec!["hello world".to_string()]
            })
            .unwrap(),
            r#"{"command":"paste","restore":true,"text":"hello world"}"#
        );
        assert_eq!(
            serde_json::to_string(&ClientCommand::Type {
                layout: Some("us".to_string()),
                variant: None,
                method: Some(vec!["keys".to_string(), "unicode".to_string()]),
                stdin: false,
                text: vec!["中文".to_string()]
            })
            .unwrap(),
            r#"{"command":"type","layout":"us","method":["keys","unicode"],"text":"中文"}"#
        );
        // The wire format is one string; the server reads it back into words.
        assert_eq!(
            serde_json::from_str::<ClientCommand>(r#"{"command":"type","text":"hello world"}"#).unwrap(),
            ClientCommand::Type {
                layout: None,
                variant: None,
                method: None,
                stdin: false,
                text: vec!["hello world".to_string()]
            }
        );
    }
}
