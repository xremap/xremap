#![cfg(feature = "device-test")]

use crate::common::xremap_controller::XremapController;
use crate::common::{assert_events, key_press};
use evdev::KeyCode;
use indoc::indoc;
use std::time::Instant;

mod common;

#[test]
pub fn e2e_ipc_key_injection_is_disabled_by_default() -> anyhow::Result<()> {
    let ctrl = XremapController::builder().config_with_ipc("")?.build()?;

    // Injection requires `ipc.inject: true`; the daemon must stay up.
    assert_eq!("err injection disabled\n", ctrl.ipc_client_failure(vec!["key", "f24"])?);
    assert_eq!("err injection disabled\n", ctrl.ipc_client_failure(vec!["keydown", "shift"])?);
    assert_eq!("err injection disabled\n", ctrl.ipc_client_failure(vec!["sleep", "1"])?);
    assert_eq!("err injection disabled\n", ctrl.ipc_client_failure(vec!["type", "a"])?);
    assert_eq!("pong\n", ctrl.ipc_client(vec!["ping"])?);
    ctrl.kill()
}

#[test]
pub fn e2e_ipc_sets_matching_mode() -> anyhow::Result<()> {
    let mut ctrl = XremapController::builder()
        .config_with_ipc(&indoc! {"
            keymap:
                - mode: new_mode
                  remap:
                    f12: { action: exit }
            ",
        })?
        .build()?;

    assert_eq!("default\n", ctrl.ipc_client(vec!["get-mode"])?);
    assert_eq!("ok\n", ctrl.ipc_client(vec!["set-mode", "new_mode"])?);

    // Invalid modes
    assert_eq!("err invalid mode name\n", ctrl.ipc_client_failure(vec!["set-mode", ""])?);
    assert_eq!("err invalid mode name\n", ctrl.ipc_client_failure(vec!["set-mode", "with space"])?);
    assert_eq!("err invalid mode name\n", ctrl.ipc_client_failure(vec!["set-mode", "Semi；colon"])?);
    assert_eq!("err invalid mode name\n", ctrl.ipc_client_failure(vec!["set-mode", &"x".repeat(100)])?);

    // Ipc client changed mode, so now exit is possible.
    ctrl.emit_events(&vec![key_press(KeyCode::KEY_F12)])?;
    ctrl.wait_for_output()?;
    Ok(())
}

#[test]
pub fn e2e_ipc_sets_invalid_mode() -> anyhow::Result<()> {
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc(&indoc! {"
            keymap:
                - remap:
                    f12:
                      set_mode: \"newline\\ncarriage\\rbackspace\\\\\"

            ",
        })?
        .build()?;

    assert_eq!("ok\n", ctrl.ipc_client(vec!["key", "--scope", "remap", "f12"])?);
    assert_eq!("newline\\ncarriage\\rbackspace\\\\\n", ctrl.ipc_client(vec!["get-mode"])?);

    ctrl.kill()
}

#[test]
pub fn e2e_ipc_inject_invalid_key() -> anyhow::Result<()> {
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc("")?
        .build()?;
    assert_eq!("err invalid key: Unknown key 'abcdef'\n", ctrl.ipc_client_failure(vec!["key", "abcdef"])?);
    assert_eq!(
        "err invalid key: Unknown key 'newline\\ncarriage\\rbackspace\\\\'\n",
        ctrl.ipc_client_failure(vec!["key", "newline\ncarriage\rbackspace\\"])?
    );
    ctrl.kill()
}

