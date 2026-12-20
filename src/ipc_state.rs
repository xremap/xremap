use crate::action::Action;
use crate::action_dispatcher::ActionDispatcher;
use crate::client_mode::{InjectScope, MethodList};
use crate::config::Config;
use crate::device::InputDeviceInfo;
use crate::event::{Event, KeyEvent, KeyValue};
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

/// Simulated source device for injected keys that do not name one.
const IPC_DEFAULT_DEVICE: &str = "xremap-ipc";

/// Runtime state of the IPC server.
pub struct IpcState {
    pub server: IpcServer,
    /// Enable the injection command family.
    inject_enabled: bool,
    /// Resolves text to key combos for the `type` command.
    typist: Typist,
}

impl IpcState {
    pub fn new(config: &Config) -> anyhow::Result<Option<IpcState>> {
        let Some(ipc) = &config.ipc else { return Ok(None) };
        let server = IpcServer::new(&ipc.socket)
            .with_context(|| format!("Failed to start IPC server on {}", ipc.socket.display()))?;
        Ok(Some(IpcState {
            server,
            inject_enabled: ipc.inject,
            typist: Typist::new(),
        }))
    }

    pub fn handle(
        &mut self,
        readable_fds: &Vec<RawFd>,
        handler: &mut EventHandler,
        dispatcher: &mut ActionDispatcher,
        config: &Config,
        mainctrl: &mut MainController,
    ) -> anyhow::Result<Option<MainAction>> {
        for fd in readable_fds {
            let Some(mut batch) = self.server.handle_readable(*fd) else {
                continue;
            };
            for line in std::mem::take(&mut batch.lines) {
                match &line {
                    Ok(line) => log::debug!("ipc: received {:?} ({} bytes)", line, line.len()),
                    Err(reason) => log::debug!("ipc: received undecodable line: {reason}"),
                }
                let (command, mut reply) = match line {
                    Ok(line) => {
                        prepare_command(&line, handler.current_mode(), self.inject_enabled, config.enable_wheel)
                    }
                    Err(reason) => (None, Reply::Err(reason)),
                };
                let mut next_action = None;
                if let Some(command) = command {
                    match execute_ipc_command(command, config, handler, dispatcher, mainctrl, &mut self.typist) {
                        Ok(action) => next_action = action,
                        Err(err) => reply = Reply::Err(format!("{err:#}")),
                    }
                }
                // Execution errors are command-local. Reply only after the
                // side effects so the next line observes the updated state.
                let reply_failed = if let Err(err) = batch.reply(&reply) {
                    eprintln!("xremap ipc: failed to write reply: {err}");
                    true
                } else {
                    false
                };
                // A disconnected client must not cancel an exit/restart that
                // its configured key action already requested.
                if let Some(action) = next_action {
                    return Ok(Some(action));
                }
                if reply_failed {
                    break;
                }
            }
        }

        Ok(None)
    }
}

fn execute_ipc_command(
    command: IpcCommand,
    config: &Config,
    handler: &mut EventHandler,
    dispatcher: &mut ActionDispatcher,
    mainctrl: &mut MainController,
    typist: &mut Typist,
) -> anyhow::Result<Option<MainAction>> {
    match command {
        IpcCommand::SetMode(mode) => {
            handler.set_mode_external(&mode);
            Ok(None)
        }
        IpcCommand::SendKey {
            scope,
            device,
            combos,
            phases,
        } => apply_send_key(scope, &device, &combos, phases, handler, dispatcher, config, mainctrl),
        IpcCommand::Paste { text, paste, restore } => apply_paste(&text, &paste, restore, dispatcher, mainctrl),
        IpcCommand::Type {
            layout,
            variant,
            method,
            text,
        } => {
            let methods = MethodList::parse(method.unwrap_or_default());
            let combos: Vec<Combo> = typist
                .combos(layout.as_deref(), variant.as_deref(), &methods, &text)
                .map_err(|errmsg| anyhow!(errmsg))?;
            apply_send_key(InjectScope::Raw, &None, &combos, KeyPhases::Tap, handler, dispatcher, config, mainctrl)
        }
        IpcCommand::Action(action) => dispatcher.on_action(action, mainctrl, true),
    }
}

