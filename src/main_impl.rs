use crate::action_dispatcher::ActionDispatcher;
use crate::client::{print_open_windows, print_supported_desktops};
use crate::config::{load_configs, Config};
use crate::device::{
    choose_device_name, open_device, output_device, print_device_details, print_device_list,
    select_input_devices_from_paths, InputDevice, InputDeviceInfo,
};
use crate::event::{Event, RelativeEvent};
use crate::event_handler::EventHandler;
use crate::ipc_server::{InjectScope, IpcCommand, IpcServer, KeyPhases};
use crate::key_repeater::KeyRepeater;
use crate::main_controller::MainController;
use crate::platform::{ConfigWatcher, DeviceWatcher, ENODEV_EVDEV, EVDEV_NOT_SUPPORTED};
use crate::plugin::{apply_plugin, Plugin};
use crate::throttle_emit::ThrottleEmit;
use crate::timeout_manager::TimeoutManager;
use anyhow::{anyhow, bail, Context};
use clap::{CommandFactory, Parser, ValueEnum};
use clap_complete::Shell;
use evdev::RelativeAxisCode;
use nix::sys::select::{select, FdSet};
use nix::sys::timerfd::{ClockId, TimerFd, TimerFlags};
use std::collections::HashMap;
use std::io::stdout;
use std::os::fd::{AsFd, RawFd};
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

