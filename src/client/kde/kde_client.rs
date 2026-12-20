use crate::client::kde::kwin_scripts::KwinScripts;
use crate::client::kde::plugin_script_handler::ensure_script_loaded;
use crate::client::{Client, WindowInfo};
use anyhow::{bail, Result};
use log::{debug, error, warn};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use zbus::connection::Builder;
use zbus::{block_on, interface, Connection};

pub const KWIN_SCRIPT: &str = include_str!("kwin-script.js");
pub const KWIN_SCRIPT_PLUGIN_NAME: &str = "xremap";

pub struct KdeClient {
    active_window: Arc<Mutex<ActiveWindow>>,
    oneoff_scripts: KwinScripts,
    log_window_changes: bool,
    _server: Option<Connection>,
}

impl KdeClient {
    pub fn new(log_window_changes: bool) -> KdeClient {
        KdeClient {
            active_window: Arc::new(Mutex::new(ActiveWindow::default())),
            oneoff_scripts: KwinScripts::default(),
            log_window_changes,
            _server: None,
        }
    }

    fn connect(&mut self) -> Result<()> {
        self._server = Some(block_on(
            Builder::session()
                .name("com.k0kubun.Xremap")
                .serve_at(
                    "/com/k0kubun/Xremap",
                    DbusServerInterface {
                        active_window: Arc::clone(&self.active_window),
                        log_window_changes: self.log_window_changes,
                    },
                )
                .build(),
        )?);

        // Is only loaded if not already running.
        ensure_script_loaded()?;

        // The script sends a message right away, so it's started after the server.
        if let Err(err) = self.oneoff_scripts.send_active_window_script_once() {
            // To avoid the risk of breaking change, the error is just printed.
            error!("{err:?}")
        }

        // Busy wait 100ms, so the first use returns a valid value.
        // Testing shows it takes around 10ms to get a response.
        // Notes on correctness:
        //  The lock is just created, so this thread cannot hold the lock already.
        //  `try_lock` doesn't block if the lock is wrongfully held indefinitely by
        //  the other thread, so we are guaranteed to timeout as expected.
        for i in 0..10 {
            if let Ok(aw) = self.active_window.try_lock() {
                if !aw.title.is_empty() {
                    debug!("Connected to KDE within: {}ms", i * 10);
                    return Ok(());
                }
            }

            thread::sleep(Duration::from_millis(10));
        }

        debug!("Connection to KDE was not established within 100ms");

        Ok(())
    }
}

impl Client for KdeClient {
    fn test_connection(&mut self) -> anyhow::Result<()> {
        self.connect()
    }

    fn supported(&mut self) -> bool {
        let conn_res = self.connect();
        if let Err(err) = &conn_res {
            warn!("Could not connect to kwin-script. Error: {err:?}");
        }
        conn_res.is_ok()
    }

    fn current_window(&mut self) -> Option<String> {
        let aw = self.active_window.lock().ok()?;
        Some(aw.title.clone())
    }

    fn current_application(&mut self) -> Option<String> {
        let aw = self.active_window.lock().ok()?;
        Some(aw.res_class.clone())
    }

    fn window_list(&mut self) -> Result<Vec<WindowInfo>> {
        bail!("window_list not implemented for KDE")
    }

    fn close_windows_by_app_class(&mut self, app_class: &str) -> Result<()> {
        self.oneoff_scripts.close_windows_by_app_class(app_class)
    }
}

#[derive(Default)]
struct ActiveWindow {
    res_class: String,
    title: String,
}

struct DbusServerInterface {
    active_window: Arc<Mutex<ActiveWindow>>,
    log_window_changes: bool,
}

#[interface(name = "com.k0kubun.Xremap")]
impl DbusServerInterface {
    /// Old KWin scripts are only reloaded after relogin, which means they remain active
    /// when updating the xremap binary. To avoid errors due to change of API. This
    /// method can change name so only the old script calls this method.
    /// There're two places the method call (NotifyActiveWindow) must be changed.
    fn notify_active_window(&self, title: String, res_class: String, _res_name: String) {
        println!("Restart or relogin is needed to finish update and make KDE integration work fully.");
        self.notify_active_window2(title, res_class)
    }

    fn notify_active_window2(&self, title: String, res_class: String) {
        // Print when log_window_changes is enabled to help identify application resource classes.
        if self.log_window_changes {
            println!("active window: caption: '{title}', class: '{res_class}'");
        }
        let mut aw = self.active_window.lock().unwrap();
        aw.title = title;
        aw.res_class = res_class;
    }
}
