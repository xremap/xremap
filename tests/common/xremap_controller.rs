use crate::common::stream_controller::StreamController;
use crate::common::{
    get_random_device_name, get_virtual_device, key_press, key_release, try_fetch_events, wait_for_device,
    wait_for_grabbed, VirtualDeviceInfo,
};
use anyhow::{bail, Result};
use evdev::{Device, EventType, InputEvent, KeyCode as Key};
use std::cell::Cell;
use std::io::Write;
use std::iter::repeat_with;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use xremap::private::{device_is_gone, until, SEPARATOR};

pub enum InputDeviceFilter {
    NoFilter,
    RandomName,
    CustomFilter { filter: String },
}

pub struct XremapBuilder {
    nocapture_: bool,
    log_level_: String,
    allow_stdio_errors_: bool,
    // None means open a new input device
    custom_input_device_: InputDeviceFilter,
    ignore_device_: Option<String>,
    open_for_fetch_: bool,
    watch_: bool,
    watch_config_: bool,
    validate_config_: bool,
    config_file: Option<String>,
    free_form: Vec<String>,
    env_vars: Vec<(String, String)>,
    process_name: String,
    controller_logging: bool,
    ipc_path: Option<String>,
    ipc_inject: bool,
    stdin: Option<String>,
}

impl XremapBuilder {
    fn new() -> Self {
        Self {
            nocapture_: false,
            log_level_: "debug".into(),
            allow_stdio_errors_: false,
            custom_input_device_: InputDeviceFilter::RandomName,
            ignore_device_: None,
            // If output from xremap isn't grabbed, the events
            // goes to the 'host', so disable with care.
            open_for_fetch_: true,
            watch_: false,
            watch_config_: false,
            validate_config_: false,
            config_file: Some("tests/common/config-test.yml".to_string()),
            free_form: vec![],
            env_vars: vec![],
            process_name: "xremap".into(),
            controller_logging: true,
            ipc_path: None,
            ipc_inject: false,
            stdin: None,
        }
    }

    pub fn nocapture(&mut self) -> &mut Self {
        self.nocapture_ = true;
        self
    }

    pub fn log_level(&mut self, log_level: impl Into<String>) -> &mut Self {
        self.log_level_ = log_level.into();
        self
    }

    pub fn allow_stdio_errors(&mut self, allow_stdio_errors: bool) -> &mut Self {
        self.allow_stdio_errors_ = allow_stdio_errors;
        self
    }

    pub fn input_device(&mut self, filter: InputDeviceFilter) -> &mut Self {
        self.custom_input_device_ = filter;
        self
    }

    pub fn ignore_device(&mut self, name: impl Into<String>) -> &mut Self {
        self.ignore_device_ = Some(name.into());
        self
    }

    pub fn not_open_for_fetch(&mut self) -> &mut Self {
        self.open_for_fetch_ = false;
        self
    }

    pub fn watch(&mut self, value: bool) -> &mut Self {
        self.watch_ = value;
        self
    }

    pub fn validate_config(&mut self, value: bool) -> &mut Self {
        self.validate_config_ = value;
        self
    }

    pub fn watch_config(&mut self, config: &str) -> Result<&mut Self> {
        // Custom config file is required, because static config file must not be changed.
        self.config(config)?;
        self.watch_config_ = true;
        Ok(self)
    }

    pub fn config(&mut self, config: &str) -> Result<&mut Self> {
        let filename =
            format!("xremap_config_{}.yml", repeat_with(fastrand::alphanumeric).take(10).collect::<String>());
        let config_file = std::env::temp_dir().join(filename);

        self.config_file = Some(config_file.to_string_lossy().into());

        std::fs::write(&config_file, config)?;

        Ok(self)
    }

    pub fn config_with_ipc(&mut self, config: &str) -> Result<&mut Self> {
        self.ipc_path = Some(
            std::env::temp_dir()
                .join(format!("xremap-socket-{}", fastrand::u64(..)))
                .to_string_lossy()
                .to_string(),
        );
        let ipc_config = format!(
            "
ipc:
    socket: {}
    inject: {}
",
            self.ipc_path.as_ref().unwrap(),
            self.ipc_inject
        );
        self.config(&format!("{config}\n{ipc_config}"))?;
        Ok(self)
    }

    /// Enable the IPC injection command family in the generated `ipc:` block.
    pub fn ipc_inject(&mut self, value: bool) -> &mut Self {
        self.ipc_inject = value;
        self
    }

    pub fn env_var(&mut self, name: &str, value: &str) -> &mut Self {
        self.env_vars.push((name.to_string(), value.to_string()));
        self
    }

    pub fn build(&mut self) -> anyhow::Result<XremapController> {
        XremapController::from_builder(self)
    }
}