#[test]
pub fn e2e_ipc_key_injection() -> anyhow::Result<()> {
    let mut ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc(&indoc! {"
            modmap:
                - remap:
                    f23: []
                    f24: []
                    a: b
            ",
        })?
        .build()?;

    // Unmapped
    assert_eq!("ok\n", ctrl.ipc_client(vec!["key", "f23"])?);
    assert_eq!("ok\n", ctrl.ipc_client(vec!["key", "--scope", "raw", "f24"])?);
    // Keys gets remapped
    assert_eq!("ok\n", ctrl.ipc_client(vec!["key", "--scope", "remap", "a"])?);

    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_B)?,
        indoc! {"
            f23:1
            f23:0
            f24:1
            f24:0
            b:1
            b:0
        "},
    );

    // Default sidedness for single keys
    assert_eq!("ok\n", ctrl.ipc_client(vec!["key", "shift"])?);
    assert_eq!(
        "err invalid key: Modifiers must have left/right specified when used as key: 'shift'\n",
        ctrl.ipc_client_failure(vec!["key", "ctrl-shift"])?
    );

    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_LEFTSHIFT)?,
        indoc! {"
            leftshift:1
            leftshift:0
        "},
    );

    // Invalid multiplicity
    assert_eq!("err repeat count must be 1..=16\n", ctrl.ipc_client_failure(vec!["key", "a*0"])?);
    assert_eq!("err repeat count must be 1..=16\n", ctrl.ipc_client_failure(vec!["key", "a*17"])?);

    // Muliplicity
    assert_eq!("ok\n", ctrl.ipc_client(vec!["key", "a*3"])?);
    assert_eq!("ok\n", ctrl.ipc_client(vec!["key", "ctrl-b*2"])?);

    assert_events(
        ctrl.fetch()?,
        indoc! {"
            a:1
            a:0
            a:1
            a:0
            a:1
            a:0
            leftctrl:1
            b:1
            b:0
            leftctrl:0
            leftctrl:1
            b:1
            b:0
            leftctrl:0
        "},
    );

    ctrl.kill()
}

#[test]
pub fn e2e_ipc_matching_device() -> anyhow::Result<()> {
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc(&indoc! {"
            keymap:
                - device: { only: my-kbd }
                  remap:
                    f12: { action: exit }
            ",
        })?
        .build()?;

    assert_eq!("ok\n", ctrl.ipc_client(vec!["key", "--scope", "remap", "--device", "my-kbd", "f12"])?);
    ctrl.wait_for_output()?;
    Ok(())
}

#[test]
pub fn e2e_ipc_up_down_variants() -> anyhow::Result<()> {
    let mut ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc("")?
        .build()?;

    assert_eq!("ok\n", ctrl.ipc_client(vec!["keydown", "ctrl+a"])?);
    assert_eq!("ok\n", ctrl.ipc_client(vec!["keyup", "ctrl+a"])?);
    assert_eq!("ok\n", ctrl.ipc_client(vec!["key", "win+c"])?);

    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_LEFTMETA)?,
        indoc! {"
            leftctrl:1
            a:1
            a:0
            leftctrl:0
            leftmeta:1
            c:1
            c:0
            leftmeta:0
        "},
    );

    ctrl.kill()
}

#[test]
pub fn e2e_ipc_remap_to_actions() -> anyhow::Result<()> {
    let ctrl = XremapController::builder()
        .allow_stdio_errors(true)
        .ipc_inject(true)
        .config_with_ipc(&indoc! {"
            keymap:
                - remap:
                    f11: { close_apps: foo }
                    f12: { close_apps: fail_with_this_app_class }
            ",
        })?
        .build()?;

    assert_eq!("ok\n", ctrl.ipc_client(vec!["key", "--scope", "remap", "f11"])?);
    assert_eq!(
        "err Failed as told: fail_with_this_app_class\n",
        ctrl.ipc_client_failure(vec!["key", "--scope", "remap", "f12"])?
    );

    assert!(ctrl
        .kill_for_output()?
        .stdout
        .contains("DeviceTestClient::close_windows_by_app_class() called with: foo"));

    ctrl.kill()
}

#[test]
pub fn e2e_ipc_sleep_pauses_but_keeps_the_daemon_responsive() -> anyhow::Result<()> {
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc("")?
        .build()?;

    let start = Instant::now();
    assert_eq!("ok\n", ctrl.ipc_client(vec!["sleep", "100"])?);
    assert!(Instant::now().duration_since(start).as_millis() > 100);

    assert_eq!("err sleep takes 1..=5000 milliseconds\n", ctrl.ipc_client_failure(vec!["sleep", "5001"])?);

    assert_eq!("pong\n", ctrl.ipc_client(vec!["ping"])?);
    ctrl.kill()
}

