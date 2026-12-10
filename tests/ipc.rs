#![cfg(feature = "device-test")]

use crate::common::xremap_controller::XremapController;
use crate::common::{assert_events, key_press};
use evdev::KeyCode;
use indoc::indoc;
use std::io::{BufRead, BufReader, Error, ErrorKind, Write};
use std::os::unix::net::UnixStream;
use std::time::Instant;

mod common;

const ABOVE_MAX_CONNECTIONS: u8 = 100; // Max is 64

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

    // Ipc client changed mode, so now exit is possible.
    ctrl.emit_events(&vec![key_press(KeyCode::KEY_F12)])?;
    ctrl.wait_for_output()?;
    Ok(())
}

#[test]
pub fn e2e_ipc_serial_connections() -> anyhow::Result<()> {
    let mut ctrl = XremapController::builder()
        .config_with_ipc(&indoc! {"
            keymap:
                - mode: new_mode
                  remap:
                    f12: { action: exit }
            ",
        })?
        .build()?;

    // No problem as long they are closed serially.
    for _ in 0..ABOVE_MAX_CONNECTIONS {
        assert_eq!("default\n", ctrl.ipc_client(vec!["get-mode"])?);
    }

    // Now also change mode
    for i in 0..ABOVE_MAX_CONNECTIONS {
        let mode = format!("new_mode_{i}");
        assert_eq!("ok\n", ctrl.ipc_client(vec!["set-mode", &mode])?);
        assert_eq!(format!("{mode}\n"), ctrl.ipc_client(vec!["get-mode"])?);
    }

    // Check key handling still works
    assert_eq!("ok\n", ctrl.ipc_client(vec!["set-mode", "new_mode"])?);
    ctrl.emit_events(&vec![key_press(KeyCode::KEY_F12)])?;
    ctrl.wait_for_output()?;
    Ok(())
}

#[test]
pub fn e2e_ipc_max_connections() -> anyhow::Result<()> {
    let mut ctrl = XremapController::builder()
        .config_with_ipc(&indoc! {"
            keymap:
                - mode: new_mode
                  remap:
                    f12: { action: exit }
            ",
        })?
        .build()?;

    // Expect all requests to succeed until they start all to fail.
    let mut max_reached = false;
    let mut streams = vec![];
    for _ in 0..ABOVE_MAX_CONNECTIONS {
        let reader = UnixStream::connect(ctrl.get_ipc_path()).and_then(|mut stream| {
            stream.write_all(b"get-mode\n")?;
            let mut reader = BufReader::new(stream);
            let mut reply = String::new();
            reader.read_line(&mut reply)?;
            if reply.is_empty() {
                return Err(Error::new(ErrorKind::Other, "xremap closed the connection before replying"));
            }
            Ok(reader)
        });
        match reader {
            Ok(_) => assert!(!max_reached),
            Err(_) => max_reached = true,
        };
        // Keep connections open. Alternative could be `--keep-alive`
        // argument to `xremap-cli get-mode`
        streams.push(reader);
    }

    assert!(max_reached);

    // Free up connections to xremap, so functionality is restored
    drop(streams);
    assert_eq!("default\n", ctrl.ipc_client(vec!["get-mode"])?);

    // Check key handling still works
    assert_eq!("ok\n", ctrl.ipc_client(vec!["set-mode", "new_mode"])?);
    ctrl.emit_events(&vec![key_press(KeyCode::KEY_F12)])?;
    ctrl.wait_for_output()?;
    Ok(())
}

#[test]
pub fn e2e_ipc_key_injection_is_disabled_by_default() -> anyhow::Result<()> {
    let ctrl = XremapController::builder().config_with_ipc("")?.build()?;

    // Injection requires `ipc.inject: true`; the daemon must stay up.
    assert_eq!("err injection disabled\n", ctrl.ipc_client_failure(vec!["key", "f24"])?);
    assert_eq!("err injection disabled\n", ctrl.ipc_client_failure(vec!["keydown", "shift"])?);
    assert_eq!("err injection disabled\n", ctrl.ipc_client_failure(vec!["sleep", "1"])?);
    assert_eq!("pong\n", ctrl.ipc_client(vec!["ping"])?);
    ctrl.kill()
}

#[test]
pub fn e2e_ipc_inject_invalid_key_cur() -> anyhow::Result<()> {
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc("")?
        .build()?;
    assert_eq!("err invalid key: Unknown key 'abcdef'\n", ctrl.ipc_client_failure(vec!["key", "abcdef"])?);
    ctrl.kill()
}

