use crate::device::InputDeviceInfo;
use crate::event::KeyEvent;
use crate::operators::{ActiveOperator, OperatorAction};
use std::rc::Rc;

#[derive(Debug)]
// Can be used if operator fails to construct its own active operator instance.
pub struct ActiveCancelOperator {}

impl ActiveOperator for ActiveCancelOperator {
    fn on_press(&mut self, _: Rc<InputDeviceInfo>, _: &KeyEvent) -> OperatorAction {
        OperatorAction::Cancel
    }
}
