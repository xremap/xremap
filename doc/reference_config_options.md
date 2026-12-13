## Configuration options

When multiple config files are passed to xremap, list sections (`modmap`,
`keymap`, `virtual_modifiers`) are concatenated across the files. Single-value
options (`default_mode`, `keypress_delay_ms`, `throttle_ms`,
`config_watch_debounce_ms`, `notifications`, `bypass`, `enable_wheel`,
`emulate_key_repeat`) and the `ipc` section (per field) may live in any of the files. Matching the list
sections, where earlier rules win, the first file that sets an option wins,
and later files only fill options that no earlier file set: put generic
defaults in later files and overrides in earlier ones.

### virtual_modifiers

You can declare keys that should act like modifiers.

```yml
virtual_modifiers:
  - CapsLock
keymap:
  - remap:
      CapsLock-i: Up
      CapsLock-j: Left
      CapsLock-k: Down
      CapsLock-l: Right
```

[Use case is described here](https://github.com/xremap/xremap/blob/master/doc/use_case_virtual_modifier.md)

### keypress_delay_ms

```yml
keypress_delay_ms: 10 # Default is `0`
# Rest of your config file
```

Some applications have trouble understanding synthesized key events, especially on
Wayland. `keypress_delay_ms` can be used to workaround the issue. Only events from
key combos in `keymap` are delayed. If that isn't enough try `throttle_ms`.

### throttle_ms

```yml
throttle_ms: 10 # Default is `0`
# Rest of your config file
```

Slow down synthetic events, so applications have the time to register events.
All events from anywhere in xremap are slowed down between:

- Press and release of the same key. But not the other way around.
- Press of ordinary key and press/release of modifier key.
- Press/release of modifier key and press of ordinary key.

The delay is only added if needed. That is there's no delay if the time has already elapsed.

The logic is choosen to allow applications enough time to register the exact modifiers pressed when
a key is pressed, and keep to key pressed enough time.

Since version 0.14.14.

### default_mode

```yml
default_mode: my_start_mode # Default is "default"
# Rest of your config file
```

This will be the value of `mode` when `xremap` starts. `mode` [is described here](../README.md#mode).

### notififactions

```yml
notififactions: true # Default is false
# Rest of your config file
```

With `true` will all desktop notifications from xremap be shown. This is currently a message when xremap
is loaded, when configuration files are reloaded and when reloading configuration files fails.

Since version 0.15.1.

### config_watch_debounce_ms

```yml
config_watch_debounce_ms: 20 # Default is '0'
# Rest of your config file
```

When using `--watch=config` to watch configuration files for changes, a delay can be needed to ignore
some of the file-change events. This can help an error where the old configuration is unloaded
when a configuration file with errors is saved.

By waiting for the inactivity to have remained e.g. `20ms` will only that final event
be used and therefore are all the 'wrong' events just ignored.

Since version 0.15.1.

### key_aliases

```yml
key_aliases:
  # The left side is completely up to the user.
  # The right side must be one of the usual keys.
  λ: KEY_L
  # Useful to give names to keys, that don't have one already.
  special_key: CODE_123
keymap:
  - remap:
      C-λ: A
```

The aliases are case insensitive.

The original keys are still available with the prefix `KEY_`. And their meaning
doesn't change, so they can be used to refer to the physical position of keys, while aliases
can be configured to follow the labels on the keyboard.

Example: Use french keyboard layout

```yml
key_aliases:
  A: KEY_Q
  Z: KEY_W
  Q: KEY_A
  W: KEY_Z
  # more changes to complete the layout
```

Example: Give new names to scroll events:

```yml
key_aliases:
  WheelRight: XRIGHTSCROLL
  WheelLeft: XLEFTSCROLL
  WheelUp: XUPSCROLL
  WheelDown: XDOWNSCROLL
```

Since version 0.15.17.

### Shared data field

You can declare data that does not directly go into the config under the `shared` field.  
This can be usefull when using Anchors and Aliases.  
For more information about the use of Yaml anchors see the [Yaml specification](https://yaml.org/spec/1.2.2/#3222-anchors-and-aliases).

#### example:

```yaml
shared:
  terminals: &terminals # The & Symbol marks this entry as a Anchor
    - Gnome-terminal
    - Kitty

  some_remaps: &some_remaps
    Ctrl-f: C-right
    Alt-b: C-up

keymap:
  - application:
      only: *terminals # we can reuse the list here
    remap: *some_remaps # and we can reuse a map here.
```

### bypass

```yml
bypass: true # Default is false
# Rest of your config file
```

With `true` the events that are remapped in `modmap` or `experimental_map` will
not be remapped again. In other words, they can only be remapped once.

Bypass can be overwritten on each group of remaps. [It's described in more detail](reference_bypass.md).

Since version 0.15.15.

### enable_wheel

```yml
enable_wheel: false # Default is "true"
# Rest of your config file
```

By default will the output device created by xremap support the mouse events `REL_X`, `REL_Y`, `REL_HWHEEL`, `REL_WHEEL`.
This does not affect the events/devices that are listened to, see the commandline argument `--mouse` for that.

With `enable_wheel: false` will the output device not support `REL_HWHEEL`, `REL_WHEEL`.

### ipc

```yml
ipc:
  socket: true  # Default is no IPC server. `true` = $XDG_RUNTIME_DIR/xremap.sock
  inject: false # Default is false. `true` enables the key injection commands
```

Exposes a unix control socket that lets external programs switch `mode`, and
with `inject: true` inject keys and sequenced pauses into a running instance.
[Full reference](reference_ipc.md).

`ipc:` settings are read once at startup; changes take effect on a full reload
(`{ action: reload }`) or a restart, not on `{ action: reload_config }`.

Since version 0.15.17.

### emulate_key_repeat

```yml
emulate_key_repeat: true # Default is false
# Rest of your config file
```

The delay before the first repeat and the interval between repeats can also be set:

```yml
emulate_key_repeat:
  delay_ms: 250 # Default is `250`
  interval_ms: 33 # Default is `33`
```

Emulate key repeat for keyboards that don't repeat held keys themselves.

`keymap` presses and releases its actions right away, so a remap like `C-h: backspace` is only
repeated while `C-h` is held because the keyboard sends repeat events. Some virtual keyboards
never send them, for example those created by remote desktop or game streaming software,
because the desktop is expected to repeat held keys. The result is that keys that aren't
remapped in `keymap` are repeated, but keys that are remapped are only emitted once.

With `emulate_key_repeat` will xremap generate the missing repeat events, the same way the kernel does it:
The most recently pressed key is repeated until any key on the same device is released. The generated
events are remapped like repeat events from a keyboard.

Devices that send repeat events themselves aren't affected, and buttons are never repeated.
`xremap --device-details` shows whether a device sends repeat events: It does when `REPEAT`
is listed in its events. A device that sends repeat events without listing `REPEAT` is detected
at its first repeat event, and is left alone from then on.

Keys that are held through [IPC](reference_ipc.md) are not repeated.

`emulate_key_repeat:` settings are read once at startup; changes take effect on a full reload
(`{ action: reload }`) or a restart, not on `{ action: reload_config }` or `--watch=config`.

Since version 0.15.21.