#[test]
pub fn e2e_ipc_injected_keys_bypass_remapping_by_default() -> anyhow::Result<()> {
    let mut ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc(&indoc! {"
            keymap:
                - remap:
                    f23: null
                    f24: null
            ",
        })?
        .build()?;

    assert_eq!("ok\n", ctrl.ipc_client(vec!["key", "f23"])?);
    assert_eq!("ok\n", ctrl.ipc_client(vec!["key", "--scope", "raw", "f24"])?);

    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_F24)?,
        indoc! {"
            f23:1
            f23:0
            f24:1
            f24:0
        "},
    );

    ctrl.kill()
}

#[test]
pub fn e2e_ipc_injected_keys_enter_the_keymap() -> anyhow::Result<()> {
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc(&indoc! {"
            keymap:
                - remap:
                    f24: { action: exit }
            ",
        })?
        .build()?;

    // `keydown`/`keyup` are accepted; the injected key then flows through the
    // keymap (scope `remap`) and triggers the configured exit. The raw scope
    // bypasses the pipeline, so the mapping would not match.
    assert_eq!("ok\n", ctrl.ipc_client(vec!["keydown", "--scope", "remap", "f24"])?);
    ctrl.wait_for_output()?;
    Ok(())
}

#[test]
pub fn e2e_ipc_sleep_pauses_but_keeps_the_daemon_responsive() -> anyhow::Result<()> {
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc(&indoc! {"
            keymap:
                - remap:
                    f12: { action: exit }
            ",
        })?
        .build()?;

    let start = Instant::now();
    assert_eq!("ok\n", ctrl.ipc_client(vec!["sleep", "100"])?);
    assert!(Instant::now().duration_since(start).as_millis() > 100);
    assert_eq!("pong\n", ctrl.ipc_client(vec!["ping"])?);
    ctrl.kill()
}

#[test]
pub fn e2e_ipc_pointer_commands() -> anyhow::Result<()> {
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc(&indoc! {"
            keymap:
                - remap:
                    f12: { action: exit }
            ",
        })?
        .build()?;

    // Zero amounts keep the test from moving the harness's pointer.
    assert_eq!("ok\n", ctrl.ipc_client(vec!["wheel", "0"])?);
    assert_eq!("ok\n", ctrl.ipc_client(vec!["hwheel", "0"])?);
    assert_eq!("ok\n", ctrl.ipc_client(vec!["mousemove", "0", "0"])?);
    assert_eq!("err unknown button: up (left/middle/right)\n", ctrl.ipc_client_failure(vec!["click", "up"])?);
    ctrl.kill()
}

#[test]
pub fn e2e_ipc_wheel_requires_enable_wheel() -> anyhow::Result<()> {
    // Without `enable_wheel` the output device has no REL_WHEEL/HWHEEL axis,
    // and an emit on an unregistered axis is silently dropped, so the command
    // must fail loudly instead of replying `ok`.
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc(&indoc! {"
            enable_wheel: false
            keymap:
                - remap:
                    f12: { action: exit }
            ",
        })?
        .build()?;

    let wheel_error = "err wheel events are disabled (set `enable_wheel: true` to inject them)\n";
    assert_eq!(wheel_error, ctrl.ipc_client_failure(vec!["wheel", "1"])?);
    assert_eq!(wheel_error, ctrl.ipc_client_failure(vec!["hwheel", "1"])?);
    // Pointer movement and clicks do not need the wheel axes.
    assert_eq!("ok\n", ctrl.ipc_client(vec!["mousemove", "0", "0"])?);
    ctrl.kill()
}

#[test]
#[cfg(feature = "ipc-type")]
pub fn e2e_ipc_type_rejects_bad_arguments() -> anyhow::Result<()> {
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc(&indoc! {"
            keymap:
                - remap:
                    f12: { action: exit }
            ",
        })?
        .build()?;

    // Validation happens before any key is emitted.
    assert_eq!(
        "err unknown method 'bogus' (expected keys, compose or unicode)\n",
        ctrl.ipc_client_failure(vec!["type", "--method", "bogus", "hi"])?
    );
    assert_eq!("err type requires text\n", ctrl.ipc_client_failure(vec!["type", ""])?);
    ctrl.kill()
}

#[test]
#[cfg(not(feature = "ipc-type"))]
pub fn e2e_ipc_type_requires_the_feature() -> anyhow::Result<()> {
    // Without `ipc-type` the command family stays in the wire format but
    // reports that this build cannot type.
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .config_with_ipc(&indoc! {"
            keymap:
                - remap:
                    f12: { action: exit }
            ",
        })?
        .build()?;

    assert_eq!(
        "err type support is not compiled in (build with `--features ipc-type`)\n",
        ctrl.ipc_client_failure(vec!["type", "hi"])?
    );
    ctrl.kill()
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
        .config_with_ipc(&indoc! {"
            keymap:
                - remap:
                    f12: { action: exit }
            ",
        })?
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
