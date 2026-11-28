use crate::client::{build_client, WMClient};
use crate::command_runner::CommandRunner;
use crate::main_impl::Desktop;
use crate::timeout_manager::TimeoutManager;
use log::debug;
use std::rc::Rc;

pub struct MainController {
    pub wmclient: WMClient,
    command_runner: CommandRunner,
    allow_launch: bool,
    pub timeout_manager: Rc<TimeoutManager>,
}

impl MainController {
    pub fn new(
        log_window_changes: bool,
        allow_launch: bool,
        desktop: Desktop,
        timeout_manager: Rc<TimeoutManager>,
    ) -> Self {
        Self {
            wmclient: build_client(log_window_changes, desktop),
            command_runner: CommandRunner::new(allow_launch),
            allow_launch,
            timeout_manager,
        }
    }

    pub fn run_command(&mut self, command: Vec<String>) {
        if !self.allow_launch {
            println!("Launch is not allowed");
            return;
        }

        match self.wmclient.run(&command) {
            Ok(false) => {
                // could not run command, proceed to fork
                self.command_runner.run(command);
            }
            Ok(true) => debug!("Command delegated: {command:?}"),
            Err(e) => {
                debug!("{command:?} failed: {e:?}");
            }
        }
    }

    pub fn show_popup(&mut self, title: &str, msg: Option<&str>) {
        match msg {
            Some(msg) => {
                self.run_command(vec![
                    "notify-send".into(),
                    "-a".into(),
                    "xremap".into(),
                    title.into(),
                    msg.into(),
                ]);
            }
            None => {
                self.run_command(vec!["notify-send".into(), "-a".into(), "xremap".into(), title.into()]);
            }
        };
    }
}
