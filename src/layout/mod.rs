#[cfg(feature = "ipc-type")]
mod xkbcommon;
#[cfg(feature = "ipc-type")]
mod xkbcommon_compose;

#[cfg(feature = "ipc-type")]
pub use xkbcommon::Keymap;
