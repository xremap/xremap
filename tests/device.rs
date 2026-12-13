#![cfg(feature = "device-test")]

use crate::common::xremap_controller::{InputDeviceFilter, XremapController};
use crate::common::{
    assert_err, assert_events, assert_str_contains, get_random_device_name, get_raw_device_pair, get_virtual_device,
    key_press, key_release, try_fetch_events, wait_for_device, wait_for_grabbed,
};
use anyhow::Result;
use evdev::uinput::VirtualDevice;
use evdev::{Device, KeyCode as Key};
use indoc::indoc;
use nix::libc::EBUSY;
use std::time::Duration;
use xremap::private::select_input_devices;

mod common;

#[test]
pub fn test_no_input_device_match() {
    let device_filter = vec!["match_nothing".into()];

    assert_err(
        "Failed to prepare input devices: No device was selected!",
        select_input_devices(&device_filter, &vec![], false, false, "own_device"),
    );
}

#[test]
pub fn test_device_filter_overwrites_keyboard_and_mouse_check() -> Result<()> {
    // Create device, that will not be selected automatically.
    let name = get_random_device_name();
    let _device = VirtualDevice::builder()?.name(&name).build()?;
    let _ = wait_for_device(&name)?;

    // Selects the device, because filter overwrites the automatic selection rules.
    let names: Vec<String> = select_input_devices(&[name.clone()], &vec![], false, false, "own_device")?
        .iter()
        .map(|(_, device)| device.device_name().to_string())
        .collect();

    assert_eq!(vec![name], names);

    Ok(())
}

#[test]
pub fn test_device_that_does_not_exist() -> Result<()> {
    // The device path doesn't exist, so will not cause other errors than no devices selected
    let ctrl = XremapController::builder()
        .allow_stdio_errors(true)
        .not_open_for_fetch()
        .input_device(InputDeviceFilter::CustomFilter {
            filter: "/dev/input/event99".into(),
        })
        .build()?;

    let output = ctrl.wait_for_output()?;

    assert_str_contains("Failed to prepare input devices", &output.stderr);

    Ok(())
}

#[test]
pub fn test_device_that_is_already_grabbed() -> Result<()> {
    let (mut input, output) = get_raw_device_pair()?;

    let ctrl = XremapController::builder()
        .allow_stdio_errors(true)
        .not_open_for_fetch()
        .input_device(InputDeviceFilter::CustomFilter {
            filter: output.path.to_string_lossy().into(),
        })
        .build()?;

    let output = ctrl.wait_for_output()?;
    input.ungrab()?;

    assert_str_contains("Failed to prepare input devices", &output.stderr);
    assert_str_contains("busy", &output.stderr);
    assert_str_contains("Another program might have grabbed the device", &output.stderr);

    Ok(())
}

#[test]
pub fn test_last_device_removed_in_non_watch_mode() -> Result<()> {
    let mut ctrl = XremapController::builder().allow_stdio_errors(true).build()?;

    ctrl.close_input_device()?;

    // Can wait because xremap exits in this case
    let output = ctrl.wait_for_output()?;

    assert_str_contains("Last device was removed, and not watching for new devices", &output.stderr);

    Ok(())
}

pub fn help_test_wait_for_all_keys_up(two_keys: bool, expected: &str) -> Result<()> {
    let name = get_random_device_name();
    let mut device = get_virtual_device(&name)?;
    let mut input = Device::open(&device.path)?; // Open without grabbing

    // A key that likely has no effect
    device.device.emit(&[key_press(Key::BTN_TRIGGER_HAPPY1)])?;
    if two_keys {
        device.device.emit(&[key_press(Key::BTN_TRIGGER_HAPPY2)])?;
    }

    let ctrl = XremapController::builder()
        .not_open_for_fetch()
        .input_device(InputDeviceFilter::CustomFilter { filter: name.clone() })
        .build()?;

    // Allow xremap to go into wait-for-keys-loop
    std::thread::sleep(Duration::from_millis(100));

    // Allow xremap to grab
    device.device.emit(&[key_release(Key::BTN_TRIGGER_HAPPY1)])?;
    if two_keys {
        std::thread::sleep(Duration::from_millis(100));
        device.device.emit(&[key_release(Key::BTN_TRIGGER_HAPPY2)])?;
    }
    wait_for_grabbed(&device.path)?;
    std::thread::sleep(Duration::from_millis(100));

    // The release event was not swallowed by xremap
    let events = try_fetch_events(&mut input)?.unwrap();
    assert_events(events, &expected);

    ctrl.kill()
}

