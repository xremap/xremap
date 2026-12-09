// Watch not support in freebsd
#![cfg(all(feature = "device-test", target_os = "linux"))]

use crate::common::{assert_events, containsn, key_press, key_release, xremap_controller::XremapController};
use evdev::KeyCode;
use indoc::indoc;
use std::fs::OpenOptions;
use std::io::Write;
use std::time::Instant;
mod common;

#[test]
pub fn e2e_watch_config() -> anyhow::Result<()> {
    let mut ctrl = XremapController::builder().watch_config("")?.build()?;

    std::fs::write(
        &ctrl.get_config_file(),
        indoc! {"
          keymap:
            - remap:
                f12: key_1
        "},
    )?;

    std::thread::sleep(std::time::Duration::from_millis(20));

    ctrl.emit_events(&vec![key_press(KeyCode::KEY_F12)])?;

    assert_events(
        ctrl.fetch()?,
        indoc! {"
            1:1
            1:0
        "},
    );

    assert!(ctrl.kill_for_output()?.stdout.contains("Config Reloaded"));

    Ok(())
}

#[test]
pub fn e2e_old_config_remains_active_when_error() -> anyhow::Result<()> {
    let mut ctrl = XremapController::builder()
        .allow_stdio_errors(true)
        .watch_config(indoc! {"
              config_watch_debounce_ms: 10
              keymap:
                - remap:
                    f12: key_1
            "})?
        .build()?;

    std::fs::write(&ctrl.get_config_file(), "partial_config")?;

    std::thread::sleep(std::time::Duration::from_millis(20));

    // This is fragile without debounce, because the file write can cause
    // two events. One with an empty file and one with the new content.
    // This means xremap drops the old and replaces it with a 'blank' config,
    // instead of leaving the old in place.
    ctrl.emit_events(&vec![key_press(KeyCode::KEY_F12), key_release(KeyCode::KEY_F12)])?;

    assert_events(
        ctrl.fetch()?,
        indoc! {"
            1:1
            1:0
        "},
    );

    // Successful config can be restored
    std::fs::write(
        &ctrl.get_config_file(),
        indoc! {"
          keymap:
            - remap:
                f12: key_2
        "},
    )?;

    std::thread::sleep(std::time::Duration::from_millis(20));

    ctrl.emit_events(&vec![key_press(KeyCode::KEY_F12)])?;

    assert_events(
        ctrl.fetch()?,
        indoc! {"
            2:1
            2:0
        "},
    );

    ctrl.kill()
}

#[test]
pub fn e2e_config_watch_is_debounced() -> anyhow::Result<()> {
    let mut ctrl = XremapController::builder()
        .watch_config("config_watch_debounce_ms: 10")?
        .build()?;

    let start_write = Instant::now();

    std::fs::write(&ctrl.get_config_file(), "")?;
    std::fs::write(&ctrl.get_config_file(), "partial_config")?;
    std::fs::write(&ctrl.get_config_file(), "")?;
    std::fs::write(&ctrl.get_config_file(), "other problem")?;
    std::fs::write(
        &ctrl.get_config_file(),
        indoc! {"
        keymap:
          - remap:
              f12: key_1
        "},
    )?;

    let write_duration = Instant::now().duration_since(start_write);
    println!("write duration: {:?}", write_duration);

    if write_duration > std::time::Duration::from_millis(10) {
        // Github tests have been observed to take around 100ms to complete
        // write IO for this test case. But this test only makes sense
        // if the writes are faster than the debounce value.
        println!("Test cancelled. IO is too slow.");
        ctrl.allow_stdio_errors = true; // Errors are not relevant.
        return ctrl.kill();
    }

    std::thread::sleep(std::time::Duration::from_millis(20));

    ctrl.emit_events(&vec![key_press(KeyCode::KEY_F12)])?;

    assert_events(
        ctrl.fetch()?,
        indoc! {"
            1:1
            1:0
        "},
    );

    let stdout = ctrl.kill_for_output()?.stdout;

    assert!(containsn(1, &stdout, "Config Reloaded"));

    Ok(())
}

#[test]
pub fn e2e_config_watch_with_notifications() -> anyhow::Result<()> {
    let config = indoc! {"
            notifications: true
            config_watch_debounce_ms: 10
        "};

    let mut ctrl = XremapController::builder()
        .allow_stdio_errors(true)
        .watch_config(config)?
        .build()?;

    std::fs::write(&ctrl.get_config_file(), "partial_config")?;

    std::thread::sleep(std::time::Duration::from_millis(20));

    std::fs::write(&ctrl.get_config_file(), config)?;

    std::thread::sleep(std::time::Duration::from_millis(20));

    let stdout = ctrl.kill_for_output()?.stdout;

    assert!(containsn(2, &stdout, r#"["notify-send", "-a", "xremap", "Ready"]"#));
    assert!(containsn(1, &stdout, r#"["notify-send", "-a", "xremap", "Config error""#));
    assert!(containsn(1, &stdout, "Config Reloaded"));

    Ok(())
}

#[test]
pub fn e2e_config_file_deleted_and_created() -> anyhow::Result<()> {
    // Many editors will delete and recreate the file when saving.
    let mut ctrl = XremapController::builder()
        // notify gives warnings.
        .allow_stdio_errors(true)
        .watch_config(indoc! {"
          modmap:
            - remap:
                f12: key_1
        "})?
        .build()?;

    // Old config remains in effect at delete.
    std::fs::remove_file(&ctrl.get_config_file())?;
    std::thread::sleep(std::time::Duration::from_millis(20));
    ctrl.emit_events(&vec![key_press(KeyCode::KEY_F12), key_release(KeyCode::KEY_F12)])?;
    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_1)?,
        indoc! {"
            1:1
            1:0
        "},
    );

    // Recreated file is used
    std::fs::write(
        &ctrl.get_config_file(),
        indoc! {"
          modmap:
            - remap:
                f12: key_2
        "},
    )?;
    std::thread::sleep(std::time::Duration::from_millis(20));
    ctrl.emit_events(&vec![key_press(KeyCode::KEY_F12), key_release(KeyCode::KEY_F12)])?;
    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_2)?,
        indoc! {"
            2:1
            2:0
        "},
    );

    ctrl.kill()
}

#[test]
pub fn e2e_config_file_appended() -> anyhow::Result<()> {
    let mut ctrl = XremapController::builder().watch_config("")?.build()?;

    writeln!(
        OpenOptions::new()
            .write(true)
            .append(true)
            .open(&ctrl.get_config_file())?,
        indoc! {"
          modmap:
            - remap:
                f12: key_1
        "}
    )?;
    std::thread::sleep(std::time::Duration::from_millis(20));
    ctrl.emit_events(&vec![key_press(KeyCode::KEY_F12), key_release(KeyCode::KEY_F12)])?;
    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_1)?,
        indoc! {"
            1:1
            1:0
        "},
    );

    ctrl.kill()
}

#[test]
pub fn e2e_rename_file_into_config_file() -> anyhow::Result<()> {
    let mut ctrl = XremapController::builder().watch_config("")?.build()?;

    std::fs::remove_file(&ctrl.get_config_file())?;
    std::thread::sleep(std::time::Duration::from_millis(20));

    let sibling = format!("{}.1", ctrl.get_config_file());
    std::fs::write(
        &sibling,
        indoc! {"
          modmap:
            - remap:
                f12: key_1
        "},
    )?;
    std::thread::sleep(std::time::Duration::from_millis(20));

    std::fs::rename(&sibling, ctrl.get_config_file())?;
    std::thread::sleep(std::time::Duration::from_millis(20));

    ctrl.emit_events(&vec![key_press(KeyCode::KEY_F12), key_release(KeyCode::KEY_F12)])?;
    assert_events(
        ctrl.fetch_until_key(KeyCode::KEY_1)?,
        indoc! {"
            1:1
            1:0
        "},
    );

    ctrl.kill()
}

#[test]
pub fn e2e_changing_sibling_file_does_not_reload() -> anyhow::Result<()> {
    let mut ctrl = XremapController::builder().watch_config("")?.build()?;

    let sibling = format!("{}.1", ctrl.get_config_file());
    let sibling2 = format!("{}.2", ctrl.get_config_file());

    std::fs::write(&sibling, "irrelevant content")?;
    std::thread::sleep(std::time::Duration::from_millis(100));

    writeln!(OpenOptions::new().write(true).append(true).open(&sibling)?, "A new line!")?;
    std::thread::sleep(std::time::Duration::from_millis(100));

    std::fs::rename(&sibling, &sibling2)?;
    std::thread::sleep(std::time::Duration::from_millis(100));

    std::fs::remove_file(&sibling2)?;
    std::thread::sleep(std::time::Duration::from_millis(100));

    let stdout = ctrl.kill_for_output()?.stdout;
    assert!(containsn(0, &stdout, "Config Reloaded"));

    Ok(())
}
