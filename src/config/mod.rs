pub mod application;
pub mod deserializers;
pub mod device;
pub mod expmap;
pub mod expmap_actions;
pub mod expmap_operator;
pub mod expmap_simkey;
pub mod interruptable;
pub mod key;
pub mod key_aliases;
pub mod key_combo;
pub mod keymap;
pub mod keymap_action;
pub mod keymap_action_without_args;
pub mod modmap;
pub mod modmap_operator;
pub mod nested_remap;
pub mod simple_action;
#[cfg(test)]
pub mod tests;
pub mod validation;

use crate::config::expmap::Expmap;
use crate::config::key::parse_key;
use crate::config::key_aliases::pre_load_key_aliases;
use crate::config::keymap::{Keymap, KeymapEntry};
use crate::config::modmap::{Modmap, ParseModmap};
use crate::config::validation::validate_config_file;
use crate::event_handler::DISGUISED_EVENT_OFFSETTER;
use crate::event_handler::MODIFIER_KEYS;
use evdev::KeyCode as Key;
use serde::de::value::MapAccessDeserializer;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{error, fmt, fs};

#[derive(Debug)]
pub struct Config {
    pub experimental_map: Vec<Expmap>,
    pub modmaps: Vec<Modmap>,
    pub default_mode: String,
    pub virtual_modifiers: Vec<Key>,
    pub keypress_delay_ms: u64,
    pub throttle_ms: u64,
    pub config_watch_debounce_ms: u64,
    pub notifications: bool,
    pub keymap_table: HashMap<Key, Vec<KeymapEntry>>,
    pub enable_wheel: bool,
    pub bypass: ConfigBool,
    pub ipc: Option<IpcOptions>,
    pub emulate_key_repeat: Option<KeyRepeatOptions>,
}

impl Config {
    pub fn new(config: ParseConfig) -> Result<Config, Box<dyn error::Error>> {
        validate_config_file(&config)?;
        let bypass = ConfigBool(config.bypass.unwrap_or(false));

        Ok(Self {
            experimental_map: config.experimental_map,
            modmaps: ParseModmap::finish(config.modmap, bypass),
            keymap_table: Keymap::finish(config.keymap),
            default_mode: config.default_mode.unwrap_or_else(default_mode),
            virtual_modifiers: config.virtual_modifiers,
            keypress_delay_ms: config.keypress_delay_ms.unwrap_or(0),
            throttle_ms: config.throttle_ms.unwrap_or(0),
            config_watch_debounce_ms: config.config_watch_debounce_ms.unwrap_or(0),
            notifications: config.notifications.unwrap_or(false),
            enable_wheel: config.enable_wheel.unwrap_or(true),
            bypass,
            ipc: config.ipc.and_then(|ipc| ipc.finish()),
            emulate_key_repeat: config.emulate_key_repeat.and_then(|x| x.finish()).transpose()?,
        })
    }

