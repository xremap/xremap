## v0.15.21

- fix: Fatal error when devices disconnect on FreeBSD. https://github.com/xremap/xremap/pull/1075
- fix: Cancel operators in case of timeout errors. https://github.com/xremap/xremap/pull/1073
- Add emulate_key_repeat option. https://github.com/xremap/xremap/pull/1071
- Add paste IPC command. https://github.com/xremap/xremap/pull/1074
- fix: Retry grabbing a device after keys are released. https://github.com/xremap/xremap/pull/1070
- linux: Use the udev monitor as device watcher. https://github.com/xremap/xremap/pull/1068
- Add IPC type command. https://github.com/xremap/xremap/pull/1067
- Update zbus to 6.6.0. https://github.com/xremap/xremap/pull/1064

## v0.15.20

Features

- Add pointer IPC commands: click, wheel, hwheel, mousemove https://github.com/xremap/xremap/pull/1055
- Add IPC key injection commands https://github.com/xremap/xremap/pull/1052

Fixes

- Prevent race-condition when grabbing the devices https://github.com/xremap/xremap/pull/1057
- Fix GNOME client connect when no window is focused https://github.com/xremap/xremap/pull/1051
- Fix panic on incorrect data https://github.com/xremap/xremap/pull/1053
- Fix FreeBSD exits on device disconnect https://github.com/xremap/xremap/pull/1050

Maintenance

- Update github and crates https://github.com/xremap/xremap/pull/1065
- Replace serde_yaml with yaml_serde https://github.com/xremap/xremap/pull/1063
- Revert unreleased support for key combo with + separator https://github.com/xremap/xremap/pull/1066

## v0.15.19

- Add IPC control socket. https://github.com/xremap/xremap/pull/1047
- Fix: Follow the initially active window's title in KWin script. https://github.com/xremap/xremap/pull/1042
- Chore: Fix warnings. https://github.com/xremap/xremap/pull/1049
- Chore: Add global-min-publish-age. https://github.com/xremap/xremap/pull/1045
- Chore: GitHub workflow: Remove sudo -E in build.yml. https://github.com/xremap/xremap/pull/1046

## v0.15.18

- Fix: GNOME extension can send null values https://github.com/xremap/xremap/pull/1043
- Add automated release notes to GitHub releases https://github.com/xremap/xremap/pull/1040
- Fix: `application`, `window-title` and `device` filters now support
  `only` and `not` combined. Both conditions must hold. https://github.com/xremap/xremap/pull/1039
- Merge single-value config options across multiple config files https://github.com/xremap/xremap/pull/1041

## v0.15.17

- Allow actions in key sequence timeout. https://github.com/xremap/xremap/pull/1037
- Add key_aliases option. https://github.com/xremap/xremap/pull/1028

## v0.15.16

- Update dependencies. https://github.com/xremap/xremap/pull/1024, https://github.com/xremap/xremap/pull/1025

## v0.15.15

- Add bypass option. https://github.com/xremap/xremap/pull/1023
- Refactor modmap. https://github.com/xremap/xremap/pull/1019
- Allow more then one key in oneshot actions. https://github.com/xremap/xremap/pull/1018

## v0.15.14

- Add --validate-config commandline argument. https://github.com/xremap/xremap/pull/1008
- Mention Debian and Ubuntu packages in the README. https://github.com/xremap/xremap/pull/1009
- Fix: Oneshot when events are buffered. https://github.com/xremap/xremap/pull/1011
- Add tests. https://github.com/xremap/xremap/pull/1010
- refactor: Remove Emit enum in OperatorHandler. https://github.com/xremap/xremap/pull/1012

## v0.15.13

- Auto select desktop client. https://github.com/xremap/xremap/pull/1004
- Log delegated launches in the main xremap process. https://github.com/xremap/xremap/pull/965
- Update dependencies. https://github.com/xremap/xremap/pull/1007
- Refactor stuff. https://github.com/xremap/xremap/pull/1006

## v0.15.12

