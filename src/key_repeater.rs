use crate::config::KeyRepeatOptions;
use crate::device::InputDeviceInfo;
use crate::event::{Event, KeyEvent, KeyValue};
use evdev::KeyCode as Key;
use nix::errno::Errno;
use nix::sys::time::TimeSpec;
use nix::sys::timerfd::{ClockId, Expiration, TimerFd, TimerFlags, TimerSetTimeFlags};
use std::collections::HashSet;
use std::os::fd::{AsFd, BorrowedFd};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

/// Emulates key repeat for input devices that don't emit repeat events themselves.
///
/// The kernel only repeats keys for devices that declare `EV_REP`. Some virtual keyboards
/// don't, because the desktop repeats held keys on its own. That doesn't help `keymap`,
/// which presses and releases its actions right away, and therefore relies on repeat
/// events from the device to repeat them.
///
/// The behavior mirrors the kernel's software repeat: The most recently pressed key is
/// repeated, and it stops when any key on the same device is released.
#[derive(Debug)]
pub struct KeyRepeater {
    timer: TimerFd,
    delay: Duration,
    interval: Duration,
    held: Option<(Rc<InputDeviceInfo>, Key)>,
    // Devices that have sent repeat events, even though they don't declare `EV_REP`.
    // E.g. the output device of a key remapper that forwards the repeat events of a keyboard.
    repeating_devices: HashSet<PathBuf>,
}

impl KeyRepeater {
    pub fn new(options: &KeyRepeatOptions) -> nix::Result<Self> {
        Ok(Self {
            // Non-blocking, so `on_timeout` can check whether the timer really has expired.
            timer: TimerFd::new(ClockId::CLOCK_MONOTONIC, TimerFlags::TFD_NONBLOCK)?,
            delay: options.delay,
            interval: options.interval,
            held: None,
            repeating_devices: HashSet::new(),
        })
    }

    /// Call with the key events from devices that don't declare that they emit repeat events.
    pub fn on_key_event(&mut self, device: &Rc<InputDeviceInfo>, key_event: &KeyEvent) -> nix::Result<()> {
        // Buttons are not repeated by any device.
        if is_button(key_event.key) {
            return Ok(());
        }

        match key_event.value {
            KeyValue::Press => {
                if self.repeating_devices.contains(&device.path) {
                    return Ok(());
                }
                self.held = Some((device.clone(), key_event.key));
                self.timer.set(
                    Expiration::IntervalDelayed(
                        TimeSpec::from_duration(self.delay),
                        TimeSpec::from_duration(self.interval),
                    ),
                    TimerSetTimeFlags::empty(),
                )
            }
            KeyValue::Release => self.stop_device(device),
            KeyValue::Repeat => {
                // The device repeats keys after all, so it must be left alone.
                self.repeating_devices.insert(device.path.clone());
                self.stop_device(device)
            }
        }
    }

    /// Call when the timer is readable. Returns the repeat event to handle, if any.
    pub fn on_timeout(&mut self) -> nix::Result<Option<Event>> {
        // The timer may have been stopped or restarted after it was reported as readable.
        // Reading also means repeats that are overdue are skipped, rather than emitted in a burst.
        match self.timer.wait() {
            Ok(()) => {}
            Err(Errno::EAGAIN) => return Ok(None),
            Err(error) => return Err(error),
        }

        match &self.held {
            Some((device, key)) => Ok(Some(Event::KeyEvent(device.clone(), KeyEvent::new(*key, KeyValue::Repeat)))),
            None => {
                self.timer.unset()?;
                Ok(None)
            }
        }
    }

    /// A removed device can't release its key, so stop repeating it.
    pub fn on_device_removed(&mut self, device: &InputDeviceInfo) -> nix::Result<()> {
        // The path can be reused by another device.
        self.repeating_devices.remove(&device.path);
        self.stop_device(device)
    }

    // Stop repeating, if it's a key from the device that is repeated.
    fn stop_device(&mut self, device: &InputDeviceInfo) -> nix::Result<()> {
        if self
            .held
            .as_ref()
            .is_some_and(|(held_device, _)| held_device.path == device.path)
        {
            self.held = None;
            // Unsetting the timer also clears an expiration that hasn't been handled yet.
            self.timer.unset()?;
        }
        Ok(())
    }
}

impl AsFd for KeyRepeater {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.timer.as_fd()
    }
}

fn is_button(key: Key) -> bool {
    let code = key.code();
    (Key::BTN_0.code()..Key::KEY_OK.code()).contains(&code)
        || (Key::BTN_DPAD_UP.code()..=Key::BTN_DPAD_RIGHT.code()).contains(&code)
        || (Key::BTN_TRIGGER_HAPPY1.code()..=Key::BTN_TRIGGER_HAPPY40.code()).contains(&code)
}
