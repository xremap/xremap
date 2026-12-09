// Watch not support in freebsd
#![cfg(all(feature = "device-test", target_os = "linux"))]

use crate::common::xremap_controller::{InputDeviceFilter, XremapController};
use crate::common::{
    assert_str_contains, get_random_device_name, get_virtual_device, get_virtual_device_without_wait, key_press,
    key_release, wait_for_grabbed,
};
use evdev::KeyCode as Key;
use indoc::indoc;
use std::time::Duration;

mod common;

#[test]
pub fn e2e_match_nothing_in_watch_mode() -> anyhow::Result<()> {
    let ctrl = XremapController::builder()
        .input_device(InputDeviceFilter::CustomFilter {
            filter: "match_nothing".into(),
        })
        .watch(true)
        .build()?;

    assert!(ctrl
        .kill_for_output()?
        .stdout
        .contains("No device was selected, but --watch is waiting for new devices."));

    ctrl.kill()
}

#[test]
pub fn e2e_connecting_device_in_watch_mode() -> anyhow::Result<()> {
    let name = get_random_device_name();

    let mut ctrl = XremapController::builder()
        .input_device(InputDeviceFilter::CustomFilter { filter: name.clone() })
        .watch(true)
        .build()?;

    // xremap is ready and listening because of call to `open_output_device()`.
    ctrl.open_input_device(&name)?;

    let output = ctrl.kill_for_output()?;

    assert_str_contains("No device was selected, but --watch is waiting for new devices.", &output.stdout);
    // A poor test, that device is now selected.
    assert_str_contains(&format!(": {}", name), &output.stdout);

    ctrl.kill()
}

#[test]
pub fn e2e_connecting_two_devices_in_watch_mode() -> anyhow::Result<()> {
    let name = get_random_device_name();
    let name2 = format!("{name} 2");

    let mut ctrl = XremapController::builder()
        .input_device(InputDeviceFilter::CustomFilter { filter: name.clone() })
        .watch(true)
        .build()?;

    // xremap is ready and listening because of call to `open_output_device()`.
    // Reveals a race-condition
    ctrl.open_input_device(&name)?;

    let _dev1 = get_virtual_device(&name)?;
    let _dev2 = get_virtual_device(&name2)?;

    // Give time to handle the event, otherwise it's a race-condition whether
    //  kill or handling-disconnect happens first.
    std::thread::sleep(std::time::Duration::from_millis(200));

    let output = ctrl.kill_for_output()?;

    assert_str_contains(&format!(": {}", name), &output.stdout);
    assert_str_contains(&format!(": {}", name2), &output.stdout);

    Ok(())
}

#[test]
pub fn e2e_connect_devices_during_startup() -> anyhow::Result<()> {
    use crate::common::{assert_events, key_click, wait_for_device, wait_for_grabbed};

    let name = get_random_device_name();

    // There is no synchronization with xremap-startup, because of
    // a custom filter and `not_open_for_fetch()`.
    let mut ctrl = XremapController::builder()
        .config(indoc! {"
              keymap:
                - remap:
                    f12: A
            "})?
        .input_device(InputDeviceFilter::CustomFilter { filter: name.clone() })
        .not_open_for_fetch()
        .watch(true)
        .build()?;

    // Spam new devices
    let mut devices = vec![];
    for n in 0..10 {
        let name = format!("{name}_{n}");
        let dev = get_virtual_device_without_wait(&name)?;
        std::thread::sleep(Duration::from_millis(10));
        devices.push((name, dev));
    }

    // Synchronize with xremap
    ctrl.open_output_device()?;

    // Test devices go through xremap.
    for (name, mut dev) in devices {
        let (path, _) = wait_for_device(&name)?;
        wait_for_grabbed(&path)?;
        dev.emit(&key_click(Key::KEY_F12))?;
        assert_events(
            ctrl.fetch_until_key(Key::KEY_A)?,
            indoc! {"
                a:1
                a:0
            "},
        );
    }

    ctrl.kill()
}

#[test]
pub fn e2e_disconnecting_device_in_watch_mode() -> anyhow::Result<()> {
    let mut ctrl = XremapController::builder().watch(true).build()?;

    ctrl.close_input_device()?;

    // Give time to handle the event, otherwise it's a race-condition whether
    //  kill or handling-disconnect happens first.
    std::thread::sleep(std::time::Duration::from_millis(200));

    let output = ctrl.kill_for_output()?;

    assert_str_contains(
        &format!("Found a removed device: \"{}\"", ctrl.get_input_device_name().as_ref().unwrap()),
        &output.stdout,
    );

    Ok(())
}

#[test]
pub fn e2e_disconnecting_two_devices_in_watch_mode() -> anyhow::Result<()> {
    let name = get_random_device_name();
    let name2 = format!("{name} 2");

    let ctrl = {
        let _dev1 = get_virtual_device(&name)?;
        let _dev2 = get_virtual_device(&name2)?;

        let ctrl = XremapController::builder()
            .input_device(InputDeviceFilter::CustomFilter { filter: name.clone() })
            .watch(true)
            .build()?;

        ctrl

        // Devices will now be dropped
    };

    // Give time to handle the event, otherwise it's a race-condition whether
    //  kill or handling-disconnect happens first.
    std::thread::sleep(std::time::Duration::from_millis(200));

    let output = ctrl.kill_for_output()?;

    assert!(output.stdout.contains(&format!("Found a removed device: \"{}\"", name)));

    assert!(output
        .stdout
        .contains(&format!("Found a removed device: \"{}\"", name2)));

    Ok(())
}

#[test]
pub fn e2e_fast_connect_and_disconnect_in_watch_mode() -> anyhow::Result<()> {
    let name = get_random_device_name();
    let ctrl = XremapController::builder()
        .input_device(InputDeviceFilter::CustomFilter { filter: name.clone() })
        .watch(true)
        .build()?;

    let mut device = get_virtual_device_without_wait(&name)?;
    // Make xremap spend more time in the race-condition
    // region from InputDevice::try_from() to device.grab()
    device.emit(&[key_press(Key::BTN_TRIGGER_HAPPY1)])?;

    // Allow xremap to go into wait-for-keys-loop
    std::thread::sleep(Duration::from_millis(100));

    // Force an ENODEV error, that must not be printed by xremap
    drop(device);

    std::thread::sleep(std::time::Duration::from_millis(200));

    ctrl.kill()
}

#[test]
pub fn e2e_initial_device_with_held_key_is_grabbed_after_release_in_watch_mode() -> anyhow::Result<()> {
    let name = get_random_device_name();
    let mut device = get_virtual_device(&name)?;
    device.device.emit(&[key_press(Key::BTN_TRIGGER_HAPPY1)])?;

    let ctrl = XremapController::builder()
        .input_device(InputDeviceFilter::CustomFilter { filter: name })
        .watch(true)
        .build()?;

    // build() waits for the output device, which is created after initial device selection.
    device.device.emit(&[key_release(Key::BTN_TRIGGER_HAPPY1)])?;

    wait_for_grabbed(&device.path)?;

    ctrl.kill()
}
