use std::fmt;
use std::os::fd::AsRawFd;
use std::os::fd::{AsFd, BorrowedFd};
use std::path::PathBuf;

pub struct UdevDeviceWatcher {
    socket: udev::MonitorSocket,
}

impl fmt::Debug for UdevDeviceWatcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Udev").field(&self.socket.as_raw_fd()).finish()
    }
}

impl AsFd for UdevDeviceWatcher {
    fn as_fd(&self) -> BorrowedFd<'_> {
        AsFd::as_fd(&self.socket)
    }
}

impl UdevDeviceWatcher {
    pub fn new(watch: bool) -> anyhow::Result<Option<Self>> {
        if !watch {
            return Ok(None);
        }

        let socket = udev::MonitorBuilder::new()?.match_subsystem("input")?.listen()?;
        Ok(Some(Self { socket }))
    }

    pub fn initial_device_paths(&self) -> anyhow::Result<Option<Vec<PathBuf>>> {
        let mut enumerator = udev::Enumerator::new()?;
        enumerator.match_subsystem("input")?;
        enumerator.match_is_initialized()?;
        let paths = enumerator
            .scan_devices()?
            .filter_map(|device| device.devnode().map(PathBuf::from))
            .filter(|path| path.starts_with("/dev/input"))
            .collect();
        Ok(Some(paths))
    }

    pub fn read_events(&self) -> anyhow::Result<Vec<PathBuf>> {
        Ok(self
            .socket
            .iter()
            .filter(|event| matches!(event.event_type(), udev::EventType::Add | udev::EventType::Change))
            .filter_map(|event| event.devnode().map(PathBuf::from))
            .filter(|path| path.starts_with("/dev/input"))
            .collect())
    }
}