#[test]
pub fn test_wait_for_one_key_up() -> Result<()> {
    help_test_wait_for_all_keys_up(
        false,
        indoc! {"
            btn_trigger_happy1:1
            btn_trigger_happy1:0
        "},
    )
}

#[test]
pub fn test_wait_for_two_keys_up() -> Result<()> {
    help_test_wait_for_all_keys_up(
        true,
        indoc! {"
            btn_trigger_happy1:1
            btn_trigger_happy2:1
            btn_trigger_happy1:0
            btn_trigger_happy2:0
        "},
    )
}

#[test]
pub fn test_device_is_gone_before_call_to_all_keys_up() -> Result<()> {
    let name = get_random_device_name();
    let device = get_virtual_device(&name)?;

    let ctrl = XremapController::builder()
        .allow_stdio_errors(true)
        .not_open_for_fetch()
        // Increase range of race-condition.
        .env_var("TEST_SLEEP", "GRAB_BEFORE_ALL_KEYS_UP")
        .input_device(InputDeviceFilter::CustomFilter { filter: name.clone() })
        .build()?;

    std::thread::sleep(Duration::from_millis(300));

    // should happen before `all_keys_up()`, so a race-condition shows.
    drop(device);

    let output = ctrl.wait_for_output()?;
    assert_str_contains("Failed to prepare input devices: No device was selected!", &output.stderr);

    Ok(())
}

#[test]
pub fn e2e_pressed_keys_during_startup_then_drop() -> anyhow::Result<()> {
    for sleep_ramp in ["FETCH_EVENTS_BEFORE_ALL_KEYS_UP", "FETCH_EVENTS_BEFORE_GRAB"] {
        // Prepare device before start, because there's no watching.
        let name = get_random_device_name();
        let mut output = get_virtual_device(&name)?;
        output.device.emit(&[key_press(Key::BTN_TRIGGER_HAPPY1)])?;

        // xremap won't grab any devices, but go into grabbing-state for all.
        let ctrl = XremapController::builder()
            .allow_stdio_errors(true)
            // Increase range of race-condition.
            .env_var("TEST_SLEEP", sleep_ramp)
            .input_device(InputDeviceFilter::CustomFilter { filter: name.clone() })
            .build()?;

        output.device.emit(&[key_release(Key::BTN_TRIGGER_HAPPY1)])?;

        #[cfg(target_os = "freebsd")]
        std::thread::sleep(std::time::Duration::from_millis(300));

        drop(output);

        std::thread::sleep(std::time::Duration::from_millis(100));

        let output = ctrl.wait_for_output()?;
        assert_str_contains("Waiting for keys to be released on", &output.stdout);
        assert_str_contains("Found a removed device:", &output.stdout);
        assert_str_contains("Last device was removed, and not watching for new devices", &output.stderr);
    }

    Ok(())
}

#[test]
pub fn e2e_pressed_keys_during_startup_then_grab() -> anyhow::Result<()> {
    // Prepare device before start, because there's no watching.
    let name = get_random_device_name();
    let mut output = get_virtual_device(&name)?;
    let mut input = Device::open(&output.path)?; // Open without grabbing
    output.device.emit(&[key_press(Key::BTN_TRIGGER_HAPPY1)])?;

    // xremap won't grab any devices, but go into grabbing-state for all.
    let ctrl = XremapController::builder()
        .allow_stdio_errors(true)
        .input_device(InputDeviceFilter::CustomFilter { filter: name.clone() })
        .build()?;

    output.device.emit(&[key_release(Key::BTN_TRIGGER_HAPPY1)])?;
    match input.grab() {
        Ok(_) => {
            let output = ctrl.wait_for_output()?;
            assert_str_contains("Waiting for keys to be released on", &output.stdout);
            assert_str_contains("busy", &output.stderr);
            assert_str_contains("Another program might have grabbed the device", &output.stderr);
        }
        Err(err) => {
            // xremap grabbed first, so can't test anything.
            assert!(err.raw_os_error() == Some(EBUSY));
            ctrl.kill()?;
        }
    };

    Ok(())
}
