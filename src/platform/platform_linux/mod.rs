mod config_watcher;
#[cfg(not(feature = "udev"))]
mod inotify_device_watcher;
#[cfg(feature = "udev")]
mod udev_device_watcher;

pub use config_watcher::ConfigWatcher;
#[cfg(not(feature = "udev"))]
pub use inotify_device_watcher::InotifyDeviceWatcher as DeviceWatcher;
#[cfg(feature = "udev")]
pub use udev_device_watcher::UdevDeviceWatcher as DeviceWatcher;

// FreeBSD has different values for these
pub const ENODEV_EVDEV: i32 = nix::libc::ENODEV;
pub const ENODEV_UNGRAB: i32 = nix::libc::ENODEV;

pub fn device_is_gone(err: &std::io::Error) -> bool {
    err.raw_os_error() == Some(nix::libc::ENODEV)
}
