use crate::event::RelativeEvent;
use crate::{action::Action, KeyValue};
use evdev::InputEvent;

#[allow(unused)]
pub fn print_actions(actions: &Vec<Action>) {
    println!("vec![");
    for action in actions {
        println!("\t{},", format_action(action));
    }
    println!("]");
}

fn format_action(action: &Action) -> String {
    let str = match action {
        Action::KeyEvent(key_event) => {
            let value = match key_event.value {
                KeyValue::Press => "KeyValue::Press",
                KeyValue::Release => "KeyValue::Release",
                KeyValue::Repeat => "KeyValue::Repeat",
            };

            format!("Action::KeyEvent(KeyEvent::new(Key::{:?}, {}))", key_event.key, value)
        }
        Action::RelativeEvent(relative_event) => {
            format!("Action::RelativeEvent({})", relative_event.serialize())
        }
        Action::MouseMovementEventCollection(relative_events) => {
            format!(
                "Action::MouseMovementEventCollection(\n{}\t\n\t)",
                format_relative_events(relative_events, &format!("\t\t"))
            )
        }
        Action::InputEvent(input_event) => {
            format!("Action::InputEvent({})", format_input_event(input_event))
        }
        Action::Delay(duration) => {
            format!("Action::Delay(Duration::from_nanos({:?}))", duration.as_nanos())
        }
        Action::PopWindowInfo => {
            format!("Action::PopWindowInfo")
        }
        Action::Exit => {
            format!("Action::Exit")
        }
        _ => {
            todo!();
        }
    };

    str
}

fn format_relative_events<'a>(events: &Vec<RelativeEvent>, indent: &'a str) -> String {
    let mut str: String = format!("{indent}vec![");
    for event in events {
        str = format!("{str}\n{},", format!("{indent}\t{}", event.serialize()));
    }
    format!("{str}\n{indent}]")
}

fn format_input_event<'a>(event: &InputEvent) -> String {
    match event.destructure() {
        evdev::EventSummary::Synchronization(event, code, value) => {
            format!(
                "InputEvent::new(EventType::{:?}.0, SynchronizationCode::{:?}.0, {})",
                event.event_type(),
                code,
                value
            )
        }
        _ => {
            todo!();
        }
    }
}