    #[cfg(test)]
    pub fn new_from_str(str: &str) -> Result<Config, Box<dyn error::Error>> {
        let config = load_first_config(str, ConfigFiletype::Yaml)?;
        Config::new(config)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParseConfig {
    // Config interface
    #[serde(default)]
    pub experimental_map: Vec<Expmap>,
    #[serde(default)]
    pub modmap: Vec<ParseModmap>,
    #[serde(default)]
    pub keymap: Vec<Keymap>,
    #[serde(default)]
    pub default_mode: Option<String>,
    #[serde(default, deserialize_with = "deserialize_virtual_modifier")]
    pub virtual_modifiers: Vec<Key>,
    #[serde(default)]
    pub keypress_delay_ms: Option<u64>,
    #[serde(default)]
    pub throttle_ms: Option<u64>,
    #[serde(default)]
    pub config_watch_debounce_ms: Option<u64>,
    #[serde(default)]
    pub notifications: Option<bool>,
    #[serde(default)]
    pub bypass: Option<bool>,

    // Key aliases are parsed in a pre-step, to make sure
    // they're available when the rest of the config is parsed.
    #[allow(dead_code)]
    #[serde(default)]
    pub key_aliases: IgnoredAny,
    // Data is not used by any part of the application.
    // but can be used with Anchors and Aliases
    #[allow(dead_code)]
    #[serde(default)]
    pub shared: IgnoredAny,

    #[serde(default)]
    pub enable_wheel: Option<bool>,

    #[serde(default)]
    pub ipc: Option<ParseIpc>,

    #[serde(default)]
    pub emulate_key_repeat: Option<ParseEmulateKeyRepeat>,
}

// The delay and interval the kernel uses for its own software key repeat.
const DEFAULT_KEY_REPEAT_DELAY_MS: u64 = 250;
const DEFAULT_KEY_REPEAT_INTERVAL_MS: u64 = 33;

#[derive(Debug, PartialEq)]
pub enum ParseEmulateKeyRepeat {
    Bool(bool),
    Options(ParseEmulateKeyRepeatOptions),
}

// Not `#[serde(untagged)]`, because that hides which option is wrong.
impl<'de> Deserialize<'de> for ParseEmulateKeyRepeat {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct EmulateKeyRepeatVisitor;

        impl<'de> Visitor<'de> for EmulateKeyRepeatVisitor {
            type Value = ParseEmulateKeyRepeat;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("true, false or a map with delay_ms and interval_ms")
            }

            fn visit_bool<E>(self, value: bool) -> Result<Self::Value, E> {
                Ok(ParseEmulateKeyRepeat::Bool(value))
            }

            fn visit_map<A>(self, map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                ParseEmulateKeyRepeatOptions::deserialize(MapAccessDeserializer::new(map))
                    .map(ParseEmulateKeyRepeat::Options)
            }
        }

        deserializer.deserialize_any(EmulateKeyRepeatVisitor)
    }
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ParseEmulateKeyRepeatOptions {
    #[serde(default)]
    pub delay_ms: Option<u64>,
    #[serde(default)]
    pub interval_ms: Option<u64>,
}

/// Resolved options for emulating key repeat on devices that don't repeat keys themselves.
#[derive(Debug, Clone, PartialEq)]
pub struct KeyRepeatOptions {
    /// Time from a key is pressed until the first repeat.
    pub delay: Duration,
    /// Time between the following repeats.
    pub interval: Duration,
}

impl ParseEmulateKeyRepeat {
    pub fn finish(self) -> Option<Result<KeyRepeatOptions, Box<dyn error::Error>>> {
        let (delay_ms, interval_ms) = match self {
            // `emulate_key_repeat: false` explicitly disables it.
            ParseEmulateKeyRepeat::Bool(false) => return None,
            ParseEmulateKeyRepeat::Bool(true) => (None, None),
            ParseEmulateKeyRepeat::Options(options) => (options.delay_ms, options.interval_ms),
        };
        let delay_ms = delay_ms.unwrap_or(DEFAULT_KEY_REPEAT_DELAY_MS);
        let interval_ms = interval_ms.unwrap_or(DEFAULT_KEY_REPEAT_INTERVAL_MS);

        if delay_ms == 0 || interval_ms == 0 {
            return Some(Err("emulate_key_repeat: delay_ms and interval_ms must be greater than 0".into()));
        }

        Some(Ok(KeyRepeatOptions {
            delay: Duration::from_millis(delay_ms),
            interval: Duration::from_millis(interval_ms),
        }))
    }
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ParseIpc {
    #[serde(default)]
    pub socket: Option<SocketSpec>,
    /// Enable the key-injection command family (`key`, `keydown`, `keyup`,
    /// `sleep`). Off by default.
    #[serde(default)]
    pub inject: Option<bool>,
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(untagged)]
pub enum SocketSpec {
    Bool(bool),
    Path(PathBuf),
}

/// Resolved IPC options for the runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct IpcOptions {
    pub socket: PathBuf,
    pub inject: bool,
}

impl IpcOptions {
    /// Default socket location: $XDG_RUNTIME_DIR (per-user, 0700), with a
    /// uid-suffixed temp dir fallback.
    pub fn default_socket_path() -> PathBuf {
        if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
            if !dir.is_empty() {
                return Path::new(&dir).join("xremap.sock");
            }
        }
        let uid = nix::unistd::getuid();
        std::env::temp_dir().join(format!("xremap-{uid}.sock"))
    }
}

impl ParseIpc {
    pub fn finish(self) -> Option<IpcOptions> {
        let socket = match self.socket? {
            // `socket: false` explicitly disables the IPC server.
            SocketSpec::Bool(false) => return None,
            SocketSpec::Bool(true) => IpcOptions::default_socket_path(),
            SocketSpec::Path(path) => path,
        };
        Some(IpcOptions {
            socket,
            inject: self.inject.unwrap_or(false),
        })
    }
}

#[derive(Copy, Clone)]
pub enum ConfigFiletype {
    Yaml,
    Toml,
}

fn get_file_ext(filename: &Path) -> ConfigFiletype {
    match filename.extension() {
        Some(f) => {
            if f.to_str().unwrap_or("").to_lowercase() == "toml" {
                ConfigFiletype::Toml
            } else {
                ConfigFiletype::Yaml
            }
        }
        _ => ConfigFiletype::Yaml,
    }
}

