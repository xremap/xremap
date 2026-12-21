use crate::action::Action;
use crate::action_dispatcher::ActionDispatcher;
use crate::client_mode::{InjectScope, TypingMethod};
use crate::config::Config;
use crate::device::InputDeviceInfo;
use crate::event::Event;
use crate::event_handler::EventHandler;
use crate::ipc_protocol::{prepare_command, Combo, IpcCommand, KeyPhases, Reply};
use crate::ipc_server::IpcServer;
use crate::main_controller::MainController;
use crate::main_impl::MainAction;
use crate::typist::Typist;
use anyhow::{anyhow, Context};
use std::os::fd::RawFd;
use std::path::PathBuf;
use std::rc::Rc;

/// Runtime state of the IPC server.
pub struct IpcState {
    pub server: IpcServer,
    /// Enable the injection command family.
    inject_enabled: bool,
    /// Resolves text to key combos for the `type` command.
    typist: Typist,
    /// Default device, if user doesn't specify a custom name.
    device: Rc<InputDeviceInfo>,
}

impl IpcState {
    pub fn new(config: &Config) -> anyhow::Result<Option<IpcState>> {
        let Some(ipc) = &config.ipc else { return Ok(None) };
        Ok(Some(IpcState {
            server: IpcServer::new(&ipc.socket)
                .with_context(|| format!("Failed to start IPC server on {}", ipc.socket.display()))?,
            inject_enabled: ipc.inject,
            typist: Typist::new(),
            device: Rc::new(InputDeviceInfo {
                // Simulated device name for injected keys that do not name one.
                name: "xremap-ipc".to_string(),
                path: PathBuf::from("ipc"),
                product: 0,
                vendor: 0,
            }),
        }))
    }

    pub fn handle(
        &mut self,
        readable_fds: &Vec<RawFd>,
        handler: &mut EventHandler,
        dispatcher: &mut ActionDispatcher,
        config: &Config,
        mainctrl: &mut MainController,
    ) -> Option<MainAction> {
        for fd in readable_fds {
            let Some(mut batch) = self.server.handle_readable(*fd) else {
                continue;
            };
            for line in std::mem::take(&mut batch.lines) {
                let command = match line {
                    Ok(line) => prepare_command(&line, self.inject_enabled, config),
                    Err(reply) => reply.into(),
                };

                let (main_action, reply) =
                    execute_ipc_command(command, config, handler, dispatcher, mainctrl, &mut self.typist, &self.device)
                        .unwrap_or_else(|err| (None, Reply::err(&err.to_string())));

                // Execution errors are command-local. Reply only after the
                // side effects so the next line observes the updated state.
                if let Err(err) = batch.reply(&reply) {
                    eprintln!("xremap ipc: failed to write reply: {err}");
                    // Ignore the rest of the lines, and handle the remaining
                    // `readable_fds` later. `main_action` may or may not be set.
                    return main_action;
                };

                if main_action.is_some() {
                    return main_action;
                }
            }
        }

        None
    }
}

fn execute_ipc_command(
    command: IpcCommand,
    config: &Config,
    handler: &mut EventHandler,
    dispatcher: &mut ActionDispatcher,
    mainctrl: &mut MainController,
    typist: &mut Typist,
    default_device: &Rc<InputDeviceInfo>,
) -> anyhow::Result<(Option<MainAction>, Reply)> {
    match command {
        IpcCommand::Reply(reply) => Ok((None, reply)),
        IpcCommand::GetMode => Ok((None, Reply::msg(handler.current_mode()))),
        IpcCommand::SetMode(mode) => {
            handler.set_mode_external(&mode);
            Ok((None, Reply::ok()))
        }
        IpcCommand::SendKey {
            scope,
            device,
            combos,
            phases,
        } => {
            match scope {
                // Raw: no rule applies, emit straight through the output device.
                InjectScope::Raw => {
                    for combo in &combos {
                        for action in to_actions(combo, phases) {
                            if let Some(main_action) = dispatcher.on_action(action, mainctrl, true)? {
                                return Ok((Some(main_action), Reply::ok()));
                            }
                        }
                    }
                    Ok((None, Reply::ok()))
                }
                // Remap: feed the events through the normal pipeline, with the
                // synthetic device identity so `device:` conditions can match them.
                // Injecting through `on_events` keeps the IPC decoupled from
                // EventHandler internals.
                InjectScope::Remap => {
                    let device = device
                        .map(|name| {
                            Rc::new(InputDeviceInfo {
                                name,
                                path: PathBuf::from("ipc"),
                                product: 0,
                                vendor: 0,
                            })
                        })
                        .unwrap_or_else(|| default_device.clone());
                    let mut events = Vec::new();
                    for combo in combos {
                        events.extend(
                            combo
                                .to_events(phases)
                                .into_iter()
                                .map(|key_event| Event::Key(device.clone(), key_event)),
                        );
                    }
                    let actions = handler
                        .on_events(events, config, &mut mainctrl.wmclient, &mainctrl.timeout_manager)
                        .map_err(|err| anyhow!("EventHandler failed: {err:?}"))?;
                    for action in actions {
                        if let Some(main_action) = dispatcher.on_action(action, mainctrl, true)? {
                            return Ok((Some(main_action), Reply::ok()));
                        }
                    }
                    Ok((None, Reply::ok()))
                }
            }
        }
        IpcCommand::Type {
            layout,
            variant,
            methods,
            text,
        } => {
            let methods = validate_methods(methods);
            let combos = typist.combos(layout.as_deref(), variant.as_deref(), &methods, &text)?;
            for combo in &combos {
                for action in to_actions(combo, KeyPhases::Tap) {
                    if let Some(_) = dispatcher.on_action(action, mainctrl, true)? {
                        unreachable!();
                    }
                }
            }
            Ok((None, Reply::ok()))
        }
        IpcCommand::Action(action) => Ok((dispatcher.on_action(action, mainctrl, true)?, Reply::ok())),
    }
}

/// Modifier presses, key press/release, modifier releases in reverse order.
/// `down`/`up` select which halves are produced (keydown/keyup commands).
fn to_actions(combo: &Combo, phases: KeyPhases) -> Vec<Action> {
    combo
        .to_events(phases)
        .into_iter()
        .map(|key_event| Action::KeyEvent(key_event))
        .collect()
}

pub fn default_methods() -> Vec<TypingMethod> {
    vec![TypingMethod::Keys, TypingMethod::Compose, TypingMethod::Unicode]
}

pub fn validate_methods(words: Option<Vec<TypingMethod>>) -> Vec<TypingMethod> {
    let words = words.unwrap_or_default();
    if words.is_empty() {
        return default_methods();
    }
    let mut methods = Vec::new();
    for method in words {
        if !methods.contains(&method) {
            methods.push(method);
        }
    }
    methods
}