fn apply_send_key(
    scope: InjectScope,
    device: &Option<String>,
    combos: &[Combo],
    phases: KeyPhases,
    handler: &mut EventHandler,
    dispatcher: &mut ActionDispatcher,
    config: &Config,
    mainctrl: &mut MainController,
) -> anyhow::Result<Option<MainAction>> {
    match scope {
        // Raw: no rule applies, emit straight through the output device.
        InjectScope::Raw => {
            for combo in combos {
                for action in to_actions(combo, phases) {
                    if let Some(main_action) = dispatcher.on_action(action, mainctrl, true)? {
                        return Ok(Some(main_action));
                    }
                }
            }
            Ok(None)
        }
        // Remap: feed the events through the normal pipeline, with the
        // synthetic device identity so `device:` conditions can match them.
        // Injecting through `on_events` keeps the IPC decoupled from
        // EventHandler internals.
        InjectScope::Remap => {
            let device = Rc::new(InputDeviceInfo {
                name: device.clone().unwrap_or_else(|| IPC_DEFAULT_DEVICE.to_string()),
                path: PathBuf::from("ipc"),
                product: 0,
                vendor: 0,
            });
            let mut events = Vec::new();
            for combo in combos {
                events.extend(
                    to_events(combo, phases)
                        .into_iter()
                        .map(|key_event| Event::Key(device.clone(), key_event)),
                );
            }
            let actions = handler
                .on_events(events, config, &mut mainctrl.wmclient, &mainctrl.timeout_manager)
                .map_err(|err| anyhow!("EventHandler failed: {err:?}"))?;
            for action in actions {
                if let Some(main_action) = dispatcher.on_action(action, mainctrl, true)? {
                    return Ok(Some(main_action));
                }
            }
            Ok(None)
        }
    }
}

/// Write text to the clipboard and send the paste combo. Typing arbitrary
/// Unicode through applications that do not implement the `Ctrl+Shift+U`
/// input convention.
fn apply_paste(
    text: &str,
    paste: &Combo,
    restore: bool,
    dispatcher: &mut ActionDispatcher,
    mainctrl: &mut MainController,
) -> anyhow::Result<Option<MainAction>> {
    // Save the previous clipboard first: writing the new text destroys it, and
    // reading it back later would return the text we just wrote.
    let previous = restore.then(crate::clipboard::read).flatten();
    crate::clipboard::write(text).map_err(|err| anyhow!("failed to write clipboard: {err}"))?;
    for action in to_actions(paste, KeyPhases::Tap) {
        if let Some(main_action) = dispatcher.on_action(action, mainctrl, true)? {
            return Ok(Some(main_action));
        }
    }
    if let Some(previous) = previous {
        crate::clipboard::restore_later(previous, std::time::Duration::from_millis(500));
    }
    Ok(None)
}

/// Modifier presses, key press/release, modifier releases in reverse order.
/// `down`/`up` select which halves are produced (keydown/keyup commands).
fn to_actions(combo: &Combo, phases: KeyPhases) -> Vec<Action> {
    to_events(combo, phases)
        .into_iter()
        .map(|key_event| Action::KeyEvent(key_event))
        .collect()
}

fn to_events(combo: &Combo, phases: KeyPhases) -> Vec<KeyEvent> {
    let mut pairs = Vec::with_capacity(combo.modifiers.len() * 2 + 2);
    if phases == KeyPhases::Tap || phases == KeyPhases::Down {
        for modifier in &combo.modifiers {
            pairs.push(KeyEvent::new(*modifier, KeyValue::Press));
        }
        pairs.push(KeyEvent::new(combo.key, KeyValue::Press));
    }
    if phases == KeyPhases::Tap || phases == KeyPhases::Up {
        pairs.push(KeyEvent::new(combo.key, KeyValue::Release));
        for modifier in combo.modifiers.iter().rev() {
            pairs.push(KeyEvent::new(*modifier, KeyValue::Release));
        }
    }
    pairs
}