#[derive(Parser, Debug)]
#[command(version, subcommand_negates_reqs = true)]
struct Args {
    /// Limit input devices to the given names or paths. Default is all keyboards.
    #[arg(long, value_delimiter = ',')]
    device: Vec<String>,
    /// Ignore input devices with the given names or paths.
    #[arg(long, value_delimiter = ',')]
    ignore: Vec<String>,
    /// Listen to mouse devices. Default is false.
    /// Trackpads, tablets and other absolute devices are not supported.
    #[arg(long, verbatim_doc_comment)]
    mouse: bool,
    /// Watch for new devices or changing configuration files.
    /// Default is not watching for either.
    /// Examples
    /// - xremap --watch config.yml               # watch devices
    /// - xremap --watch=config config.yml        # watch configuration files
    /// - xremap --watch=config,device config.yml # watch both
    #[arg(long, value_enum, num_args = 0.., value_delimiter = ',', require_equals = true,
           default_missing_value = "device", verbatim_doc_comment)]
    watch: Vec<WatchTargets>,
    /// Generate shell completions
    ///
    /// You can use them by storing in your shells completion file or by running
    /// - in bash: eval "$(xremap --completions bash)"
    /// - in fish: xremap --completions fish | source
    #[arg(long, value_enum, display_order = 100, value_name = "SHELL", verbatim_doc_comment)]
    completions: Option<Shell>,
    /// Choose the name of the created output device.
    /// Default is 'xremap' or 'xremap pid=xx'
    #[arg(long)]
    output_device_name: Option<String>,
    /// Config file(s)
    ///
    /// When more than one file is given, then will modmap, keymap and virtual_modifiers
    /// from the subsequent files be merged into the first configuration file.
    #[arg(required_unless_present = "completions",
        required_unless_present = "list_desktops",
        required_unless_present = "list_devices",
        required_unless_present = "device_details",
        required_unless_present = "list_windows",
        required_unless_present = "bridge",
        num_args = 1.., verbatim_doc_comment)]
    configs: Vec<PathBuf>,
    /// Choose the vendor value of the created output device.
    /// Must be given in hexadecimal with or without a prefix '0x'.
    /// Default is: 0x1234
    #[arg(long, verbatim_doc_comment)]
    vendor: Option<String>,
    /// Choose the product value of the created output device.
    /// Must be given in hexadecimal with or without a prefix '0x'.
    /// Default is: 0x5678
    #[arg(long, verbatim_doc_comment)]
    product: Option<String>,
    /// Choose the desktop or window manager to connect to.
    /// Default is: auto select
    #[arg(long, verbatim_doc_comment)]
    desktop: Option<Desktop>,
    /// List the desktops xremap supports in the current variant.
    #[arg(long, verbatim_doc_comment)]
    list_desktops: bool,
    /// List info about devices
    #[arg(long)]
    list_devices: bool,
    /// Show device details
    #[arg(long)]
    device_details: bool,
    /// List open windows. Use this to get app_class and title.
    /// Since v0.15.5. Not supported for GNOME Wayland or KDE Wayland.
    #[arg(long, verbatim_doc_comment)]
    list_windows: bool,
    /// Validate the config file(s) and exit without starting xremap.
    /// The exit code is non-zero when the config is invalid.
    #[arg(long, verbatim_doc_comment)]
    validate_config: bool,
    /// Suppress logging of window title and application changes.
    /// Default is false. Since v0.14.10.
    #[arg(long, verbatim_doc_comment)]
    no_window_logging: bool,
    /// Allow remappings to execute programs. Default is ambiguous. Since v0.15.1
    #[arg(long)]
    allow_launch: Option<bool>,
    /// Open a bridge from the desktop environment to the xremap system service.
    /// Since v0.15.1
    #[arg(long, verbatim_doc_comment)]
    bridge: bool,
    /// Control a running xremap over its IPC socket.
    ///
    /// The first argument selects the subcommand; everything else is a config
    /// file. See doc/reference_ipc.md for the protocol.
    #[command(subcommand)]
    command: Option<crate::client_mode::ClientCommand>,
    /// IPC socket path for the client subcommands. Default is
    /// $XDG_RUNTIME_DIR/xremap.sock, overridable with XREMAP_SOCKET.
    #[arg(long, global = true)]
    socket: Option<PathBuf>,
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
enum WatchTargets {
    /// add new devices automatically
    Device,
    /// reload the config automatically
    Config,
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Desktop {
    Gnome,
    X11,
    Hypr,
    Kde,
    Wlroots,
    Niri,
    Cosmic,
    Pantheon,
    Socket,
    Auto,
    None,
}

// Action that the main loop must perform.
#[derive(Debug)]
pub enum MainAction {
    Exit,
    Reload { full: bool },
    RemoveDevice(Rc<InputDeviceInfo>),
}

/// Run xremap CLI
///  - Inits logging.
///  - Parses command-line arguments.
///  - Loads configuration file.
///  - Selects input devices.
///  - Creates output device.
///  - Enters infinite event-loop that listens on input devices.
pub fn xremap_cli(mut plugin: impl Plugin) -> anyhow::Result<()> {
    env_logger::init();

    let Args {
        device: device_filter,
        ignore: ignore_filter,
        mouse,
        watch,
        configs: config_paths,
        completions,
        output_device_name,
        product,
        vendor,
        desktop,
        list_desktops,
        list_devices,
        device_details,
        list_windows,
        validate_config,
        no_window_logging,
        allow_launch,
        bridge,
        command,
        socket,
    } = Args::parse();

    let desktop = desktop.unwrap_or(Desktop::Auto);

    if let Some(command) = command {
        return crate::client_mode::run(command, socket);
    }

    if let Some(shell) = completions {
        clap_complete::generate(shell, &mut Args::command(), "xremap", &mut stdout());
        return Ok(());
    }

    if device_details {
        print_device_details()?;
        return Ok(());
    }

    if list_devices {
        print_device_list()?;
        return Ok(());
    }

    if list_windows {
        return print_open_windows(desktop);
    }

    if list_desktops {
        print_supported_desktops();
        return Ok(());
    }

    if bridge {
        // Default deny launch
        return crate::bridge::main(!no_window_logging, allow_launch.unwrap_or(false), desktop);
    }

    let watch_devices = watch.contains(&WatchTargets::Device);
    let watch_config = watch.contains(&WatchTargets::Config);

    let vendor = u16::from_str_radix(vendor.unwrap_or_default().trim_start_matches("0x"), 16).unwrap_or(0x1234);
    let product = u16::from_str_radix(product.unwrap_or_default().trim_start_matches("0x"), 16).unwrap_or(0x5678);

    // Configuration
    let mut config = match load_configs(&config_paths) {
        Ok(config) => config,
        Err(e) => bail!(
            "Failed to load config '{}': {}",
            config_paths
                .iter()
                .map(|p| p.to_string_lossy())
                .collect::<Vec<_>>()
                .join("', '"),
            e
        ),
    };

    // Must be before anything touches devices, so it works without device permissions.
    if validate_config {
        println!("Config is valid");
        return Ok(());
    }

    // Device name
    let own_device = output_device_name.unwrap_or_else(choose_device_name);

    'main_loop: loop {
        let timeout_manager = Rc::new(TimeoutManager::new());

        // Create the device watcher before scanning devices to prevent race-condition.
        let device_watcher = DeviceWatcher::new(watch_devices).context("Setting up device watcher")?;

        let initial_paths = match &device_watcher {
            Some(watcher) => watcher
                .initial_device_paths()
                .context("Enumerating initialized input devices")?,
            None => None,
        };
        let mut input_devices = select_input_devices_from_paths(
            &device_filter,
            &ignore_filter,
            mouse,
            watch_devices,
            &own_device,
            initial_paths,
        )?;

        // Watchers
        let mut config_watcher =
            ConfigWatcher::new(watch_config, config_paths.clone(), config.config_watch_debounce_ms)?;

        // IPC server (disabled unless `ipc.socket` is set in the config)
        let mut ipc = build_ipc(&config)?;

        // Default allow launch (Change to false in a major upgrade)
        let mut mainctrl =
            MainController::new(!no_window_logging, allow_launch.unwrap_or(true), desktop, timeout_manager.clone());

        // EventHandler
        let timer = TimerFd::new(ClockId::CLOCK_MONOTONIC, TimerFlags::empty())?;
        let mut handler = EventHandler::new(timer, &config);

        // Key repeat for devices that don't repeat keys (disabled unless `emulate_key_repeat` is set in the config)
        let mut key_repeater = match &config.emulate_key_repeat {
            Some(options) => Some(KeyRepeater::new(options)?),
            None => None,
        };

        let output_device = output_device(
            input_devices.values().next().map(InputDevice::bus_type),
            config.enable_wheel,
            vendor,
            product,
            &own_device,
        )
        .context("Failed to prepare an output device")?;

        let throttle_emit = if config.throttle_ms == 0 {
            None
        } else {
            Some(ThrottleEmit::new(Duration::from_millis(config.throttle_ms)))
        };

        let mut dispatcher = ActionDispatcher::new(output_device, throttle_emit);

        if config.notifications {
            mainctrl.show_popup("Ready", None);
        }

        'event_loop: loop {
            let main_action = event_loop(
                &mut input_devices,
                &device_watcher,
                &mut config_watcher,
                &mut ipc,
                &timeout_manager,
                &mut key_repeater,
                &mut handler,
                &mut dispatcher,
                &config,
                &mut mainctrl,
                &device_filter,
                &ignore_filter,
                mouse,
                &own_device,
                &mut plugin,
            )?;

            match main_action {
                MainAction::Exit => {
                    return Ok(());
                }
                MainAction::Reload { full } => match load_configs(&config_paths) {
                    Ok(new_config) => {
                        // A partial reload deliberately leaves the IPC listener
                        // untouched: rebuilding it would drop client connections,
                        // and `ipc:` settings rarely change. They take effect on
                        // a full reload ({ action: reload }) or a restart.
                        config = new_config;
                        if config.notifications {
                            mainctrl.show_popup("Ready", None);
                        }
                        if full {
                            continue 'main_loop;
                        } else {
                            // The new config is only partially used.
                            println!("Config Reloaded");
                            continue 'event_loop;
                        }
                    }
                    Err(err) => {
                        if config.notifications {
                            mainctrl.show_popup("Config error", Some(&err.to_string()));
                        }
                        println!("Config error: {}", err.to_string());
                        continue 'event_loop;
                    }
                },
                MainAction::RemoveDevice(device_info) => {
                    println!("Found a removed device: {:?}", device_info.name);
                    input_devices.retain(|path, _| device_info.path != *path);

                    if let Some(key_repeater) = &mut key_repeater {
                        key_repeater.on_device_removed(&device_info)?;
                    }

                    if input_devices.is_empty() {
                        if watch_devices {
                            println!("No device was selected, but --watch is waiting for new devices.");
                        } else {
                            bail!("Last device was removed, and not watching for new devices");
                        }
                    }
                    continue 'event_loop;
                }
            }
        }
    }
}

