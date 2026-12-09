use crate::config::expmap_operator::DoubleTapDefinition;
use crate::device::InputDeviceInfo;
use crate::event::{Event, KeyEvent, KeyValue};
use crate::operator_cancel::ActiveCancelOperator;
use crate::operators::{ActiveOperator, OperatorAction, StaticOperator};
use crate::timeout_manager::TimeoutManager;
use evdev::KeyCode as Key;
use log::error;
use std::rc::Rc;
use std::time::Instant;

#[derive(Debug)]
pub struct DoubleTapOperator {
    definition: DoubleTapDefinition,
}

impl DoubleTapOperator {
    pub fn get_ops(key: Key, definition: DoubleTapDefinition) -> Vec<(Key, Box<dyn StaticOperator>)> {
        vec![(
            key.clone(),
            Box::new(DoubleTapOperator {
                definition: definition.clone(),
            }),
        )]
    }
}

impl StaticOperator for DoubleTapOperator {
    fn get_active(&self, event: &Event, timeout_manager: &Rc<TimeoutManager>) -> Box<dyn ActiveOperator> {
        if let Err(err) = timeout_manager.set_timeout(self.definition.timeout) {
            error!("Failed to set_timeout: {err}");
            return Box::new(ActiveCancelOperator {});
        }

        match event {
            Event::KeyEvent(_, key_event) => Box::new(ActiveDoubleTapOperator {
                key: key_event.key,
                definition: self.definition.clone(),
                start_inst: Instant::now(),
                buffered: vec![],
                state: State::New,
            }),
            _ => {
                unreachable!()
            }
        }
    }
}

#[derive(Debug)]
enum State {
    New,
    // Press event was seen.
    Pressed,
    // Press and release events were seen.
    Tapped,
    // Press, release and press events were seen.
    Emitted,
    Done,
}

#[derive(Debug)]
struct ActiveDoubleTapOperator {
    key: Key,
    definition: DoubleTapDefinition,
    // Time of the first press
    start_inst: Instant,
    buffered: Vec<Event>,
    state: State,
}

impl ActiveOperator for ActiveDoubleTapOperator {
    fn on_press(&mut self, device: Rc<InputDeviceInfo>, key_event: &KeyEvent) -> OperatorAction {
        match &mut self.state {
            State::New => {
                self.state = State::Pressed;
                OperatorAction::Undecided
            }
            State::Pressed if self.key == key_event.key => {
                // Spurious
                OperatorAction::Undecided
            }
            State::Tapped if self.key == key_event.key => {
                let mut events = self.definition.actions.emit(device, KeyValue::Press);

                // Flush buffered events. Leaves self.buffered empty.
                events.append(&mut self.buffered);

                self.state = State::Emitted;

                OperatorAction::Partial(events)
            }
            State::Emitted if self.key == key_event.key => {
                // Spurious
                OperatorAction::Partial(vec![])
            }
            // Buffer events when matching
            State::Pressed | State::Tapped => {
                self.buffered.push(Event::KeyEvent(device.clone(), key_event.clone()));

                OperatorAction::Undecided
            }
            State::Emitted => OperatorAction::Unhandled,
            State::Done => {
                unreachable!()
            }
        }
    }

    fn on_release(&mut self, device: Rc<InputDeviceInfo>, key_event: &KeyEvent) -> OperatorAction {
        match &self.state {
            State::New => unreachable!(),
            State::Pressed if self.key == key_event.key => {
                self.state = State::Tapped;

                OperatorAction::Undecided
            }
            State::Tapped if self.key == key_event.key => {
                // Spurious
                OperatorAction::Undecided
            }
            State::Tapped | State::Pressed => {
                self.buffered.push(Event::KeyEvent(device.clone(), key_event.clone()));

                OperatorAction::Undecided
            }
            State::Emitted if self.key == key_event.key => {
                self.state = State::Done;
                OperatorAction::Done(self.definition.actions.emit(device, KeyValue::Release))
            }
            // Unrelated keys not buffered after emit
            State::Emitted => OperatorAction::Unhandled,
            State::Done => {
                unreachable!()
            }
        }
    }

    fn on_repeat(&mut self, device: Rc<InputDeviceInfo>, key_event: &KeyEvent) -> OperatorAction {
        match &self.state {
            State::New => unreachable!(),
            // Suppress repeat when matching
            State::Pressed | State::Tapped => OperatorAction::Undecided,

            // Repeat the emitted key.
            State::Emitted if self.key == key_event.key => {
                OperatorAction::Partial(self.definition.actions.emit(device, KeyValue::Repeat))
            }

            // Unrelated keys not buffered after emit
            State::Emitted => OperatorAction::Unhandled,
            State::Done => {
                unreachable!()
            }
        }
    }

    fn on_tick(&mut self) -> OperatorAction {
        match &mut self.state {
            State::New => unreachable!(),
            State::Pressed | State::Tapped => {
                if self.start_inst.elapsed() <= self.definition.timeout {
                    OperatorAction::Undecided
                } else {
                    self.state = State::Done;

                    OperatorAction::Cancel
                }
            }
            State::Emitted => {
                // This can happen after emit, because timeout isn't cancelled
                OperatorAction::Unhandled
            }
            State::Done => {
                unreachable!()
            }
        }
    }

    fn on_other(&mut self, event: &Event) -> OperatorAction {
        match &mut self.state {
            State::New => unreachable!(),
            // Suppress when matching
            State::Pressed | State::Tapped => {
                self.buffered.push(event.clone());
                OperatorAction::Undecided
            }
            State::Emitted => OperatorAction::Unhandled,
            State::Done => {
                unreachable!()
            }
        }
    }
}
