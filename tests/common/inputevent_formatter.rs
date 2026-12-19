use evdev::{EventSummary, InputEvent, KeyCode as Key};

pub fn get_pretty_events(value: impl AsRef<Vec<InputEvent>>) -> String {
    let mut result = "".to_string();

    for event in value.as_ref() {
        match event.destructure() {
            EventSummary::Synchronization(..) => {
                // ignore
            }
            EventSummary::Key(event, _, value) => {
                if event.code() == Key::KEY_MOVE {
                    // It's used to sync with xremap process, so not interesting.
                    continue;
                }
                let key = format!("{:?}", event.code()).to_lowercase().replace("key_", "");
                result.push_str(&format!("{key}:{value}\n"));
            }
            EventSummary::RelativeAxis(event, _, value) => {
                let event = format!("{:?}", event.code()).to_lowercase();
                result.push_str(&format!("{event}:{value}\n"));
            }
            EventSummary::AbsoluteAxis(..) => todo!(),
            _ => {
                todo!()
            }
        }
    }
    result
}
