use crate::client::{Client, WindowInfo};
use anyhow::bail;

pub struct NullClient;

impl Client for NullClient {
    fn test_connection(&mut self) -> anyhow::Result<()> {
        bail!("NullClient can't be auto selected")
    }

    fn supported(&mut self) -> bool {
        false
    }

    fn current_window(&mut self) -> Option<String> {
        None
    }

    fn current_application(&mut self) -> Option<String> {
        None
    }

    fn window_list(&mut self) -> anyhow::Result<Vec<WindowInfo>> {
        Ok(vec![])
    }

    fn close_windows_by_app_class(&mut self, _app_class: &str) -> anyhow::Result<()> {
        Ok(())
    }
}

/// This should properly be in the test module.
/// But then wouldn't main-module be able to load it.
#[cfg(feature = "device-test")]
pub struct DeviceTestClient;

#[cfg(feature = "device-test")]
impl Client for DeviceTestClient {
    fn test_connection(&mut self) -> anyhow::Result<()> {
        println!("DeviceTestClient::test_connection() called");
        Ok(())
    }

    fn supported(&mut self) -> bool {
        println!("DeviceTestClient::supported() called");
        true
    }

    fn current_window(&mut self) -> Option<String> {
        println!("DeviceTestClient::current_window() called");
        None
    }

    fn current_application(&mut self) -> Option<String> {
        println!("DeviceTestClient::current_application() called");
        None
    }

    fn run(&mut self, command: &Vec<String>) -> anyhow::Result<bool> {
        let do_launch = std::env::var("DO_REAL_LAUNCH").unwrap_or_default();
        if do_launch == "true" {
            Ok(false)
        } else {
            println!("{:?}", command);
            Ok(true)
        }
    }

    fn window_list(&mut self) -> anyhow::Result<Vec<WindowInfo>> {
        println!("DeviceTestClient::window_list() called");
        Ok(vec![])
    }

    fn close_windows_by_app_class(&mut self, app_class: &str) -> anyhow::Result<()> {
        if app_class == "fail_with_this_app_class" {
            bail!("Failed as told: fail_with_this_app_class");
        } else {
            println!("DeviceTestClient::close_windows_by_app_class() called with: {app_class}");
            Ok(())
        }
    }
}