fn event_loop(
    input_devices: &mut HashMap<PathBuf, InputDevice>,
    device_watcher: &Option<DeviceWatcher>,
    config_watcher: &mut Option<ConfigWatcher>,
    ipc: &mut Option<IpcState>,
    timeout_manager: &Rc<TimeoutManager>,
    key_repeater: &mut Option<KeyRepeater>,
    handler: &mut EventHandler,
    dispatcher: &mut ActionDispatcher,
    config: &Config,
    mainctrl: &mut MainController,
    device_filter: &[String],
    ignore_filter: &[String],
    mouse: bool,
    own_device: &str,
    plugin: &mut impl Plugin,
) -> anyhow::Result<MainAction> {
    'event_loop: loop {
        let readable_fds = select_readable(
            input_devices.values(),
            &device_watcher,
            &config_watcher,
            ipc,
            &handler,
            &timeout_manager,
            key_repeater,
        )?;

        if readable_fds.contains(&handler.as_fd().as_raw_fd()) {
            match handle_events(handler, dispatcher, &config, vec![Event::OverrideTimeout], mainctrl, plugin) {
                Ok(None) => {}
                Ok(Some(main_action)) => return Ok(main_action),
                Err(error) => println!("Error on remap timeout: {error}"),
            };
        }

        if readable_fds.contains(&timeout_manager.as_fd().as_raw_fd()) {
            if timeout_manager.need_timeout()? {
                match handle_events(handler, dispatcher, config, vec![Event::Tick], mainctrl, plugin) {
                    Ok(None) => {}
                    Ok(Some(main_action)) => return Ok(main_action),
                    Err(error) => println!("Error on timeout: {error}"),
                };
            }
        }

        for input_device in input_devices.values_mut() {
            if !readable_fds.contains(&input_device.as_fd().as_raw_fd()) {
                continue;
            }

            if let Some(main_action) =
                handle_input_events(input_device, key_repeater, handler, dispatcher, &config, mainctrl, plugin)?
            {
                return Ok(main_action);
            }
        }

        // Key repeat comes after the input devices, so a release that's already waiting stops the repeat first.
        if let Some(key_repeater) = key_repeater {
            if readable_fds.contains(&key_repeater.as_fd().as_raw_fd()) {
                if let Some(event) = key_repeater.on_timeout()? {
                    match handle_events(handler, dispatcher, config, vec![event], mainctrl, plugin) {
                        Ok(None) => {}
                        Ok(Some(main_action)) => return Ok(main_action),
                        Err(error) => println!("Error on key repeat: {error}"),
                    };
                }
            }
        }

        if let Some(ipc) = ipc {
            match ipc.handle(&readable_fds, handler, dispatcher, config, mainctrl)? {
                Some(action) => return Ok(action),
                None => {} // No main action.
            };
        }

        if let Some(device_watcher) = &device_watcher {
            if let Ok(events) = device_watcher.read_events() {
                handle_device_changes(events, input_devices, &device_filter, &ignore_filter, mouse, &own_device);
            }
        }

        if let Some(config_watcher) = config_watcher.as_mut() {
            match config_watcher.handle(readable_fds) {
                Ok(Some(action)) => return Ok(action),
                _ => {}
            };
            continue 'event_loop;
        }
    }
}

