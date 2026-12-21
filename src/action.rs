use crate::event::{KeyEvent, RelativeEvent};
use crate::ipc_protocol::Combo;
use evdev::InputEvent;
use std::time::Duration;

// Input to ActionDispatcher. This should only contain things that are easily testable.
#[derive(Debug)]
pub enum Action {
    // InputEvent (EventType::KEY) sent to evdev
    KeyEvent(KeyEvent),
    // InputEvent (EventType::RELATIVE, NOT mouse movement events) sent to evdev
    RelativeEvent(RelativeEvent),
    // InputEvent (EventType::RELATIVE, ONLY mouse movement events) sent to evdev
    MouseMovementEventCollection(Vec<RelativeEvent>),
    // InputEvent of any event types. It's discouraged to use this for testing because
    // we don't have full control over timeval and it's not pattern-matching friendly.
    InputEvent(InputEvent),
    // Run a command
    Command(Vec<String>),
    // keypress_delay_ms
    Delay(Duration),
    // Close windows with the given app_class
    CloseByAppClass(String),
    // Close program gracefully
    Exit,
    // Reload xremap
    Reload,
    // Reload configuration file, partially.
    ReloadConfig,
    // Show popup with window-info used for matching
    PopWindowInfo,
    // Print window-info used for matching
    PrintWindowInfo,
    // Print list of open windows
    PrintWindowList,
    /// Put text on the clipboard and send a paste combo.
    Paste {
        text: String,
        /// Combo to make the desktop paste the clipboard contents.
        combo: Combo,
        /// Restore the previous clipboard contents afterwards.
        restore: bool,
    },
}