- Add Select Operator. https://github.com/xremap/xremap/pull/994
- Add Oneshot Operator. https://github.com/xremap/xremap/pull/992
- Add Throttle Operator. https://github.com/xremap/xremap/pull/990
- Add feature matrix. https://github.com/xremap/xremap/pull/988
- Refactor. https://github.com/xremap/xremap/pull/991
- Remove serde_with crate. https://github.com/xremap/xremap/pull/989
- Fix fragile test: e2e_config_watch_is_debounced. https://github.com/xremap/xremap/pull/987

## v0.15.11

- Add reload xremap action. https://github.com/xremap/xremap/pull/983
- Remove lazy_static crate. https://github.com/xremap/xremap/pull/985
- Disable auto-merge of dependabot PRs. https://github.com/xremap/xremap/pull/984, https://github.com/xremap/xremap/pull/986

## v0.15.10

Features:

- Add exit, reload_config and more actions. https://github.com/xremap/xremap/pull/980
- Say "Selecting" before matching devices. https://github.com/xremap/xremap/pull/966
- Add: Scripting with Rust by using xremap as a library. https://github.com/xremap/xremap/pull/962

Maintenance:

- Remove thread in KDE client. https://github.com/xremap/xremap/pull/964
- Add to troubleshooting doc. https://github.com/xremap/xremap/pull/963
- Update test cases. https://github.com/xremap/xremap/pull/982, https://github.com/xremap/xremap/pull/972, https://github.com/xremap/xremap/pull/968, https://github.com/xremap/xremap/pull/967
- Update dependencies. https://github.com/xremap/xremap/pull/981, https://github.com/xremap/xremap/pull/960, https://github.com/xremap/xremap/pull/953

## v0.15.9

- fix(cosmic): reconnect when the cosmic-comp IPC drops. https://github.com/xremap/xremap/pull/947
- Refactor stuff. https://github.com/xremap/xremap/pull/944
- Chore(deps): Bump deps

## v0.15.8

- Add remapping with modifiers as triggers. https://github.com/xremap/xremap/pull/938
- Fix: Anykey in nested remap emits trigger-key on timeout. https://github.com/xremap/xremap/pull/937

## v0.15.7

- Add key for literal key_code. https://github.com/xremap/xremap/pull/934
- Add FreeBSD support for key sequences, double tap and chords. https://github.com/xremap/xremap/pull/932
- Update FreeBSD action. https://github.com/xremap/xremap/pull/931
- Update nix crate. https://github.com/xremap/xremap/pull/930
- Add github action to check FreeBSD compiles. https://github.com/xremap/xremap/pull/929
- Update readme. https://github.com/xremap/xremap/pull/928

## v0.15.6

- Fix with_mark to add shift correctly. https://github.com/xremap/xremap/pull/926
- Add experimental FreeBSD support. https://github.com/xremap/xremap/pull/925
- Update README.md: Add Gentoo Linux instruction. https://github.com/xremap/xremap/pull/923

## v0.15.5

- Add WINDOWS_L and WINDOWS_R aliases. https://github.com/xremap/xremap/pull/922
- Update readme. https://github.com/xremap/xremap/pull/921
- Add application-specific remapping to experimental_map. https://github.com/xremap/xremap/pull/920
- Add window_list to Hyprland, Niri, Wlroots and X11 clients. https://github.com/xremap/xremap/pull/919
- Add pantheon client. https://github.com/xremap/xremap/pull/918
- Fix: Keep compat for change to KDE Kwin script. https://github.com/xremap/xremap/pull/917

## v0.15.4

- Update github actions and cargo dependencies. https://github.com/xremap/xremap/compare/v0.15.3...v0.15.4

## v0.15.3

- refactor: Remove tokio crate. https://github.com/xremap/xremap/pull/907
- refactor: Remove futures crate. https://github.com/xremap/xremap/pull/906
- Fix: non-deterministic inexact match. https://github.com/xremap/xremap/pull/905
- Add CloseByAppClass action. https://github.com/xremap/xremap/pull/904
- Document keymap actions and press/release key. https://github.com/xremap/xremap/pull/903
- Update commandline description. https://github.com/xremap/xremap/pull/902

## v0.15.2