#[cfg_attr(target_os = "freebsd", allow(unused_variables))]
fn select_readable<'a>(
    devices: impl Iterator<Item = &'a InputDevice>,
    device_watcher: &Option<DeviceWatcher>,
    config_watcher: &Option<ConfigWatcher>,
    ipc: &Option<IpcState>,
    event_handler: &impl AsFd,
    timeout_manager: &Rc<TimeoutManager>,
    key_repeater: &Option<KeyRepeater>,
) -> anyhow::Result<Vec<RawFd>> {
    let mut timeout = ipc.as_ref().and_then(|ipc| ipc.server.accept_retry_delay());
    let mut read_fds = FdSet::new();
    read_fds.insert(event_handler.as_fd());
    read_fds.insert(timeout_manager.as_fd());
    if let Some(key_repeater) = key_repeater {
        read_fds.insert(key_repeater.as_fd());
    }
    for device in devices {
        read_fds.insert(device.as_fd());
    }
    if let Some(ipc) = ipc {
        for fd in ipc.server.fds() {
            read_fds.insert(fd);
        }
    }
    #[cfg(target_os = "linux")]
    if let Some(device_watcher) = device_watcher {
        read_fds.insert(device_watcher.as_fd());
    }
    #[cfg(target_os = "linux")]
    if let Some(config_watcher) = config_watcher {
        read_fds.insert(config_watcher.borrow_timer());
        read_fds.insert(config_watcher.borrow_inotify());
    }
    select(None, &mut read_fds, None, None, timeout.as_mut())?;

    // Make the result independent of borrowed fds
    Ok(read_fds.fds(None).map(|fd| fd.as_raw_fd()).collect())
}

