use crate::client::print_windows;
use crate::event::RelativeEvent;
use crate::main_controller::MainController;
use crate::main_impl::MainAction;
use crate::throttle_emit::ThrottleEmit;
use crate::{action::Action, event::KeyEvent};
use anyhow::Context;
use evdev::{uinput::VirtualDevice, EventType, InputEvent};
use log::{debug, error};
use std::thread;

pub struct ActionDispatcher {
    // Device to emit events
    device: VirtualDevice,
    // Throttle emitting events
    throttle_emit: Option<ThrottleEmit>,
}

impl ActionDispatcher {
    pub fn new(device: VirtualDevice, throttle_emit: Option<ThrottleEmit>) -> ActionDispatcher {
        ActionDispatcher { device, throttle_emit }
    }

    // Execute Actions created by EventHandler. This should be the only public method of ActionDispatcher.
    pub fn on_action(
        &mut self,
        action: Action,
        mainctrl: &mut MainController,
        all_fatal: bool,
    ) -> anyhow::Result<Option<MainAction>> {
        match action {
            Action::KeyEvent(key_event) => self.on_key_event(key_event)?,
            Action::RelativeEvent(relative_event) => self.on_relative_event(relative_event)?,
            Action::MouseMovementEventCollection(mouse_movement_events) => {
                self.send_mousemovement_event_batch(mouse_movement_events)?;
            }
            Action::InputEvent(event) => {
                // These are always put into either Event::KeyEvent and Event::RelativeEvnt.
                debug_assert!(event.event_type() != EventType::KEY);
                debug_assert!(event.event_type() != EventType::RELATIVE);

                self.send_event(event)?
            }
            Action::Command(command) => mainctrl.run_command(command),
            Action::Delay(duration) => thread::sleep(duration),
            Action::Exit => {
                return Ok(Some(MainAction::Exit));
            }
            Action::Reload => {
                return Ok(Some(MainAction::Reload { full: true }));
            }
            Action::ReloadConfig => {
                return Ok(Some(MainAction::Reload { full: false }));
            }
            _ => {
                let result = self.handle_non_fatal_action(action, mainctrl);
                if all_fatal {
                    result?;
                } else {
                    result
                        .context("Failed handling action.")
                        .err()
                        .inspect(|err| error!("{err:?}"));
                }
            }
        }

        Ok(None)
    }

    fn handle_non_fatal_action(&mut self, action: Action, mainctrl: &mut MainController) -> anyhow::Result<()> {
        match action {
            Action::KeyEvent(_)
            | Action::RelativeEvent(_)
            | Action::MouseMovementEventCollection(_)
            | Action::InputEvent(_)
            | Action::Command(_)
            | Action::Delay(_)
            | Action::Exit
            | Action::Reload
            | Action::ReloadConfig => {
                unreachable!();
            }
            Action::CloseByAppClass(app_class) => {
                mainctrl.wmclient.close_windows_by_app_class(&app_class)?;
            }
            Action::PopWindowInfo => {
                let msg = self.get_window_info(mainctrl)?;
                mainctrl.show_popup("window", Some(&msg));
            }
            Action::PrintWindowInfo => {
                println!("{}", self.get_window_info(mainctrl)?);
            }
            Action::PrintWindowList => {
                let windows = mainctrl.wmclient.window_list()?;
                print_windows(windows)?;
            }
            Action::Paste { text, combo, restore } => {
                // Save the previous clipboard first: writing the new text destroys it, and
                // reading it back later would return the text we just wrote.
                let previous = restore.then(crate::clipboard::read).flatten();
                crate::clipboard::write(&text).map_err(|err| anyhow::anyhow!("failed to write clipboard: {err}"))?;
                for key_event in combo.tap() {
                    self.on_key_event(key_event)?;
                }
                if let Some(previous) = previous {
                    crate::clipboard::restore_later(previous, std::time::Duration::from_millis(500));
                }
            }
        }

        Ok(())
    }

    fn get_window_info(&mut self, mainctrl: &mut MainController) -> std::io::Result<String> {
        let title = mainctrl.wmclient.current_window().unwrap_or_default();
        let app_class = mainctrl.wmclient.current_application().unwrap_or_default();

        Ok(format!("title: {title}\napp: {app_class}"))
    }

    fn on_key_event(&mut self, key_event: KeyEvent) -> std::io::Result<()> {
        if let Some(throttle_emit) = &mut self.throttle_emit {
            throttle_emit.sleep_if_needed(key_event.key, key_event.value);
        };

        debug!("{}: {:?}", key_event.value.display(), key_event.key);

        self.send_event(key_event.to_event())
    }

    fn on_relative_event(&mut self, event: RelativeEvent) -> std::io::Result<()> {
        self.send_event(event.to_event())
    }

    // Send all mouse movement events together, without any synchronization events in between.
    // Mouse movement events need to be sent all at once because they would otherwise be separated by synchronization events.
    // Because sending events one by one through evdev's "emit" function, will add a synchronization event after each event.
    // These artificially added synchronization events would change the semantics of the mouse movement.
    fn send_mousemovement_event_batch(&mut self, eventbatch: Vec<RelativeEvent>) -> std::io::Result<()> {
        let mut mousemovementbatch: Vec<InputEvent> = Vec::new();
        for mouse_movement in eventbatch {
            mousemovementbatch.push(mouse_movement.to_event());
        }
        self.device.emit(&mousemovementbatch)
    }

    fn send_event(&mut self, event: InputEvent) -> std::io::Result<()> {
        #[cfg(target_os = "freebsd")]
        if event.event_type() == EventType::LED {
            log::debug!("Ignoring LED events on freebsd");
            return Ok(());
        }

        self.device.emit(&[event])
    }
}