- Fix device watch errors and race-conditions https://github.com/xremap/xremap/pull/901
- Refactor devices.rs and more https://github.com/xremap/xremap/pull/899

## v0.15.1

- Add ready and config-fail notifications https://github.com/xremap/xremap/pull/897
- Debounce option for config watching https://github.com/xremap/xremap/pull/896
- Add bridge for system service https://github.com/xremap/xremap/pull/894
- Add allow_launch commandline argument https://github.com/xremap/xremap/pull/893
- Add more modifier aliases to be consistent https://github.com/xremap/xremap/pull/892

## v0.15.0

Upgrade guide: https://github.com/xremap/xremap/blob/master/UPGRADE.md

- Break: Mouse movement does not interrupt multipurpose key by default https://github.com/xremap/xremap/pull/890

## v0.14.19

- Bump deps https://github.com/xremap/xremap/pull/880
- Support dynamic window title changes in KWin script https://github.com/xremap/xremap/pull/878
- Update readme https://github.com/xremap/xremap/pull/879, https://github.com/xremap/xremap/pull/876, https://github.com/xremap/xremap/pull/871
- add a link about supported compositor for wlroots
- remove experimental ewm client ( EWM support wlroots now).

## v0.14.18

- Add experimental double tap and chords https://github.com/xremap/xremap/pull/869
- Add a config field to control which keys can interrupt pressing a multi-purpose key https://github.com/xremap/xremap/pull/868
- Update some crates.

## v0.14.16/v0.14.17

