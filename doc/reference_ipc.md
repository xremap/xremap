# IPC control socket

xremap can expose a unix domain socket that lets other programs query and
control a running instance. This is how external modal systems (e.g. an Emacs
modal editing package) keep xremap's state in sync without resorting to
synthetic keyboards like dotool/ydotool.

The feature is **disabled by default**.

## Configuration

```yaml
ipc:                    # omit the whole section to disable IPC entirely
  socket: true          # listen on $XDG_RUNTIME_DIR/xremap.sock (or an explicit path)
  # socket: /run/user/1000/my-xremap.sock
  inject: false         # true enables the key injection commands
```

| Option | Default | Meaning |
|---|---|---|
| `socket` | (none — IPC off) | `true` for the default path, or an explicit path. `false` explicitly disables. |
| `inject` | `false` | Enables the injection command family: `key`, `keydown`, `keyup`, `click`, `wheel`, `hwheel`, `mousemove`, `sleep` and `type`. |

The default socket path falls back to `$TMPDIR/xremap-<uid>.sock` when
`$XDG_RUNTIME_DIR` is unset.

## Protocol

The wire format is an implementation detail, not a public interface: it may
change in any release without warning. External programs should prefer the
[built-in client subcommands](#built-in-client-mode), which are the supported
interface. Raw socket access is documented below for debugging and for tools
like `socat`; if you use it, be prepared to adapt when it changes.

One request per line: a single JSON object (JSON Lines). One plain-text reply
line per command, in order.

```
{"command":"set-mode","mode":MODE}     → ok\n
{"command":"get-mode"}                 → MODE\n
{"command":"ping"}                     → pong\n
```

### Injection commands

With `ipc.inject: true`, the key injection commands become available. They
reply `ok\n` on success and `err REASON\n` on failure.

- `key` / `keydown` / `keyup` — inject key combos:

  ```
  {"command":"key","scope":"raw","device":"my-kbd","combos":["ctrl+a","Down*3"]}
  ```

  A combo is `MODIFIER+...+KEY` (the config `-` separator also works, e.g.
  `ctrl-a`) using the config key names (`ctrl`, `shift`,
  `alt`, `super`, then e.g. `f13`, `KEY_F13`, `CODE_183`), with an
  optional `*N` repeat suffix (1–16 per command). A lone modifier combo
  (`shift`) means the left-hand key. `keydown` emits only the press half and
  `keyup` only the release half, so a held modifier can span several commands:

  ```
  {"command":"keydown","combos":["shift"]}
  {"command":"key","combos":["a"]}
  {"command":"keyup","combos":["shift"]}
  ```

  `scope` selects whether the combos go through remapping:

  | scope | flow |
  |---|---|
  | `raw` (default) | straight to the app, no rule applies |
  | `remap` | through the normal pipeline (experimental_map → modmap → keymap), exactly like a physical key |

  `device` is a simulated source device name (default `xremap-ipc`) that
  `device:` keymap conditions can match. With `raw` the combos never match a
  rule; with `remap` you can still control when rules apply with `mode`,
  `device:` and the usual conditions.

- `click` — press and release mouse buttons:
  `{"command":"click","buttons":["left","middle","right"]}` (also `1`, `2`, `3`).
- `wheel` / `hwheel` — scroll vertically/horizontally:
  `{"command":"wheel","amount":-2}`. Fails loudly when `enable_wheel: false`.
- `mousemove` — move the pointer by X/Y units:
  `{"command":"mousemove","x":4,"y":-4}`.
- `sleep` — pause command processing for 1–5000 ms:
  `{"command":"sleep","milliseconds":100}`. This blocks xremap's event loop,
  so it is meant for short sequencing pauses.

- `type` — type text through the keyboard layout:

  ```
  {"command":"type","text":"hi\n中","layout":"us","variant":"","method":"auto",
   "paste":"ctrl+v","restore":false}
  ```

  Requires a binary built with the **`ipc-type` feature** (the official
  binaries include it). libxkbcommon is linked at build time, so there is no
  runtime library requirement; the system keymap data (`xkeyboard-config`) is
  needed when the command is used.

  `text` is the rest of the command line, or `--stdin` reads it from standard
  input (CRLF normalises to LF). `layout`/`variant` select the XKB layout
  (default: `$XKB_DEFAULT_LAYOUT`, then `us`). `method` is `auto` (layout,
  falling back to the `Ctrl+Shift+U` Unicode input for characters the layout
  cannot produce), `layout` (error instead of fallback), `unicode` (always the
  `Ctrl+Shift+U` sequence) or `clipboard` (write to the clipboard and send
  the `paste` combo, default `ctrl+v`; `restore: true` restores the previous
  clipboard contents). Text is JSON, so newlines and any Unicode travel
  without protocol-level escaping. Between combos, injected keys are paced by
  the existing [`keypress_delay_ms`](reference_config_options.md#keypress_delay_ms)
  (sent as the usual `Action::Delay`), which also fixes Wayland compositors
  dropping characters from microsecond-fast injected bursts.

  A `Ctrl+Shift+U` sequence is implemented by GTK, Qt, Chromium and Electron;
  other toolkits need `method: "clipboard"`.

Commands on a connection execute in order, and each reply follows execution.
Execution failures return `err` without terminating the daemon; later commands
can still run.

Errors are `err REASON\n`. Free-form reply text escapes backslashes, CR and LF
as `\\`, `\r` and `\n` so every reply stays on one line; this applies to
`REASON` and to `MODE`. Input must be valid UTF-8. Lines longer than 16384 bytes
are rejected and the connection is closed. Unknown fields, unknown commands,
and malformed JSON are rejected with an `err` reply.

- `MODE` is an opaque string matched against `mode:` keymap conditions
  (`[a-zA-Z0-9_-]`, max 64 bytes for `set-mode`). It switches the mode exactly
  like the `{ set_mode: ... }` keymap action. Config/keymap modes may contain
  other characters; the `get-mode` reply is the bare escaped mode name and
  stays on one line. Clients tell replies apart by order, and a reply is a
  failure exactly when it starts with `err`.

## Configuration changes

`ipc:` settings are read once at startup. A partial reload
(`{ action: reload_config }`) does not rebuild the listener; `ipc:` changes
take effect on a full reload (`{ action: reload }`) or a restart.

## Security

- The socket is created with mode 0600 inside `$XDG_RUNTIME_DIR` (mode 0700,
  per-user tmpfs) by default, so only the owning user can connect. On Linux,
  connections are additionally checked with `SO_PEERCRED`: a root peer is
  always accepted, otherwise the peer must run as the same uid as xremap.
  Note that when xremap itself runs as root the uid comparison admits any
  peer; access control then rests on the 0600 socket mode and its parent
  directory, not on peer credentials.
- The command set is a fixed whitelist; clients cannot supply arbitrary
  executable names or arguments.
- At most 64 connections are admitted. Accept resource errors back off for
  500 ms instead of stopping the daemon or spinning in the input loop.
- Startup only removes stale sockets owned by xremap's effective uid. Live
  sockets, ordinary files, symlinks, and foreign sockets are not replaced.

## Clients

### Built-in client mode

The first argument selects a subcommand; everything else keeps its usual
meaning (config files). Each invocation sends one command:

```console
$ xremap set-mode normal
ok
$ xremap get-mode
normal
$ xremap ping
pong
$ xremap key --scope raw ctrl+a
ok
$ xremap keydown shift
ok
$ xremap sleep 50
ok
$ xremap keyup shift
ok
```

Exit code is non-zero if the command fails. Override the socket with
`--socket PATH` (anywhere on the command line) or the `XREMAP_SOCKET`
environment variable.

### Any line-oriented socket tool

The protocol needs no framing, so debugging is trivial:

```console
$ socat - UNIX-CONNECT:$XDG_RUNTIME_DIR/xremap.sock
{"command":"ping"}
pong
{"command":"set-mode","mode":"emacs-read-only"}
ok
{"command":"key","combos":["shift"]}
ok
{"command":"sleep","milliseconds":50}
ok
{"command":"key","combos":["x"]}
ok
{"command":"keyup","combos":["shift"]}
ok
```

## Status

Experimental. The supported surface is the `ipc:` configuration and the
client subcommands; the JSON request format itself is private and may change
without warning (see [Protocol](#protocol)).
