use crate::event::Event;
use crate::KeyValue;

#[allow(unused)]
pub fn print_events(events: &Vec<Event>) {
    println!("vec![");
    for event in events {
        println!("\t{},", format_event(event));
    }
    println!("]");
}

fn format_event(event: &Event) -> String {
    match event {
        Event::KeyEvent(_, key_event) => {
            let value = match key_event.value {
                KeyValue::Press => "key_press",
                KeyValue::Release => "key_release",
                KeyValue::Repeat => "key_repeat",
            };
            format!("Event::{value}(Key::{:?})", key_event.key)
        }
        _ => {
            unreachable!()
        }
    }
}