#[derive(Debug)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
}

// Devices are managed tightly to avoid possible
// destructive events emitted to the 'host'.
pub struct XremapController {
    // Is None when xremap has been stopped.
    child: Cell<Option<Child>>,
    nocapture: bool,
    pub allow_stdio_errors: bool,
    // Input from xremap's perspective
    input_device: Option<VirtualDeviceInfo>,
    // Output from xremap's perspective
    output_device_name: String,
    output_device: Option<Device>,
    device_filter: Option<String>,
    config_file: Option<String>,
    process_name: String,
    controller_logging: bool,
    ipc_path: Option<String>,
}

impl XremapController {
    pub fn builder() -> XremapBuilder {
        XremapBuilder::new()
    }

    pub fn new() -> anyhow::Result<Self> {
        XremapController::builder().build()
    }

    fn from_builder(def: &XremapBuilder) -> anyhow::Result<Self> {
        let path = match std::env::var("CARGO_TARGET_DIR") {
            Ok(path) => PathBuf::from(path).join("debug/xremap"),
            Err(_) => PathBuf::from("target/debug/xremap"),
        };

        let mut command = Command::new(path);

        let output_device_name =
            format!("test output device {}", repeat_with(fastrand::alphanumeric).take(10).collect::<String>());

        let builder = command
            .env("RUST_LOG", &def.log_level_)
            .args(vec!["--output-device-name", &output_device_name]);

        let config_file = match &def.config_file {
            Some(config) => {
                if def.controller_logging {
                    println!("Using config: {:?}", config);
                }
                builder.arg(config);
                Some(config.to_string())
            }
            None => None,
        };

        for text in &def.free_form {
            builder.arg(text);
        }

        if !def.nocapture_ {
            // Can remove these to get stdio from xremap
            // inline with the stdio from test cases.
            // That makes it easier to debug.
            // But some tests assert on the stdio so they will fail
            // when stdio isn't buffered.
            builder.stdout(Stdio::piped()).stderr(Stdio::piped());
        }

        if def.stdin.is_some() {
            builder.stdin(Stdio::piped());
        };

        let mut input_device: Option<VirtualDeviceInfo> = None;

        if def.watch_ {
            builder.arg("--watch");
        }

        if def.watch_config_ {
            builder.arg("--watch=config");
        }

        if def.validate_config_ {
            builder.arg("--validate-config");
        }

        let device_filter = match &def.custom_input_device_ {
            InputDeviceFilter::NoFilter => {
                // When no device filter the test can't run
                // in parallel with other tests.
                None
            }
            InputDeviceFilter::RandomName => {
                // Use a unique device for xremap to grab
                // so test cases can run in parallel.
                let name = get_random_device_name();

                input_device = Some(get_virtual_device(&name)?);

                Some(name)
            }
            InputDeviceFilter::CustomFilter { filter } => Some(filter.clone()),
        };

        if let Some(device_filter) = &device_filter {
            builder.arg("--device").arg(device_filter);
        }

        if let Some(ignore_device) = &def.ignore_device_ {
            builder.arg("--ignore").arg(ignore_device);
        }

        for (name, value) in &def.env_vars {
            builder.env(name, value);
        }

        let mut child = builder.spawn()?;
        let mut stdin = child.stdin.take();

        let mut ctrl = Self {
            child: Cell::new(Some(child)),
            nocapture: def.nocapture_,
            allow_stdio_errors: def.allow_stdio_errors_,
            input_device,
            output_device_name,
            output_device: None,
            device_filter,
            config_file,
            process_name: def.process_name.clone(),
            controller_logging: def.controller_logging,
            ipc_path: def.ipc_path.clone(),
        };

        match &ctrl.input_device {
            None => {
                ctrl.log("No input device configured for xremap.");
            }
            Some(input_device) => {
                wait_for_grabbed(&input_device.path)?;

                ctrl.log("Input device grabbed by xremap");
            }
        }

        // Default is to grab the device xremap opens to avoid
        // possibly destructive events to be send to the 'host'.
        if def.open_for_fetch_ {
            ctrl.open_output_device()?;
        }

        if let Some(text) = &def.stdin {
            let mut stdin = stdin.take().unwrap();
            stdin.write_all(&text.to_string().into_bytes())?;
            drop(stdin);
        }

        Ok(ctrl)
    }

