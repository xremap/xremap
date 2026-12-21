//! Stand-in for builds without the `ipc-type` feature: `type` reports that it
//! is not compiled in instead of linking libxkbcommon. The other IPC commands
//! are unaffected.

use crate::client_mode::TypingMethod;
use crate::ipc_protocol::Combo;
use anyhow::bail;

/// This build has no `type` command (see the `ipc-type` feature).
pub const AVAILABLE: bool = false;

pub fn typist_available() -> bool {
    false
}

pub struct Typist;

impl Typist {
    pub fn new() -> Self {
        Typist
    }

    /// Unreachable: the command layer rejects `type` before calling this.
    pub fn combos(
        &mut self,
        _layout: Option<&str>,
        _variant: Option<&str>,
        _methods: &Vec<TypingMethod>,
        _text: &str,
    ) -> anyhow::Result<Vec<Combo>> {
        bail!("type support is not compiled in (build with `--features ipc-type`)".to_string())
    }
}
