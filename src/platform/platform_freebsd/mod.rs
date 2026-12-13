mod config_watcher;
mod device_watcher;

pub use config_watcher::ConfigWatcher;
pub use device_watcher::DeviceWatcher;

pub const ENODEV_EVDEV: i32 = 6; // Device not configured
pub const EVDEV_NOT_SUPPORTED: i32 = 19; // Operation not supported by device
pub const ENODEV_UNGRAB: i32 = 25; // Inappropriate ioctl for device

pub fn device_is_gone(err: &std::io::Error) -> bool {
    err.raw_os_error() == Some(ENODEV_EVDEV)
        || err.raw_os_error() == Some(ENODEV_UNGRAB)
        || err.raw_os_error() == Some(EVDEV_NOT_SUPPORTED)
}