#[test]
pub fn e2e_ipc_pointer_commands() -> anyhow::Result<()> {
    let mut ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc("")?
        .build()?;

    assert_eq!("ok\n", ctrl.ipc_client(vec!["wheel", "-2"])?);
    assert_events(ctrl.fetch()?, "rel_wheel:-2\n");

    assert_eq!("ok\n", ctrl.ipc_client(vec!["hwheel", "1"])?);
    assert_events(ctrl.fetch()?, "rel_hwheel:1\n");

    assert_eq!("err unknown button: up (left/middle/right)\n", ctrl.ipc_client_failure(vec!["click", "up"])?);
    assert_eq!("ok\n", ctrl.ipc_client(vec!["click", "left"])?);
    assert_eq!("ok\n", ctrl.ipc_client(vec!["click", "middle", "right"])?);

    let buttons = indoc! {"
            btn_left:1
            btn_left:0
            btn_middle:1
            btn_middle:0
            btn_right:1
            btn_right:0
        "};

    assert_events(ctrl.fetch()?, buttons);

    assert_eq!("ok\n", ctrl.ipc_client(vec!["click", "1"])?);
    assert_eq!("ok\n", ctrl.ipc_client(vec!["click", "2"])?);
    assert_eq!("ok\n", ctrl.ipc_client(vec!["click", "3"])?);
    assert_events(ctrl.fetch()?, buttons);

    assert_eq!("ok\n", ctrl.ipc_client(vec!["mousemove", "0", "0"])?);
    ctrl.kill()
}

#[test]
pub fn e2e_ipc_wheel_requires_enable_wheel() -> anyhow::Result<()> {
    // Without `enable_wheel` the output device has no REL_WHEEL/HWHEEL axis,
    // and an emit on an unregistered axis is silently dropped, so the command
    // must fail loudly instead of replying `ok`.
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc("enable_wheel: false")?
        .build()?;

    let wheel_error = "err wheel events are disabled (set `enable_wheel: true` to inject them)\n";
    assert_eq!(wheel_error, ctrl.ipc_client_failure(vec!["wheel", "1"])?);
    assert_eq!(wheel_error, ctrl.ipc_client_failure(vec!["hwheel", "1"])?);
    // Pointer movement and clicks do not need the wheel axes.
    assert_eq!("ok\n", ctrl.ipc_client(vec!["mousemove", "0", "0"])?);
    ctrl.kill()
}

#[test]
pub fn e2e_ipc_paste() -> anyhow::Result<()> {
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .env_var("MOCK_CLIPBOARD", "1")
        .config_with_ipc("")?
        .build()?;

    assert_eq!("ok\n", ctrl.ipc_client(vec!["paste", "hello"])?);

    // Paste by stdin
    let stdio = ctrl
        .ipc_client_with(vec!["paste", "--stdin"], Some("stdin-hello".into()))?
        .wait_for_output()?;
    assert_eq!("ok\n", stdio.stdout);

    let stdio = ctrl.kill_for_output()?;
    assert!(stdio.stdout.contains("Writing to clipboard: hello"));
    assert!(stdio.stdout.contains("Writing to clipboard: stdin-hello"));
    assert!(!stdio.stdout.contains("Reading clipboard data"));

    Ok(())
}

#[test]
pub fn e2e_ipc_paste_validation() -> anyhow::Result<()> {
    // Failing clipboard helpers keep the error deterministic without touching
    // the real clipboard or pasting into the session.
    let helpers = std::env::temp_dir().join(format!("xremap-ipc-helpers-{}", fastrand::u64(..)));
    std::fs::create_dir_all(&helpers)?;
    for name in ["wl-copy", "xsel", "xclip"] {
        let helper = helpers.join(name);
        std::fs::write(&helper, "#!/bin/sh\nexit 1\n")?;
        std::fs::set_permissions(&helper, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    }
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .env_var("XREMAP_TEST_NO_ARBOARD", "1")
        .env_var("PATH", &helpers.to_string_lossy())
        .config_with_ipc("")?
        .build()?;

    assert_eq!("err paste requires text\n", ctrl.ipc_client_failure(vec!["paste", ""])?);
    assert_eq!(
        "err invalid paste combo: unknown modifier: nope\n",
        ctrl.ipc_client_failure(vec!["paste", "--paste", "nope+hi", "hi"])?
    );
    let failure = ctrl.ipc_client_failure(vec!["paste", "hi"])?;
    assert!(failure.starts_with("err failed to write clipboard: "), "{failure:?}");
    // The daemon keeps serving after the command-local error.
    assert_eq!("pong\n", ctrl.ipc_client(vec!["ping"])?);
    std::fs::remove_dir_all(&helpers).ok();
    ctrl.kill()
}
