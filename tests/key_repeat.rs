#![cfg(feature = "device-test")]

use crate::common::xremap_controller::XremapController;
use crate::common::{assert_events, key_press, key_release};
use anyhow::Result;
use evdev::{EventType, InputEvent, KeyCode as Key};
use indoc::indoc;
use std::thread;
use std::time::Duration;

mod common;

// The virtual input device used by the tests doesn't emit repeat events itself.

// Time for xremap to handle the last events, before the output is fetched.
const SETTLE: Duration = Duration::from_millis(100);

fn count_key_events(events: &[InputEvent], key: Key, value: i32) -> usize {
    events
        .iter()
        .filter(|event| event.event_type() == EventType::KEY && event.code() == key.code() && event.value() == value)
        .count()
}

#[test]
fn e2e_keymap_action_is_not_repeated_by_default() -> Result<()> {
    let mut ctrl = XremapController::builder()
        .config(indoc! {"
                keymap:
                    - remap:
                        kp7: key_3
                "})?
        .build()?;

    ctrl.emit_events(&vec![key_press(Key::KEY_KP7)])?;
    thread::sleep(Duration::from_millis(200));
    ctrl.emit_events(&vec![key_release(Key::KEY_KP7)])?;

    assert_events(
        ctrl.fetch()?,
        indoc! {"
            3:1
            3:0
        "},
    );

    ctrl.kill()
}

#[test]
fn e2e_keymap_action_is_repeated_while_held() -> Result<()> {
    let mut ctrl = XremapController::builder()
        .config(indoc! {"
                emulate_key_repeat:
                    delay_ms: 50
                    interval_ms: 10
                keymap:
                    - remap:
                        kp7: key_3
                "})?
        .build()?;

    ctrl.emit_events(&vec![key_press(Key::KEY_KP7)])?;
    thread::sleep(Duration::from_millis(300));
    ctrl.emit_events(&vec![key_release(Key::KEY_KP7)])?;
    thread::sleep(SETTLE);

    let events = ctrl.fetch()?;

    // The exact number depends on timing, so only check that it clearly repeated.
    let presses = count_key_events(&events, Key::KEY_3, 1);
    assert!(presses >= 5, "Expected the action to repeat, but it was pressed {presses} time(s)");
    assert_eq!(presses, count_key_events(&events, Key::KEY_3, 0));

    // Nothing is repeated after release.
    thread::sleep(Duration::from_millis(100));
    assert_events(ctrl.fetch()?, "");

    ctrl.kill()
}

// FreeBSD drops repeat events on devices that don't declare `EV_REP`, like xremap's output device.
#[cfg(target_os = "linux")]
#[test]
fn e2e_key_without_remap_is_repeated_while_held() -> Result<()> {
    let mut ctrl = XremapController::builder()
        .config(indoc! {"
                emulate_key_repeat:
                    delay_ms: 50
                    interval_ms: 10
                "})?
        .build()?;

    ctrl.emit_events(&vec![key_press(Key::KEY_KP7)])?;
    thread::sleep(Duration::from_millis(300));
    ctrl.emit_events(&vec![key_release(Key::KEY_KP7)])?;
    thread::sleep(SETTLE);

    let events = ctrl.fetch()?;

    assert_eq!(count_key_events(&events, Key::KEY_KP7, 1), 1);
    assert!(count_key_events(&events, Key::KEY_KP7, 2) >= 5, "Expected repeat events");
    assert_eq!(count_key_events(&events, Key::KEY_KP7, 0), 1);

    ctrl.kill()
}

#[test]
fn e2e_released_key_is_not_repeated_after_slow_action() -> Result<()> {
    // The action takes longer than the repeat delay, so the timer has expired when the release is read.
    let mut ctrl = XremapController::builder()
        .config(indoc! {"
                emulate_key_repeat:
                    delay_ms: 50
                    interval_ms: 10
                keymap:
                    - remap:
                        kp7: [key_3, { sleep: 200 }, key_4]
                "})?
        .build()?;

    // The key is released while the action is running.
    ctrl.emit_events(&vec![key_press(Key::KEY_KP7)])?;
    thread::sleep(Duration::from_millis(30));
    ctrl.emit_events(&vec![key_release(Key::KEY_KP7)])?;
    thread::sleep(Duration::from_millis(600));

    assert_events(
        ctrl.fetch()?,
        indoc! {"
            3:1
            3:0
            4:1
            4:0
        "},
    );

    ctrl.kill()
}

// Only possible on Linux, because FreeBSD drops repeat events on devices that don't declare `EV_REP`.
#[cfg(target_os = "linux")]
#[test]
fn e2e_device_that_repeats_by_itself_is_not_repeated_twice() -> Result<()> {
    // A device can send repeat events without declaring it, e.g. the output device of a key remapper.
    let mut ctrl = XremapController::builder()
        .config(indoc! {"
                emulate_key_repeat:
                    delay_ms: 50
                    interval_ms: 10
                keymap:
                    - remap:
                        kp7: key_3
                "})?
        .build()?;

    let repeat = InputEvent::new(EventType::KEY.0, Key::KEY_KP7.code(), 2);

    ctrl.emit_events(&vec![key_press(Key::KEY_KP7), repeat])?;
    thread::sleep(Duration::from_millis(300));
    ctrl.emit_events(&vec![key_release(Key::KEY_KP7)])?;
    thread::sleep(SETTLE);

    assert_events(
        ctrl.fetch()?,
        indoc! {"
            3:1
            3:0
            3:1
            3:0
        "},
    );

    ctrl.kill()
}
