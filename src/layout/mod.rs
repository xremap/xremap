#[cfg(not(feature = "ipc-type"))]
mod default_layout;
#[cfg(feature = "ipc-type")]
mod xkbcommon;
#[cfg(feature = "ipc-type")]
mod xkbcommon_compose;

#[cfg(not(feature = "ipc-type"))]
pub use default_layout::Keymap;
#[cfg(feature = "ipc-type")]
pub use xkbcommon::Keymap;
