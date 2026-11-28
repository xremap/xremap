use crate::throttle_emit::ThrottleEmit;
use crate::{KeyCode, KeyValue};
use anyhow::Result;
use std::thread::sleep;
use std::time::{Duration, SystemTime};

const DELAY: Duration = Duration::from_millis(10);
/// Allow for inconsistency in test cases. Tests measure time
/// from event start to sleep_if_needed returns, but the time that
/// actually matters is from _previous_event_ start to sleep_if_needed returns.
const MINIMUM_DELAY: Duration = Duration::from_millis(9);

fn get_handler() -> ThrottleEmit {
    let handler = ThrottleEmit::new(DELAY);

    sleep(DELAY); // Ensure handler is in base state.

    handler
}

fn has_delay(handler: &mut ThrottleEmit, key: KeyCode, value: KeyValue) -> Result<bool> {
    let time = SystemTime::now();
    handler.sleep_if_needed(key, value);
    Ok(time.elapsed()? > MINIMUM_DELAY)
}

#[test]
fn test_press_key_then_release_same_key_without_delay() -> Result<()> {
    let mut handler = get_handler();

    assert!(!has_delay(&mut handler, KeyCode::KEY_A, KeyValue::Press)?);

    assert!(has_delay(&mut handler, KeyCode::KEY_A, KeyValue::Release)?);

    Ok(())
}

#[test]
fn test_press_key_then_release_same_key_with_delay() -> Result<()> {
    let mut handler = get_handler();

    assert!(!has_delay(&mut handler, KeyCode::KEY_A, KeyValue::Press)?);

    sleep(DELAY); // So no delay is needed

    assert!(!has_delay(&mut handler, KeyCode::KEY_A, KeyValue::Release)?);

    Ok(())
}

#[test]
fn test_press_key_then_release_other_key_without_delay() -> Result<()> {
    let mut handler = get_handler();

    assert!(!has_delay(&mut handler, KeyCode::KEY_A, KeyValue::Press)?);

    assert!(!has_delay(&mut handler, KeyCode::KEY_B, KeyValue::Release)?);

    Ok(())
}

#[test]
fn test_press_key_then_press_mod_without_delay() -> Result<()> {
    let mut handler = get_handler();

    assert!(!has_delay(&mut handler, KeyCode::KEY_A, KeyValue::Press)?);

    assert!(has_delay(&mut handler, KeyCode::KEY_LEFTALT, KeyValue::Press)?);

    Ok(())
}

#[test]
fn test_press_key_then_press_mod_with_delay() -> Result<()> {
    let mut handler = get_handler();

    assert!(!has_delay(&mut handler, KeyCode::KEY_A, KeyValue::Press)?);

    sleep(DELAY); // So no delay is needed

    assert!(!has_delay(&mut handler, KeyCode::KEY_LEFTALT, KeyValue::Press)?);

    Ok(())
}

#[test]
fn test_press_key_then_release_mod_without_delay() -> Result<()> {
    let mut handler = get_handler();

    assert!(!has_delay(&mut handler, KeyCode::KEY_A, KeyValue::Press)?);

    assert!(has_delay(&mut handler, KeyCode::KEY_LEFTALT, KeyValue::Release)?);

    Ok(())
}

#[test]
fn test_press_key_then_release_mod_with_delay() -> Result<()> {
    let mut handler = get_handler();

    assert!(!has_delay(&mut handler, KeyCode::KEY_A, KeyValue::Press)?);

    sleep(DELAY); // So no delay is needed

    assert!(!has_delay(&mut handler, KeyCode::KEY_LEFTALT, KeyValue::Release)?);

    Ok(())
}

#[test]
fn test_press_mod_then_press_key_without_delay() -> Result<()> {
    let mut handler = get_handler();

    assert!(!has_delay(&mut handler, KeyCode::KEY_LEFTALT, KeyValue::Press)?);

    assert!(has_delay(&mut handler, KeyCode::KEY_A, KeyValue::Press)?);

    Ok(())
}

#[test]
fn test_press_mod_then_release_key_without_delay() -> Result<()> {
    let mut handler = get_handler();

    assert!(!has_delay(&mut handler, KeyCode::KEY_LEFTALT, KeyValue::Press)?);

    assert!(!has_delay(&mut handler, KeyCode::KEY_A, KeyValue::Release)?);

    Ok(())
}

#[test]
fn test_both_press_and_release_delays_after_mod() -> Result<()> {
    let mut handler = get_handler();

    assert!(!has_delay(&mut handler, KeyCode::KEY_LEFTCTRL, KeyValue::Press)?);
    assert!(has_delay(&mut handler, KeyCode::KEY_V, KeyValue::Press)?);
    assert!(has_delay(&mut handler, KeyCode::KEY_V, KeyValue::Release)?);

    Ok(())
}

#[test]
fn test_two_different_keys_pressed_around_mod_press() -> Result<()> {
    let mut handler = get_handler();

    assert!(!has_delay(&mut handler, KeyCode::KEY_A, KeyValue::Press)?);
    assert!(has_delay(&mut handler, KeyCode::KEY_LEFTCTRL, KeyValue::Press)?);
    assert!(has_delay(&mut handler, KeyCode::KEY_B, KeyValue::Press)?);

    Ok(())
}

#[test]
fn test_two_different_keys_pressed_around_mod_release() -> Result<()> {
    let mut handler = get_handler();

    assert!(!has_delay(&mut handler, KeyCode::KEY_A, KeyValue::Press)?);
    assert!(has_delay(&mut handler, KeyCode::KEY_LEFTCTRL, KeyValue::Release)?);
    assert!(has_delay(&mut handler, KeyCode::KEY_B, KeyValue::Press)?);

    Ok(())
}
