use crate::config::KeyRepeatOptions;
use crate::device::InputDeviceInfo;
use crate::event::{Event, KeyEvent, KeyValue};
use crate::key_repeater::KeyRepeater;
use crate::tests::get_input_device_info;
use evdev::KeyCode as Key;
use nix::poll::{poll, PollFd, PollFlags, PollTimeout};
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant};

// The margins are wide, so the tests don't depend on how busy the machine is.
const DELAY: Duration = Duration::from_millis(60);
const INTERVAL: Duration = Duration::from_millis(30);
const LONG_WAIT: Duration = Duration::from_millis(2000);

fn get_key_repeater() -> KeyRepeater {
    KeyRepeater::new(&KeyRepeatOptions {
        delay: DELAY,
        interval: INTERVAL,
    })
    .unwrap()
}

fn other_device() -> Rc<InputDeviceInfo> {
    Rc::new(InputDeviceInfo {
        name: "Other Device".into(),
        path: PathBuf::from("/dev/input/event1"),
        vendor: 0x1234,
        product: 0x5678,
    })
}

fn on_key_event(key_repeater: &mut KeyRepeater, key: Key, value: KeyValue) {
    key_repeater
        .on_key_event(&get_input_device_info(), &KeyEvent::new(key, value))
        .unwrap();
}

fn wait_for_timer(key_repeater: &KeyRepeater, timeout: Duration) -> bool {
    let mut fds = [PollFd::new(key_repeater.as_fd(), PollFlags::POLLIN)];
    let timeout = PollTimeout::try_from(timeout).unwrap();
    poll(&mut fds, timeout).unwrap() > 0
}

fn on_timeout(key_repeater: &mut KeyRepeater) -> Option<(PathBuf, Key)> {
    match key_repeater.on_timeout().unwrap() {
        Some(Event::KeyEvent(device, key_event)) => {
            assert_eq!(key_event.value, KeyValue::Repeat);
            Some((device.path.clone(), key_event.key))
        }
        Some(event) => panic!("Unexpected event: {event:?}"),
        None => None,
    }
}

// Waits for the next repeat, and returns the repeated key.
fn repeated_key(key_repeater: &mut KeyRepeater) -> Option<Key> {
    if !wait_for_timer(key_repeater, LONG_WAIT) {
        return None;
    }
    on_timeout(key_repeater).map(|(_, key)| key)
}

fn assert_no_repeat(key_repeater: &mut KeyRepeater) {
    assert!(!wait_for_timer(key_repeater, DELAY * 3), "The timer should not be running");
    assert_eq!(on_timeout(key_repeater), None);
}

#[test]
fn test_nothing_is_repeated_initially() {
    let mut key_repeater = get_key_repeater();

    assert_no_repeat(&mut key_repeater);
}

#[test]
fn test_pressed_key_is_repeated_until_released() {
    let mut key_repeater = get_key_repeater();

    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Press);
    assert_eq!(repeated_key(&mut key_repeater), Some(Key::KEY_A));
    assert_eq!(repeated_key(&mut key_repeater), Some(Key::KEY_A));
    assert_eq!(repeated_key(&mut key_repeater), Some(Key::KEY_A));

    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Release);
    assert_no_repeat(&mut key_repeater);
}

#[test]
fn test_most_recently_pressed_key_is_repeated() {
    let mut key_repeater = get_key_repeater();

    on_key_event(&mut key_repeater, Key::KEY_LEFTCTRL, KeyValue::Press);
    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Press);
    assert_eq!(repeated_key(&mut key_repeater), Some(Key::KEY_A));

    on_key_event(&mut key_repeater, Key::KEY_B, KeyValue::Press);
    assert_eq!(repeated_key(&mut key_repeater), Some(Key::KEY_B));
}

#[test]
fn test_release_of_any_key_stops_repeat() {
    let mut key_repeater = get_key_repeater();

    on_key_event(&mut key_repeater, Key::KEY_LEFTCTRL, KeyValue::Press);
    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Press);
    on_key_event(&mut key_repeater, Key::KEY_LEFTCTRL, KeyValue::Release);

    assert_no_repeat(&mut key_repeater);
}

#[test]
fn test_release_on_other_device_does_not_stop_repeat() {
    let mut key_repeater = get_key_repeater();

    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Press);
    key_repeater
        .on_key_event(&other_device(), &KeyEvent::new(Key::KEY_B, KeyValue::Release))
        .unwrap();

    assert_eq!(repeated_key(&mut key_repeater), Some(Key::KEY_A));
}

