#[cfg(target_os = "freebsd")]
mod platform_freebsd;
#[cfg(target_os = "linux")]
mod platform_linux;

#[cfg(target_os = "freebsd")]
pub use platform_freebsd::{ConfigWatcher, DeviceWatcher, ENODEV_EVDEV, ENODEV_UNGRAB, EVDEV_NOT_SUPPORTED};
#[cfg(target_os = "linux")]
pub use platform_linux::{ConfigWatcher, DeviceWatcher, ENODEV_EVDEV, ENODEV_UNGRAB, EVDEV_NOT_SUPPORTED};