/// Runtime state of the IPC server.
struct IpcState {
    server: IpcServer,
    /// Enable the injection command family.
    inject_enabled: bool,
    /// Resolves text to key combos for the `type` command.
    typist: crate::typist::Typist,
}

impl IpcState {
    fn handle(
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
                    Ok(line) => crate::ipc_server::handle_command(
                        &line,
                        handler.current_mode(),
                        self.inject_enabled,
                        &mut self.typist,
                    ),
                    Err(reason) => (None, crate::ipc_server::Reply::Err(reason)),
                };
                let mut next_action = None;
                if let Some(command) = command {
                    match execute_ipc_command(command, config, handler, dispatcher, mainctrl) {
                        Ok(action) => next_action = action,
                        Err(err) => reply = crate::ipc_server::Reply::Err(format!("{err:#}")),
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

fn build_ipc(config: &Config) -> anyhow::Result<Option<IpcState>> {
    let Some(ipc) = &config.ipc else { return Ok(None) };
    let server = IpcServer::new(&ipc.socket)
        .with_context(|| format!("Failed to start IPC server on {}", ipc.socket.display()))?;
    println!("IPC socket listening on {}", ipc.socket.display());
    Ok(Some(IpcState {
        server,
        inject_enabled: ipc.inject,
        typist: crate::typist::Typist::new(),
    }))
}

fn execute_ipc_command(
    command: IpcCommand,
    config: &Config,
    handler: &mut EventHandler,
    dispatcher: &mut ActionDispatcher,
    mainctrl: &mut MainController,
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
        IpcCommand::Sleep(duration) => dispatcher.on_action(crate::action::Action::Delay(duration), mainctrl),
        IpcCommand::Wheel { horizontal, amount } => {
            // Without `enable_wheel` the output device has no REL_WHEEL/HWHEEL
            // axis, and emitting an unregistered axis is silently dropped by
            // the kernel. Fail loudly instead of replying `ok` for no effect.
            anyhow::ensure!(config.enable_wheel, "wheel events are disabled (set `enable_wheel: true` to inject them)");
            let code = if horizontal {
                RelativeAxisCode::REL_HWHEEL.0
            } else {
                RelativeAxisCode::REL_WHEEL.0
            };
            dispatcher.on_action(crate::action::Action::RelativeEvent(RelativeEvent::new_with(code, amount)), mainctrl)
        }
        IpcCommand::MoveMouse { x, y } => dispatcher.on_action(
            crate::action::Action::MouseMovementEventCollection(vec![
                RelativeEvent::new_with(RelativeAxisCode::REL_X.0, x),
                RelativeEvent::new_with(RelativeAxisCode::REL_Y.0, y),
            ]),
            mainctrl,
        ),
    }
}

/// Simulated source device for injected keys that do not name one.
const IPC_DEFAULT_DEVICE: &str = "xremap-ipc";

fn apply_send_key(
    scope: InjectScope,
    device: &Option<String>,
    combos: &[crate::ipc_server::Combo],
    phases: KeyPhases,
    handler: &mut EventHandler,
    dispatcher: &mut ActionDispatcher,
    config: &Config,
    mainctrl: &mut MainController,
) -> anyhow::Result<Option<MainAction>> {
    let (down, up) = match phases {
        KeyPhases::Tap => (true, true),
        KeyPhases::Down => (true, false),
        KeyPhases::Up => (false, true),
    };
    match scope {
        // Raw: no rule applies, emit straight through the output device.
        InjectScope::Raw => {
            for combo in combos {
                for action in combo.to_actions(down, up) {
                    if let Some(main_action) = dispatcher.on_action(action, mainctrl)? {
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
            let device_info = Rc::new(InputDeviceInfo {
                name: device.clone().unwrap_or_else(|| IPC_DEFAULT_DEVICE.to_string()),
                path: PathBuf::from("ipc"),
                product: 0,
                vendor: 0,
            });
            let mut events = Vec::new();
            for combo in combos {
                events.extend(combo.to_events(device_info.clone(), down, up));
            }
            let actions = handler
                .on_events(events, config, &mut mainctrl.wmclient, &mainctrl.timeout_manager)
                .map_err(|err| anyhow!("EventHandler failed: {err:?}"))?;
            for action in actions {
                if let Some(main_action) = dispatcher.on_action(action, mainctrl)? {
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
    paste: &crate::ipc_server::Combo,
    restore: bool,
    dispatcher: &mut ActionDispatcher,
    mainctrl: &mut MainController,
) -> anyhow::Result<Option<MainAction>> {
    // Save the previous clipboard first: writing the new text destroys it, and
    // reading it back later would return the text we just wrote.
    let previous = restore.then(crate::clipboard::read).flatten();
    crate::clipboard::write(text).map_err(|err| anyhow!("failed to write clipboard: {err}"))?;
    for action in paste.to_actions(true, true) {
        if let Some(main_action) = dispatcher.on_action(action, mainctrl)? {
            return Ok(Some(main_action));
        }
    }
    if let Some(previous) = previous {
        crate::clipboard::restore_later(previous, std::time::Duration::from_millis(500));
    }
    Ok(None)
}

fn handle_input_events(
    input_device: &mut InputDevice,
    key_repeater: &mut Option<KeyRepeater>,
    handler: &mut EventHandler,
    dispatcher: &mut ActionDispatcher,
    config: &Config,
    mainctrl: &mut MainController,
    plugin: &mut impl Plugin,
) -> anyhow::Result<Option<MainAction>> {
    let info = Rc::new(input_device.to_info());
    let events = match input_device.fetch_events() {
        Err(err) if err.raw_os_error() == Some(ENODEV_EVDEV) || err.raw_os_error() == Some(EVDEV_NOT_SUPPORTED) => {
            // The device doesn't exist anymore.
            return Ok(Some(MainAction::RemoveDevice(info)));
        }
        events => events.context("Error fetching input events")?,
    };

    let input_events: Vec<Event> = events.into_iter().map(|e| Event::new(info.clone(), e)).collect();

    if let Some(key_repeater) = key_repeater {
        // Devices that repeat keys themselves are left alone.
        if !input_device.emits_repeat() {
            for event in &input_events {
                if let Event::KeyEvent(device, key_event) = event {
                    key_repeater.on_key_event(device, key_event)?;
                }
            }
        }
    }

    handle_events(handler, dispatcher, config, input_events, mainctrl, plugin)
}

// Handle an Event with EventHandler, and dispatch Actions with ActionDispatcher
fn handle_events<T: Plugin>(
    handler: &mut EventHandler,
    dispatcher: &mut ActionDispatcher,
    config: &Config,
    mut events: Vec<Event>,
    mainctrl: &mut MainController,
    plugin: &mut T,
) -> anyhow::Result<Option<MainAction>> {
    if T::IMPLEMENTED {
        events = apply_plugin(plugin, events)
    };

    let actions = handler
        .on_events(events, config, &mut mainctrl.wmclient, &mainctrl.timeout_manager)
        .map_err(|err| anyhow!("EventHandler failed: {err:?}"))?;

    for action in actions {
        let main_action = dispatcher.on_action(action, mainctrl)?;
        // Stop processing actions, if an action for main is returned.
        if main_action.is_some() {
            return Ok(main_action);
        }
    }
    Ok(None)
}

fn handle_device_changes(
    events: Vec<PathBuf>,
    input_devices: &mut HashMap<PathBuf, InputDevice>,
    device_filter: &[String],
    ignore_filter: &[String],
    mouse: bool,
    own_device: &str,
) {
    // Ignore already grabbed devices.
    // A problem that could occur is an old device in `input_devices` which is stale.
    // So ignoring an event for that path would be incorrect. But `handle_input_events` removes
    // the devices reliably, before this function gets an event for a new devive on the same path.
    let mut ignore: Vec<PathBuf> = input_devices.iter().map(|(path, _)| path).cloned().collect();

    input_devices.extend(events.into_iter().filter_map(|path| {
        if ignore.contains(&path) {
            return None;
        }
        ignore.push(path.clone());
        let mut device = open_device(path)?;
        if device.is_input_device(device_filter, ignore_filter, mouse, own_device) && device.grab() {
            Some(device.into())
        } else {
            None
        }
    }));
}