#[test]
fn test_timeout_is_ignored_when_repeat_stopped_after_timer_expired() {
    let mut key_repeater = get_key_repeater();

    // The release is handled after the timer expired, but before the timeout is handled.
    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Press);
    assert!(wait_for_timer(&key_repeater, LONG_WAIT));
    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Release);

    assert_eq!(on_timeout(&mut key_repeater), None);
}

#[test]
fn test_timeout_is_ignored_when_key_pressed_after_timer_expired() {
    let mut key_repeater = get_key_repeater();

    // The new key must wait for its own delay.
    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Press);
    assert!(wait_for_timer(&key_repeater, LONG_WAIT));
    on_key_event(&mut key_repeater, Key::KEY_B, KeyValue::Press);

    assert_eq!(on_timeout(&mut key_repeater), None);
    assert_eq!(repeated_key(&mut key_repeater), Some(Key::KEY_B));
}

#[test]
fn test_overdue_repeats_are_not_emitted_in_a_burst() {
    // The interval is long, so the next repeat is far away when the timeouts are handled.
    let delay = Duration::from_millis(20);
    let interval = Duration::from_millis(400);
    let mut key_repeater = KeyRepeater::new(&KeyRepeatOptions { delay, interval }).unwrap();

    // Three repeats are due: After the delay, and after each of the two intervals.
    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Press);
    thread::sleep(delay + interval * 2 + interval / 2);

    assert_eq!(on_timeout(&mut key_repeater).map(|(_, key)| key), Some(Key::KEY_A));
    assert_eq!(on_timeout(&mut key_repeater), None);
}

#[test]
fn test_device_that_repeats_by_itself_is_left_alone() {
    let mut key_repeater = get_key_repeater();

    // A repeat event shows that the device repeats keys, so emulation stops
    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Press);
    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Repeat);
    assert_no_repeat(&mut key_repeater);

    // and it's not started again for that device
    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Release);
    on_key_event(&mut key_repeater, Key::KEY_B, KeyValue::Press);
    assert_no_repeat(&mut key_repeater);

    // but other devices are still repeated.
    let other_device = other_device();
    key_repeater
        .on_key_event(&other_device, &KeyEvent::new(Key::KEY_C, KeyValue::Press))
        .unwrap();
    assert!(wait_for_timer(&key_repeater, LONG_WAIT));
    assert_eq!(on_timeout(&mut key_repeater), Some((other_device.path.clone(), Key::KEY_C)));
}

#[test]
fn test_buttons_are_ignored() {
    let mut key_repeater = get_key_repeater();

    on_key_event(&mut key_repeater, Key::BTN_LEFT, KeyValue::Press);
    assert_no_repeat(&mut key_repeater);

    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Press);
    on_key_event(&mut key_repeater, Key::BTN_LEFT, KeyValue::Press);
    on_key_event(&mut key_repeater, Key::BTN_LEFT, KeyValue::Release);
    assert_eq!(repeated_key(&mut key_repeater), Some(Key::KEY_A));
}

#[test]
fn test_removed_device_stops_its_own_repeat() {
    let mut key_repeater = get_key_repeater();

    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Press);

    key_repeater.on_device_removed(&other_device()).unwrap();
    assert_eq!(repeated_key(&mut key_repeater), Some(Key::KEY_A));

    key_repeater.on_device_removed(&get_input_device_info()).unwrap();
    assert_no_repeat(&mut key_repeater);
}

#[test]
fn test_removed_device_is_no_longer_known_to_repeat_by_itself() {
    let mut key_repeater = get_key_repeater();

    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Repeat);
    key_repeater.on_device_removed(&get_input_device_info()).unwrap();

    // Another device can get the same path.
    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Press);
    assert_eq!(repeated_key(&mut key_repeater), Some(Key::KEY_A));
}

#[test]
fn test_first_repeat_comes_after_the_delay() {
    let mut key_repeater = get_key_repeater();

    let start = Instant::now();
    on_key_event(&mut key_repeater, Key::KEY_A, KeyValue::Press);
    assert_eq!(repeated_key(&mut key_repeater), Some(Key::KEY_A));

    assert!(start.elapsed() >= DELAY);
}