    pub fn get_input_device_name<'a>(&'a mut self) -> &'a Option<String> {
        &self.device_filter
    }

    pub fn get_config_file<'a>(&'a mut self) -> &'a str {
        &self.config_file.as_ref().unwrap()
    }

    pub fn get_ipc_path(&self) -> &str {
        self.ipc_path.as_ref().unwrap()
    }

    pub fn get_ipc_stream(&self) -> anyhow::Result<StreamController> {
        let stream = UnixStream::connect(self.get_ipc_path())?;
        StreamController::new(stream)
    }

    pub fn log(&self, str: &str) {
        if self.controller_logging {
            println!("{str}");
        }
    }

    pub fn open_input_device(&mut self, name: impl Into<String>) -> anyhow::Result<()> {
        if self.input_device.is_some() {
            bail!("Input device already opened.")
        }

        self.log("Preparing new input device for xremap, that is already running.");

        let dev_info = get_virtual_device(name)?;

        wait_for_grabbed(&dev_info.path)?;

        self.log("Input device grabbed by xremap");

        self.input_device = Some(dev_info);

        Ok(())
    }

    pub fn close_input_device(&mut self) -> anyhow::Result<()> {
        if self.input_device.is_none() {
            bail!("Input device not opened.")
        }

        self.input_device = None;
        self.log("Input device closed");

        Ok(())
    }

    pub fn open_output_device(&mut self) -> anyhow::Result<()> {
        if self.output_device.is_some() {
            bail!("Output device already opened.")
        }

        let (_, mut device) = wait_for_device(&self.output_device_name)?;

        device.grab()?;

        self.log("Output device from xremap grabbed");

        self.output_device = Some(device);

        Ok(())
    }

    pub fn forget_output_device(&mut self) -> anyhow::Result<()> {
        match &mut self.output_device {
            Some(device) => {
                device.ungrab().or_else(|err| {
                    if device_is_gone(&err) {
                        // Suppress when device is already gone.
                        Ok(())
                    } else {
                        Err(err)
                    }
                })?;
                self.output_device = None;
                Ok(())
            }
            None => {
                bail!("No output device to forget.")
            }
        }
    }

    /// Run ipc command by running xremap-cli subcommand.
    pub fn ipc_client(&self, cmds: Vec<&str>) -> anyhow::Result<String> {
        let stdio = self.ipc_client_with(cmds, None)?;
        assert_eq!(stdio.stderr, "");
        Ok(stdio.stdout)
    }

    /// Run an ipc command that is expected to fail, returning its `err` reply.
    pub fn ipc_client_failure(&self, cmds: Vec<&str>) -> anyhow::Result<String> {
        let stdio = self.ipc_client_with(cmds, None)?;
        // A failing subcommand prints the `err` reply on stdout and exits
        // non-zero; the client also reports the failure on stderr.
        assert!(stdio.stdout.starts_with("err "), "stdout should start with 'err': {:?}", stdio);
        Ok(stdio.stdout)
    }

    pub fn ipc_client_with(&self, cmds: Vec<&str>, stdin_text: Option<String>) -> anyhow::Result<Output> {
        let mut builder = XremapController::builder();

        builder.config_file = None;
        builder.free_form = cmds.into_iter().map(|cmd| cmd.into()).collect();
        builder.process_name = "ipc-client".into();
        builder.controller_logging = false;
        builder.allow_stdio_errors_ = true;
        builder.stdin = stdin_text;

        let ctrl = builder
            .env_var("XREMAP_SOCKET", self.get_ipc_path())
            .input_device(InputDeviceFilter::NoFilter)
            .not_open_for_fetch()
            .build()?;

        ctrl.wait_for_output()
    }

    pub fn emit_events(&mut self, events: &[InputEvent]) -> anyhow::Result<()> {
        let input_device = self.input_device.as_mut().expect("Input device is not opened");

        let mut probe_device = Device::open(&input_device.path)?;

        if probe_device.grab().is_ok() {
            // Emitting events here would go to the 'host'
            // because xremap has not grabbed the device.
            probe_device.ungrab()?;
            bail!("Input device not grabbed.");
        };

        Ok(input_device.device.emit(events)?)
    }

    pub fn fetch_events(&mut self) -> anyhow::Result<Vec<InputEvent>> {
        Ok(self.try_fetch_events()?.unwrap())
    }

    pub fn try_fetch_events(&mut self) -> anyhow::Result<Option<Vec<InputEvent>>> {
        try_fetch_events(self.output_device.as_mut().expect("Output device is not opened"))
    }

    pub fn fetch_until_end(&mut self) -> anyhow::Result<Vec<InputEvent>> {
        self.fetch_until(None, true)
    }

    pub fn fetch_until_key(&mut self, key: Key) -> anyhow::Result<Vec<InputEvent>> {
        self.fetch_until(Some(key), false)
    }

    pub fn fetch_until(&mut self, key: Option<Key>, allow_eof: bool) -> anyhow::Result<Vec<InputEvent>> {
        let start = Instant::now();

        let mut done = false;
        let mut result: Vec<InputEvent> = vec![];

        loop {
            if done {
                break;
            }

            if Instant::now().duration_since(start) > Duration::from_secs(1) {
                break;
            }

            let events = match self.try_fetch_events()? {
                Some(x) => x,
                None => {
                    if !allow_eof {
                        bail!("Device is gone")
                    }
                    return Ok(result);
                }
            };

            for event in events {
                if let Some(key) = key {
                    if event.event_type() == EventType::KEY && event.code() == key.0 && event.value() == 0 {
                        done = true;
                    }
                }

                result.push(event);
            }
        }

        Ok(result)
    }

    pub fn fetch(&mut self) -> anyhow::Result<Vec<InputEvent>> {
        // Sync key
        self.emit_events(&vec![key_press(Key::KEY_MOVE)])?;
        self.emit_events(&vec![key_release(Key::KEY_MOVE)])?;

        // Fetch until sync key.
        Ok(self.fetch_until_key(Key::KEY_MOVE)?)
    }

    pub fn kill_for_output(&self) -> anyhow::Result<Output> {
        self.raw_kill()?;
        self.wait_for_output()
    }

    pub fn wait_for_output(&self) -> anyhow::Result<Output> {
        if self.nocapture {
            bail!("Can't get output when configured for nocapture.");
        }

        let child = self.child.take().expect("Output is already fetched.");

        self.wait_for_output_inner(child)
    }

    /// Expects xremap to stop by itself.
    fn wait_for_output_inner(&self, mut child: Child) -> anyhow::Result<Output> {
        println!("Waiting for {} to exit", self.process_name);

        let is_stopped = until(
            || child.try_wait().is_ok_and(|val| !val.is_none()),
            Duration::from_secs(1),
            format!("Timed out waiting for {} exit", self.process_name),
        );

        if is_stopped.is_err() {
            child.kill()?;
            println!("{} killed", self.process_name);
        };

        let res = child.wait_with_output()?;

        self.log("Xremap stopped");

        let stdout = String::from_utf8(res.stdout)?;
        let stderr = String::from_utf8(res.stderr)?;

        if self.nocapture {
            // No output to print because of nocapture.
            assert_eq!("", stdout);
            assert_eq!("", stderr);
        } else {
            // To make debugging easier always print output.
            println!("{} stdout/stderr:", self.process_name);
            println!("{SEPARATOR}");
            println!("stdout:\n{stdout}");
            println!("{SEPARATOR}");
            println!("stderr:\n{stderr}");
            println!("{SEPARATOR}");
        }

        if !self.allow_stdio_errors {
            Self::check_stdio(&stdout)?;
            Self::check_stdio(&stderr)?;
        }

        match is_stopped {
            Ok(_) => Ok(Output { stdout, stderr }),
            Err(e) => Err(e),
        }
    }

    fn check_stdio(stdio: &str) -> anyhow::Result<()> {
        // Ignore an error from evdev that goes straight to stderr, open PR:https://github.com/emberian/evdev/pull/172
        let stdio = stdio.replace("Failed to ungrab device: No such device (os error 19)", "");
        let stdio = stdio.to_ascii_lowercase();
        if stdio.contains("fail")
            || stdio.contains("fatal")
            || stdio.contains("error")
            || stdio.contains("panic")
            || stdio.contains("warn")
        {
            bail!("Stdio contained an error message")
        }
        Ok(())
    }

    fn raw_kill(&self) -> anyhow::Result<()> {
        let mut child = self.child.take().expect("Output is already fetched.");

        let result = child.kill();

        self.log("Xremap killed");

        self.child.set(Some(child));

        Ok(result?)
    }

    // Kill and ignore stdio
    pub fn kill(&self) -> anyhow::Result<()> {
        if let Some(mut child) = self.child.take() {
            if child.try_wait()?.is_none() {
                child.kill()?;
                self.log("Xremap killed");
            } else {
                self.log("Xremap already stopped when attempting to kill.");
            }

            let _ = self.wait_for_output_inner(child)?;
        } else {
            self.log("Some sort of shutdown has already been requested.");
        }

        Ok(())
    }
}

// Ensures stdio is printed in case test cases fail unexpectedly.
// It also ensures xremap is stopped before the output_device
// is ungrabbed so events don't go to the 'host'.
impl Drop for XremapController {
    fn drop(&mut self) {
        self.log("XremapController dropped");
        self.child.take().map(|child| {
            match self.wait_for_output_inner(child) {
                Ok(_) => {
                    // Has already been printed.
                }
                Err(err) => {
                    self.log(&format!("While dropping xremap command: {err:?}"));
                }
            }
        });
    }
}
