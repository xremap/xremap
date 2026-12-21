use crate::config::expmap_operator::MultiPurposeKey;
use crate::device::InputDeviceInfo;
use crate::event::{Event, KeyEvent};
use crate::operator_cancel::ActiveCancelOperator;
use crate::operators::{ActiveOperator, OperatorAction, StaticOperator};
use crate::timeout_manager::TimeoutManager;
use crate::KeyValue;
use evdev::KeyCode as Key;
use log::error;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// hold_threshold happens before tap_timeout
/// known differences to modmap
///   - Mouse buttons can work as multipurpose key. Even though they don't emit repeat events.
///   - Interruption is different. It's done before the current level's remapping.
///     In modmap it's done after.
///   - A bug in maintain_pressed_keys must have been fixed.
///   - Modifiers are not sorted to be used as a key combo.
///   - Extra fields in the config file are not allowed.
#[derive(Debug, Clone)]
pub struct MultiPurposeOperator {
    pub definition: MultiPurposeKey,
}

impl MultiPurposeOperator {
    pub fn get_ops(definition: MultiPurposeKey) -> Box<dyn StaticOperator> {
        Box::new(MultiPurposeOperator { definition })
    }
}

impl StaticOperator for MultiPurposeOperator {
    fn get_active(&self, event: &Event, timeout_manager: &Rc<TimeoutManager>) -> Box<dyn ActiveOperator> {
        let hold_threshold_at = if self.definition.hold_threshold == Duration::ZERO {
            Instant::now()
        } else {
            Instant::now() + self.definition.hold_threshold
        };

        let tap_timeout_at = if self.definition.free_hold {
            // An approximation of never.
            Instant::now() + Duration::from_secs_f32(1e10)
        } else {
            if let Err(err) = timeout_manager.set_timeout(self.definition.tap_timeout) {
                error!("Failed to set_timeout: {err}");
                return Box::new(ActiveCancelOperator {});
            }
            Instant::now() + self.definition.tap_timeout
        };

        match event {
            Event::Key(device, key_event) => Box::new(ActiveMultiPurposeOperator {
                key: key_event.key,
                definition: self.definition.clone(),
                hold_threshold_at,
                tap_timeout_at,
                state: State::New,
                device: device.clone(),
            }),
            _ => {
                unreachable!()
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum State {
    New,
    // If released then the tab-action is emitted
    // If interrupted then the tab-action is emitted
    // If timeout go to HoldPreferred state
    TapPreferred,
    // If released then the tab-action is emitted
    // If interrupted then the hold-action is emitted
    // If timeout then hold-action is emitted
    HoldPreferred,
    // Tab-action has been pressed and released.
    TapChosen,
    // Hold-action has been pressed, but has not been released yet.
    HoldDown,
    Done,
}

#[derive(Debug, Clone)]
struct ActiveMultiPurposeOperator {
    key: Key,
    definition: MultiPurposeKey,
    hold_threshold_at: Instant,
    tap_timeout_at: Instant,
    state: State,
    device: Rc<InputDeviceInfo>,
}

impl ActiveOperator for ActiveMultiPurposeOperator {
    fn on_press(&mut self, device: Rc<InputDeviceInfo>, key_event: &KeyEvent) -> OperatorAction {
        if key_event.key != self.key {
            return self.on_other_press(device, key_event);
        }

        match &mut self.state {
            State::New => {
                self.state = if self.definition.hold_threshold == Duration::ZERO {
                    State::HoldPreferred
                } else {
                    State::TapPreferred
                };
                OperatorAction::Partial(vec![])
            }
            State::TapPreferred | State::HoldPreferred | State::TapChosen | State::HoldDown | State::Done => {
                unreachable!()
            }
        }
    }

    fn on_release(&mut self, _: Rc<InputDeviceInfo>, key_event: &KeyEvent) -> OperatorAction {
        if key_event.key != self.key {
            return OperatorAction::Unhandled;
        };

        if matches!(self.state, State::TapPreferred) && Instant::now() >= self.hold_threshold_at {
            // Timeout. Setting state before going into the switch is necessary
            self.state = State::HoldPreferred;
        }

        let events = match &mut self.state {
            State::New => unreachable!(),
            State::TapPreferred => {
                // Before hold_threshold_at timeout
                self.press_and_release_tap()
            }
            State::HoldPreferred => {
                if Instant::now() < self.tap_timeout_at {
                    self.press_and_release_tap()
                } else {
                    self.press_and_release_hold()
                }
            }
            State::HoldDown => self.map_hold_actions(KeyValue::Release),
            State::TapChosen => vec![],
            State::Done => unreachable!(),
        };

        self.state = State::Done;
        OperatorAction::Done(events)
    }

    fn on_repeat(&mut self, _: Rc<InputDeviceInfo>, key_event: &KeyEvent) -> OperatorAction {
        if key_event.key != self.key {
            return OperatorAction::Unhandled;
        };

        match &mut self.state {
            State::New => unreachable!(),
            // still delay
            State::TapPreferred | State::HoldPreferred => OperatorAction::Partial(vec![]),
            State::HoldDown => OperatorAction::Partial(self.map_hold_actions(KeyValue::Repeat)),
            // tap-action already released, so ignores repeat
            State::TapChosen => OperatorAction::Partial(vec![]),
            State::Done => unreachable!(),
        }
    }

    fn on_tick(&mut self) -> OperatorAction {
        match &mut self.state {
            State::New => unreachable!(),
            State::TapPreferred => OperatorAction::Unhandled,
            State::HoldPreferred => {
                if Instant::now() >= self.tap_timeout_at {
                    self.state = State::HoldDown;
                    OperatorAction::Partial(self.map_hold_actions(KeyValue::Press))
                } else {
                    OperatorAction::Unhandled
                }
            }
            State::TapChosen | State::HoldDown => OperatorAction::Unhandled,
            State::Done => unreachable!(),
        }
    }

    fn on_other(&mut self, event: &Event) -> OperatorAction {
        match event {
            Event::Relative(_, rel_event) => {
                let mut events = self.flush_on_interrupt(rel_event.to_disguised_key());
                events.push(event.clone());
                OperatorAction::Partial(events)
            }
            _ => OperatorAction::Unhandled,
        }
    }
}

impl ActiveMultiPurposeOperator {
    fn on_other_press(&mut self, device: Rc<InputDeviceInfo>, key_event: &KeyEvent) -> OperatorAction {
        match &mut self.state {
            State::New => unreachable!(),
            State::TapPreferred | State::HoldPreferred | State::TapChosen | State::HoldDown => {
                let mut events = self.flush_on_interrupt(key_event.key);
                events.push(Event::Key(device.clone(), key_event.clone()));
                OperatorAction::Partial(events)
            }
            State::Done => unreachable!(),
        }
    }

    /// key_event can be a disguised key, so it must not be emitted.
    fn flush_on_interrupt(&mut self, key: Key) -> Vec<Event> {
        if !self.definition.interruptable.is_interrupted_by(key) {
            return vec![];
        }

        if matches!(self.state, State::TapPreferred) && Instant::now() >= self.hold_threshold_at {
            // Timeout. Setting state before going into the switch is necessary
            self.state = State::HoldPreferred;
        }

        match &mut self.state {
            State::New => unreachable!(),
            State::TapPreferred => {
                self.state = State::TapChosen;
                self.press_and_release_tap()
            }
            State::HoldPreferred => {
                self.state = State::HoldDown;
                self.map_hold_actions(KeyValue::Press)
            }
            State::HoldDown | State::TapChosen => vec![],
            State::Done => unreachable!(),
        }
    }

    fn press_and_release_tap(&self) -> Vec<Event> {
        let mut events = self.map_tap_actions(KeyValue::Press);
        events.extend(self.map_tap_actions(KeyValue::Release));
        events
    }

    fn press_and_release_hold(&self) -> Vec<Event> {
        let mut events = self.map_hold_actions(KeyValue::Press);
        events.extend(self.map_hold_actions(KeyValue::Release));
        events
    }

    fn map_tap_actions(&self, value: KeyValue) -> Vec<Event> {
        self.definition.tap.emit(self.device.clone(), value)
    }

    fn map_hold_actions(&self, value: KeyValue) -> Vec<Event> {
        self.definition.hold.emit(self.device.clone(), value)
    }
}
