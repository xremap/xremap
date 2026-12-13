mod config_watcher;
mod device_watcher;

pub use config_watcher::ConfigWatcher;
pub use device_watcher::DeviceWatcher;

pub const ENODEV_EVDEV: i32 = 6; // Device not configured
pub const ENODEV_UNGRAB: i32 = 25; // Inappropriate ioctl for device
