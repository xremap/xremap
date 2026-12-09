## Troubleshooting

### Get logs from xremap

Run xremap with `RUST_LOG=debug`:

```bash
RUST_LOG=debug xremap config.yml
```

You can choose between the levels: `error`, `warn`, `info`, `debug`.

Beware that `debug` prints all your keyboard strokes, so don't leave it on for normal use, that would be a security risk.

### Get the key names of your keyboard

Start xremap with logging enabled. It will print all key events:

```bash
RUST_LOG=debug xremap config.yml
```

### Get application id/class

[There's instructions here to find those](../#application)

### Remapping works but fails sometimes or in some applications

This might be caused by key events emitted to fast by xremap. You can add a delay:

```yml
keypress_delay_ms: 10
# Rest of your config file
```

`10 ms` is good default value, but try `100 ms` to be certain if this is the cause of your problems.
But don't go larger, because your keyboard will become very slow/unresponsive.

Another way to slow events down is:

```yml
throttle_ms: 10
# Rest of your config file
```

### Remapped keys are not repeated when held

If keys repeat as usual, but a key combo remapped in `keymap` is only emitted once when it's held down,
then the keyboard probably doesn't send repeat events. That's common for virtual keyboards created
by remote desktop or game streaming software. Check it with `xremap --device-details`: The keyboard
sends repeat events when `REPEAT` is listed in its events.

[emulate_key_repeat](reference_config_options.md#emulate_key_repeat) makes xremap generate the
repeat events instead:

```yml
emulate_key_repeat: true
# Rest of your config file
```

### Application-specific remappings don't work

#### How to check if they work

If it doesn't work you can see what desktop `xremap` is trying to use in the output, it
should print something like `application-client: GNOME (supported: true)`.

#### Can it work another way

Try to find application id/class another way: [instructions in the same section](../#application).

If this doesn't work you might be using the wrong desktop, the options are [here](../#installation).

#### Do you use sudo

When running as sudo there are extra [installation instructions](running_with_sudo.md).

### Application-specific remappings don't work for GNOME desktop

Check that the extension is installed correctly, by running:

```sh
busctl --user call org.gnome.Shell /com/k0kubun/Xremap com.k0kubun.Xremap WMClasses
```

It should print a list of open windows. If it doesn't the extension is probably not installed correctly.

If you use `sudo` to run xremap, this must work both with and without `sudo`. If only `sudo` doesn't work
try the instructions for sudo/GNOME [here](./running_with_sudo.md#gnome-wayland).

### Application-specific remappings don't work for COSMIC desktop

This might be due to the version you use. Only the latest Wayland version of COSMIC
is supported by `xremap-cosmic`.

For older versions of COSMIC you can use `xremap-x11` to get application-specific remappings.

### Info about your desktop

```sh
echo XDG_SESSION_TYPE=$XDG_SESSION_TYPE
echo XDG_SESSION_DESKTOP=$XDG_SESSION_DESKTOP
echo XDG_CURRENT_DESKTOP=$XDG_CURRENT_DESKTOP
echo WAYLAND_DISPLAY=$WAYLAND_DISPLAY
echo XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR
```

### Error: Failed to prepare an output device: No such device

Check whether `uinput` module is loaded:

```bash
ls -l /dev/uinput
```

If it shows up empty, make the module load automatically:

```bash
echo uinput | sudo tee /etc/modules-load.d/uinput.conf
```

Load right away:

```bash
sudo modprobe uinput
```

If it doesn't work reboot is needed.

### Error running command: ["notify-send", "-a", "xremap", "Ready"]

When xremap sends notifications it uses a binary called `notify-send`. It's installed on most distros, but
if it's not, here are examples of how to install:

```sh
sudo apt install libnotify-bin
sudo dnf install notify-send
sudo pacman --sync libnotify
sudo zypper install libnotify-tools
```

### Disable-touchpad-while-typing stops working

Try this:

1. Create this file if not exists: /etc/libinput/local-overrides.quirks
2. Add below text:

```text
[xremap]
MatchName=xremap
MatchUdevType=keyboard
AttrKeyboardIntegration=internal
```

3. Restart and check

[Reference](https://github.com/xremap/xremap/discussions/656)

If it doesn't work, it might also be necressary to 'pair' the devices: [Mac-Keyboard-Style-On-Linux](https://github.com/Anas-Alhariri/Mac-Keyboard-Style-On-Linux/blob/213c0552d048d8d681bf16d31f63ce08c42b5e98/touchpad-disable-while-typing-fix.sh)

### Special device like trackball stops working

`xremap` creates just one output device. This means the input devices that are grabbed
look different to the operating system.

For devices that have special features like trackballs the operating system might interpret
the events differently when it comes from the single virtual xremap device than when they
come from the individual devices.

It's possible to change the xremap device so it looks to be a trackball by using this `udev` rule:

```
ACTION=="add", SUBSYSTEM=="input", ATTRS{name}=="xremap", ENV{ID_INPUT_TRACKBALL}="1"
```

[Reference](https://github.com/xremap/xremap/discussions/838)