- Add EWM client(https://codeberg.org/ezemtsov/ewm.git)

## v0.14.15

- Add tap preferred to multi-purpose key https://github.com/xremap/xremap/pull/857
- fix: free_hold should not emit repeats before decision https://github.com/xremap/xremap/pull/856
- Make modifiers deterministic for test cases https://github.com/xremap/xremap/pull/855
- Fix: Add all buttons to output device https://github.com/xremap/xremap/pull/854
- Fix throttle so it handles more than one delay. https://github.com/xremap/xremap/pull/853

## v0.14.14

- Config for throttling emit of events https://github.com/xremap/xremap/pull/851
- Update gitHub actions https://github.com/xremap/xremap/pull/847
- KDE: Fix kde client so it connects at first attempt (second fix) https://github.com/xremap/xremap/pull/846

## v0.14.13

Release with only changes to dependencies.

- Update wayland crates https://github.com/xremap/xremap/pull/845
- Update all minor versions https://github.com/xremap/xremap/pull/844
- Update readme https://github.com/xremap/xremap/pull/840

## v0.14.12

- hypr: bump hyprland dependency to fix socket error https://github.com/xremap/xremap/pull/839

## v0.14.11

- KDE: Fix bug, so first use of application-specific remappings works https://github.com/xremap/xremap/pull/832
- Doc: Deny networking and add resource limits via systemd xremap.service https://github.com/xremap/xremap/pull/830
- Chore: Add tests https://github.com/xremap/xremap/pull/837
- Chore: Fix flacky tests https://github.com/xremap/xremap/pull/836

## v0.14.10

- Update readme installation instructions https://github.com/xremap/xremap/pull/822
- Add socket client with logind session monitor https://github.com/xremap/xremap/pull/827
- Add --list-windows cmdline argument (only for COSMIC) https://github.com/xremap/xremap/pull/825
- Add support for multiple features during development https://github.com/xremap/xremap/pull/826
- Fix tokio only in socket feature https://github.com/xremap/xremap/pull/828
- Add --no-window-logging commandline argument https://github.com/xremap/xremap/pull/829

## v0.14.9

- Add CLI arguments -list-devices and --device-details https://github.com/xremap/xremap/pull/815

## v0.14.8

- Follow udev created device symlinks https://github.com/xremap/xremap/pull/808

## v0.14.7

- Add cosmic (24.04) client https://github.com/xremap/xremap/pull/806

## v0.14.6

- Security model improvements for GNOME https://github.com/xremap/xremap/pull/805

## v0.14.5

- x11: Fallback for `WM_CLASS` https://github.com/xremap/xremap/pull/787
- Ignore unknown keys in `wait_for_all_keys_up` https://github.com/xremap/xremap/pull/788
- Update docs https://github.com/xremap/xremap/pull/789

## v0.14.4

- Add more modifier aliases: `S_R`/`S_L` for Shift, `A_R`/`A_L` for Alt, and `W_R`/`W_L` for Windows https://github.com/xremap/xremap/pull/785
- x11: Use a fallback when there's no active window https://github.com/xremap/xremap/pull/784

## v0.14.3

- gnome: Add window title support https://github.com/xremap/xremap/pull/773

## v0.14.2

- x11: Add window title support https://github.com/xremap/xremap/pull/767
- kde: Ignore when there is no active window https://github.com/xremap/xremap/pull/769

## v0.14.1

- Prevent panic on device disconnect https://github.com/xremap/xremap/pull/753

## v0.14.0

- Revert "Allow `keymap` actions under `alone` (take 2) [#747](https://github.com/xremap/xremap/pull/747)"
  - We've added regression tests for modmap bugs [#748](https://github.com/xremap/xremap/pull/747) and [#750](https://github.com/xremap/xremap/pull/750) ([#751](https://github.com/xremap/xremap/pull/751))
  - v0.14.0 is the same release as v0.12.0 and v0.10.18

## v0.13.0

- Allow `keymap` actions under `alone` (take 2) [#747](https://github.com/xremap/xremap/pull/747)
  - This is a redo of the v0.11.0 release with a bugfix

## v0.12.0

- Revert "Allow `keymap` actions under `alone` [#746](https://github.com/xremap/xremap/pull/746)"
  - v0.12.0 is the same release as v0.10.18

## v0.11.0

- Allow `keymap` actions under `alone` [#746](https://github.com/xremap/xremap/pull/746)

## v0.10.18

- Stop printing mouse movements on `RUST_LOG=debug` [#744](https://github.com/xremap/xremap/pull/744)

## v0.10.17

- Support mapping one key to multiple keys in `modmap` [#742](https://github.com/xremap/xremap/pull/742)

## v0.10.16

- Fix release events for `held`/`alone` keys after `free_hold` changes [#731](https://github.com/xremap/xremap/pull/731)

## v0.10.15

- Add Niri client [#720](https://github.com/xremap/xremap/pull/720)

## v0.10.14

- Add `free_hold` option to `held`/`alone` keys [#705](https://github.com/xremap/xremap/pull/705)
- Wait for all keys to be released on boot [#710](https://github.com/xremap/xremap/pull/710)

## v0.10.13

- Accept key sequences in `timeout_key` [#565](https://github.com/xremap/xremap/pull/565)

## v0.10.12

- Add `{ press: }`, `{ repeat: }`, and `{ release: }` keymap actions [#678](https://github.com/xremap/xremap/pull/678)
- Add `repeat` field for `press`/`release` modmap [#678](https://github.com/xremap/xremap/pull/678)

## v0.10.11

- Add mode for modmap
  [#675](https://github.com/xremap/xremap/pull/675)

## v0.10.10

- Support deleting and re-adding a config with `--watch=config`
  [#673](https://github.com/xremap/xremap/pull/673)

## v0.10.9

- Use an appropriate parser for secondary TOML files [#665](https://github.com/xremap/xremap/pull/665)
- Let `--watch=config` reload the config even when the timestamp is not changed [#666](https://github.com/xremap/xremap/pull/666)

## v0.10.8

- Allow matching event device on udev properties with `--features udev` build
  [#587](https://github.com/xremap/xremap/pull/587)

## v0.10.7

- Enable LTO in release builds [#643](https://github.com/xremap/xremap/pull/643)

## v0.10.6

- Add `--vendor` and `--product` options to specify xremap's uinput product / vendor IDs
  [#583](https://github.com/xremap/xremap/pull/583)

## v0.10.5

- Allow matching any key with `ANY` [#575](https://github.com/xremap/xremap/pull/575)
- Ignore absolute input devices on `--mouse` [#577](https://github.com/xremap/xremap/pull/577)
- Detect keyboards with a mouse button by default [#550](https://github.com/xremap/xremap/pull/550)

## v0.10.4

- Add sleep KeymapAction [#574](https://github.com/xremap/xremap/pull/574)

## v0.10.3

- Allow keymap with no action [#544](https://github.com/xremap/xremap/pull/544)
- hypr: Support window title match

## v0.10.2

- Resurrect `hypr` client that was dropped in v0.10.0
  - Hyprland stopped using wlroots ([ref](https://hyprland.org/news/independentHyprland/)),
    so `wlroots` client no longer works for it.

## v0.10.1

- X11: Handle WM_CLASS reply without terminating null-byte [#525](https://github.com/xremap/xremap/pull/525)

## v0.10.0

- Drop `sway` and `hypr` clients [#479](https://github.com/xremap/xremap/pull/479)
  - As recommended since v0.8.9, please use `wlroots` client instead.

## v0.9.0

- Add `enable_wheel` option in the config [#478](https://github.com/xremap/xremap/pull/478)
- Enable `REL_WHEEL` and `REL_HWHEEL` by default regardless of `--mouse` option.
  [#478](https://github.com/xremap/xremap/pull/478)
  - This reverts v0.8.2 and v0.8.10.
  - Arch Linux users on systemd-253-1 can continue to disable them by top-level `enable_wheel: false`.
    See [#260](https://github.com/xremap/xremap/pull/260) for details.
- Emit no key event instead of `KEY_UNKNOWN` on `skip_key_event` [#462](https://github.com/xremap/xremap/pull/462)

## v0.8.18

- Fix issues in the release pipeline

## v0.8.17

- Add `window` matcher for the `kde` client [#448](https://github.com/xremap/xremap/pull/448)

## v0.8.16

- Add `window` matcher for the `wlroots` client [#447](https://github.com/k0kubun/xremap/issues/447)
- Handle new KWin API for the `kde` client [#437](https://github.com/k0kubun/xremap/issues/437)

## v0.8.15

- Add `skip_key_event` option to `press`/`release` modmap action [#420](https://github.com/k0kubun/xremap/issues/420)

## v0.8.14

- Support TOML as a config file format [#404](https://github.com/k0kubun/xremap/issues/404)

## v0.8.13

- Add `shared` field for anchors and aliases [#402](https://github.com/k0kubun/xremap/issues/402)

## v0.8.12

- Add `device` filter to `modmap` and `keymap` entries [#380](https://github.com/k0kubun/xremap/issues/380)

## v0.8.11

- Use `xremap` instead of `xremap pid=$pid` as the device name if it doesn't conflict
  - If there's already an `xremap` device, it uses `xremap pid=$pid` as before

## v0.8.10

- Add `REL_WHEEL` and `REL_HWHEEL` to relative axes if `--mouse` is given
  - This resurrects what's dropped in v0.8.2 if you use that option

## v0.8.9

- Introduce `wlroots` support [#345](https://github.com/k0kubun/xremap/issues/345)
  - `sway` and `hypr` users are encourated to switch to this

## v0.8.8

- Let `keypress_delay_ms` delay key releases as well [#341](https://github.com/k0kubun/xremap/issues/341)

## v0.8.7

- Support multi-key `held`/`alone` in `modmap` [#339](https://github.com/k0kubun/xremap/issues/339)

## v0.8.6

- Update clap from v3 to v4
  - `--help` no longer has colors

## v0.8.5

- Update Hyperland-rs from 0.3.0 to 0.3.1 [#275](https://github.com/k0kubun/xremap/issues/275)

## v0.8.4

- Support loading multiple configs [#269](https://github.com/k0kubun/xremap/issues/269)

## v0.8.3

- Support KDE Wayland [#264](https://github.com/k0kubun/xremap/issues/264)

## v0.8.2

- Remove `REL_WHEEL` and `REL_HWHEEL` as a workaround for Arch Linux with systemd-253-1

## v0.8.1

- Update Hyperland-rs from 0.2.4 to 0.3.0 [#247](https://github.com/k0kubun/xremap/issues/247)

## v0.8.0

- Support scrollwheel / RELATIVE events
  [#180](https://github.com/k0kubun/xremap/issues/180)
  [#187](https://github.com/k0kubun/xremap/issues/187)

## v0.7.15

- Handle a None application name on Hyperland [#220](https://github.com/k0kubun/xremap/issues/220)

## v0.7.14

- Fix overrides with multi-key sequences [#217](https://github.com/k0kubun/xremap/issues/217)

## v0.7.13

- Support Hyperland [#216](https://github.com/k0kubun/xremap/issues/216)

## v0.7.12

- Double-fork a `launch`ed process to avoid stopping it when xremap exits [#214](https://github.com/k0kubun/xremap/issues/214)

## v0.7.11

- Reconnect to X11 when an existing connection stops working [#212](https://github.com/k0kubun/xremap/issues/212)

## v0.7.10

- Introduce `keymap`-level `exact_match` option [#209](https://github.com/k0kubun/xremap/issues/209)

## v0.7.9

- Press keymap modifiers before releasing modifiers not in keymap [#208](https://github.com/k0kubun/xremap/issues/208)

## v0.7.8

- Fix libinput disable-while-typing support [#152](https://github.com/k0kubun/xremap/issues/152)

## v0.7.7

- Flush pending keys with an override remap correctly [#154](https://github.com/k0kubun/xremap/issues/154)

## v0.7.6

- Add `keypress_delay_ms` to workaround [#179](https://github.com/k0kubun/xremap/issues/179)
  - This feature might be removed in the future once the root cause of [#179](https://github.com/k0kubun/xremap/issues/179)
    is found and fixed.

## v0.7.5

- Fix a regression to recognize JetBrains IDE on `application` since v0.5.3
  [#151](https://github.com/k0kubun/xremap/issues/151)

## v0.7.4

- Fix nested remap implementation that has been broken since v0.6.0
  [#149](https://github.com/k0kubun/xremap/issues/149)

## v0.7.3

- Dispatch the original key as well on v0.5.1's `press`/`release` modmap

## v0.7.2

- Fix a corner-case bug in the v0.7.1 feature

## v0.7.1

- Keep extra modifiers when a remapped combination is pressed
  [#102](https://github.com/k0kubun/xremap/issues/102)

## v0.7.0

- Introduce `virtual_modifiers` [#147](https://github.com/k0kubun/xremap/pull/147)
- Obsolete the `modifier: true` feature of v0.6.1 in favor of `virtual_modifiers`

## v0.6.2

- Avoid emitting logical modifiers when a key combination is pressed

## v0.6.1

- Support logical modifier keys by `modifier: true` in `modmap`
  [#146](https://github.com/k0kubun/xremap/pull/146)

## v0.6.0

- Rewrite the modifier key match logic
  - Match remaps even if extra modifiers are held [#102](https://github.com/k0kubun/xremap/issues/102)
  - Even faster than the previous version

## v0.5.3

- Match an `application` matcher against a full `WM_CLASS` in X11
  when the matcher contains `.`.
  - If you don't specify `.`, it's backward-compatible.
  - If you already use v0.4.5's `/regex/`, however, you might need to tweak the regex.

## v0.5.2

- Support overriding `timeout_key` on nested remap
  [#144](https://github.com/k0kubun/xremap/pull/144)

## v0.5.1

- Support triggering `keymap` actions on key press/release events
  [#79](https://github.com/k0kubun/xremap/pull/79)

## v0.5.0

- Switch to binary releases built by cross-rs
  - Support Arm64
  - All binaries no longer have dynamic-link dependencies like libc
  - Stop supporting "others" distribution
    - If you use none of X11, GNOME, or Sway, try X11. It might help XWayland.

## v0.4.6

- Add `--mouse` option to select mouse as well
  [#140](https://github.com/k0kubun/xremap/pull/138)
- The X11 binary no longer relies on libx11

## v0.4.5

- `application` supports a regular expression matcher, `/regex/`
  [#138](https://github.com/k0kubun/xremap/pull/138)

## v0.4.4

- Support Vim-like modal remapping by `mode`, `set_mode`, and `default_mode`
  [#93](https://github.com/k0kubun/xremap/pull/93)

## v0.4.3

- Produce xremap binary releases on Ubuntu 18.04
  [#101](https://github.com/k0kubun/xremap/pull/101)

## v0.4.2

- `--features gnome`: Support a new protocol to talk to the GNOME Shell extension
  - Both old and new GNOME Shell extensions work with this version

## v0.4.1

- `--features gnome`: Show `supported: false` in the command output
  when the GNOME Shell extension is not installed

## v0.4.0

- `--features gnome`: Depend on an external GNOME Shell extension, [xremap-gnome](https://github.com/xremap/xremap-gnome)
  - If you use `--features gnome`, install [xremap's GNOME Shell extension](https://extensions.gnome.org/extension/5060/xremap/)
  - This allows you to use xremap with GNOME 40+. Ubuntu 22.04 uses GNOME 42 for example.

## v0.3.3

- Fix a bug in a nested remap with modifiers
  [#91](https://github.com/k0kubun/xremap/pull/91)

## v0.3.2

- Support `timeout_millis` to timeout a prefix key
  [#82](https://github.com/k0kubun/xremap/pull/82)

## v0.3.1

- Keep `--watch` working when multiple keyboards are used
  [#85](https://github.com/k0kubun/xremap/pull/85)

## v0.3.0

- Switch the CLI framework from getopts to clap
- Add `--watch=config` to watch configs
  - `--watch` works as before. You may use it as `--watch=device` as well.
- Add `--completions` for shell completion

## v0.2.5

- Support `escape_next_key` action
  [#74](https://github.com/k0kubun/xremap/pull/74)

## v0.2.4

- Use feature-related dependencies only when needed
  [#68](https://github.com/k0kubun/xremap/pull/68)

## v0.2.3

- Detect XWayland applications properly for Sway
  [#65](https://github.com/k0kubun/xremap/pull/65)

## v0.2.2

- Support `BTN_MISC`, `BTN_MOUSE`, `BTN_EXTRA`, `BTN_FORWARD`, `BTN_BACK`, and `BTN_TASK`
  as mouse buttons as well
  [#63](https://github.com/k0kubun/xremap/pull/63)

## v0.2.1

- Support remapping a mouse with `BTN_SIDE`
  [#57](https://github.com/k0kubun/xremap/pull/57)

## v0.2.0

- Support left/right-specific modifiers by `_L`/`_R` prefixes
  [#56](https://github.com/k0kubun/xremap/pull/56)

## v0.1.9

- Fix a bug of handling control keys inside `with_mark` of v0.1.7
  [#55](https://github.com/k0kubun/xremap/pull/55)

## v0.1.8

- Add `--version` option to show xremap's version
  [#54](https://github.com/k0kubun/xremap/issues/54)

## v0.1.7

- Add `set_mark` and `with_mark` to emulate Emacs's mark mode
  [#53](https://github.com/k0kubun/xremap/issues/53)

## v0.1.6

- Add `launch` action to execute a command
  [#52](https://github.com/k0kubun/xremap/issues/52)

## v0.1.5

- Add `--watch` option to automatically add new devices
- Avoid crashing on a disconnected device
- `name` is made optional in `modmap` and `keymap`

## v0.1.4

- Add `--ignore` option to deny-list devices instead of allow-listing them
  [#46](https://github.com/k0kubun/xremap/issues/46)
- Abort `xremap` when no device was selected

## v0.1.3

- Support remapping a key to two different keys depending on
  whether it's pressed alone or held
  [#47](https://github.com/k0kubun/xremap/issues/47)

## v0.1.2

- Fix recognition of a right Alt modifier in `keymap`
  [#43](https://github.com/k0kubun/xremap/issues/43)

## v0.1.1

- Binary distribution is built on GitHub Actions
- Improve error message for features `gnome` and `sway`
- Stop using a fork of swayipc and publish `sway` feature on crates.io

## v0.1.0

- Initial release
  - `modmap`, `keymap`, `application`, `remap`
  - --features: `x11`, `gnome`, `sway`
