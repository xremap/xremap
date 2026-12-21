#![cfg(feature = "device-test")]

use crate::common::xremap_controller::XremapController;
use crate::common::{containsn, key_press};
use evdev::KeyCode;
use indoc::indoc;
use serde_json::json;
use std::io::{BufRead, BufReader, Error, ErrorKind, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

mod common;

const ABOVE_MAX_CONNECTIONS: u8 = 100; // Max is 64
const ABOVE_MAX_LINE_LEN: usize = 20000; // Max is 16384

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
                return Err(Error::other("xremap closed the connection before replying"));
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
pub fn e2e_ipc_slow_and_fast() -> anyhow::Result<()> {
    let ctrl = XremapController::builder().config_with_ipc("")?.build()?;
    let mut stream = ctrl.get_ipc_stream()?;
    let set_mode: Vec<u8> = json! ({"command": "set-mode", "mode": "new_mode"}).to_string().into();

    for char in set_mode {
        stream.write(&[char])?;
        assert_eq!("default\n", ctrl.ipc_client(vec!["get-mode"])?); // Fast is intermixed
        std::thread::sleep(Duration::from_millis(5));
    }
    stream.write(b"\n")?;

    // Slow mode change worked
    stream.assert_read("ok\n")?;
    assert_eq!("new_mode\n", ctrl.ipc_client(vec!["get-mode"])?);
    Ok(())
}

#[test]
pub fn e2e_ipc_invalid_utf8_does_not_close_connection() -> anyhow::Result<()> {
    let ctrl = XremapController::builder().config_with_ipc("")?.build()?;
    let mut stream = ctrl.get_ipc_stream()?;

    stream.write(b"\xff\n")?;
    stream.write_json(&json!({"command": "ping"}))?;

    stream.assert_read("err invalid UTF-8\n")?;
    stream.assert_read("pong\n")?;

    ctrl.kill()
}

#[test]
pub fn e2e_ipc_max_line_length() -> anyhow::Result<()> {
    let ctrl = XremapController::builder().config_with_ipc("")?.build()?;
    let mut stream = ctrl.get_ipc_stream()?;

    let mut data = vec![b'a'; ABOVE_MAX_LINE_LEN];
    data.push(b'\n');
    match stream.write(&data) {
        Err(err) if err.kind() == ErrorKind::BrokenPipe => {}
        result => result?,
    };

    stream.assert_read("err line too long\n")?;
    stream.assert_done()?;

    ctrl.kill()
}

#[test]
pub fn e2e_ipc_no_line_ending() -> anyhow::Result<()> {
    let ctrl = XremapController::builder().config_with_ipc("")?.build()?;
    let mut stream = ctrl.get_ipc_stream()?;

    let data = &[b'a'; ABOVE_MAX_LINE_LEN];
    match stream.write(data) {
        Err(err) if err.kind() == ErrorKind::BrokenPipe => {}
        result => result?,
    };

    stream.assert_read("err line too long\n")?;
    stream.assert_done()?;

    ctrl.kill()
}

#[test]
pub fn e2e_ipc_main_actions_and_reply_failure() -> anyhow::Result<()> {
    let ctrl = XremapController::builder()
        .ipc_inject(true)
        .allow_stdio_errors(true)
        .config_with_ipc(&indoc! {"
            keymap:
                - remap:
                    f11: { sleep: 100 }
                    f12: { action: exit }
            ",
        })?
        .build()?;

    // Cause reply-failure with no queued main_action.
    {
        ctrl.get_ipc_stream()?
            .write_json(&json! ({"command": "key", "scope": "remap", "combos": ["f11"] }))?;
    }

    // Request exit, then cause reply-failure.
    {
        ctrl.get_ipc_stream()?
            .write_json(&json! ({"command": "key", "scope": "remap", "combos": ["f11", "f12"] }))?;
    }

    assert!(containsn(2, &ctrl.wait_for_output()?.stderr, "xremap ipc: failed to write reply: Broken pipe"));

    Ok(())
}
