// Fine-grained public exports
pub use crate::event::KeyValue;
pub use crate::main_impl::xremap_cli;
pub use crate::plugin::{NoopPlugin, Plugin};
pub use anyhow::Result;
pub use evdev::KeyCode;

// Exports used by integration/e2e test cases.
pub mod private {
    pub use crate::device::{select_input_devices, SEPARATOR};
    pub use crate::platform::device_is_gone;
    pub use crate::typist::typist_available;
    pub use crate::util::{until, until_result};
}

// Modules

#[cfg(test)]
mod tests;

mod action;
mod action_dispatcher;
mod bridge;
mod client;
mod client_mode;
mod clipboard;
mod command_runner;
mod config;
mod device;
mod emit_handler;
mod event;
mod event_handler;
mod ipc_protocol;
mod ipc_server;
mod ipc_state;
mod key_repeater;
mod main_controller;
mod main_impl;
mod operator_cancel;
mod operator_double_tap;
mod operator_handler;
mod operator_multi_purpose;
mod operator_oneshot;
mod operator_sim;
mod operator_throttle;
mod operators;
mod platform;
mod plugin;
mod throttle_emit;
mod timeout_manager;
#[cfg(feature = "ipc-type")]
mod typist;
#[cfg(not(feature = "ipc-type"))]
#[path = "typist_unavailable.rs"]
mod typist;
mod util;
#[cfg(feature = "ipc-type")]
mod xkbcommon;
#[cfg(feature = "ipc-type")]
mod xkbcommon_compose;