pub fn load_configs(filenames: &[PathBuf]) -> Result<Config, Box<dyn error::Error>> {
    assert!(!filenames.is_empty(), "config is set, if not completions");

    // Assumes filenames is non-empty
    let config_contents = fs::read_to_string(&filenames[0])?;

    let mut config = load_first_config(&config_contents, get_file_ext(&filenames[0]))?;

    for filename in &filenames[1..] {
        let config_contents = fs::read_to_string(filename)?;
        let mut c: ParseConfig = match get_file_ext(filename) {
            ConfigFiletype::Yaml => yaml_serde::from_str(&config_contents)?,
            ConfigFiletype::Toml => toml::from_str(&config_contents)?,
        };

        config.modmap.extend(c.modmap);
        config.keymap.extend(c.keymap);
        config.virtual_modifiers.extend(c.virtual_modifiers);
        // Single-value options may live in any of the files. Matching the
        // list sections, where earlier rules win, the first file that sets
        // an option wins, and later files only fill options still unset:
        // put generic defaults in later files, overrides in earlier ones.
        macro_rules! fill_if_unset {
            ($($field:ident),+ $(,)?) => {
                $(if config.$field.is_none() && c.$field.is_some() {
                    config.$field = c.$field.take();
                })+
            };
        }
        fill_if_unset!(
            default_mode,
            keypress_delay_ms,
            throttle_ms,
            config_watch_debounce_ms,
            notifications,
            bypass,
            enable_wheel,
            emulate_key_repeat,
        );
        // The `ipc` section follows the same first-wins rule as the
        // single-value options, per field: a later file may fill `socket`
        // or `inject` only when no earlier file set them.
        match (&mut config.ipc, &mut c.ipc) {
            (Some(config_ipc), Some(c_ipc)) => {
                if config_ipc.socket.is_none() {
                    config_ipc.socket = c_ipc.socket.take();
                }
                if config_ipc.inject.is_none() {
                    config_ipc.inject = c_ipc.inject.take();
                }
            }
            (None, Some(_)) => config.ipc = c.ipc.take(),
            _ => {}
        }
    }

    Config::new(config)
}

pub fn load_first_config(content: &str, file_type: ConfigFiletype) -> Result<ParseConfig, Box<dyn error::Error>> {
    pre_load_key_aliases(content, file_type)?;

    let config: ParseConfig = match file_type {
        ConfigFiletype::Yaml => yaml_serde::from_str(content)?,
        ConfigFiletype::Toml => toml::from_str(content)?,
    };

    Ok(config)
}

fn default_mode() -> String {
    "default".to_string()
}

fn deserialize_keys<'de, D>(deserializer: D) -> Result<Vec<Key>, D::Error>
where
    D: Deserializer<'de>,
{
    let key_strs = Vec::<String>::deserialize(deserializer)?;
    let mut keys: Vec<Key> = vec![];
    for key_str in key_strs {
        keys.push(parse_key(&key_str).map_err(serde::de::Error::custom)?);
    }
    Ok(keys)
}

fn deserialize_virtual_modifier<'de, D>(deserializer: D) -> Result<Vec<Key>, D::Error>
where
    D: Deserializer<'de>,
{
    let key_strs = Vec::<String>::deserialize(deserializer)?;
    let mut keys: Vec<Key> = vec![];
    for key_str in key_strs {
        let key = parse_key(&key_str).map_err(serde::de::Error::custom)?;
        if MODIFIER_KEYS.contains(&key) {
            return Err(serde::de::Error::custom(format!("Can't use '{key_str}' as virtual modifier")));
        }
        if key.code() >= DISGUISED_EVENT_OFFSETTER {
            return Err(serde::de::Error::custom(format!(
                "Can't use a relative-event ({key_str}) as virtual modifier"
            )));
        }
        keys.push(key);
    }
    Ok(keys)
}

fn deserialize_single_field<'de, D, T>(deserializer: D, name: &str) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    let mut map = HashMap::<String, T>::deserialize(deserializer)?;

    if let Some(value) = map.remove(name) {
        if map.is_empty() {
            return Ok(value);
        }
    }

    Err(serde::de::Error::custom("This error is never shown in an untagged enum".to_string()))
}

/// Make overwriting boolean flags easier to get right.
#[derive(Debug, Copy, Clone)]
pub struct ConfigBool(bool);

impl ConfigBool {
    // The overwrite value is only used if it's set explicit by the user.
    // value=None indicates the user didn't set an overwrite value.
    pub fn overwrite(self, value: Option<bool>) -> bool {
        value.unwrap_or(self.0)
    }
}
