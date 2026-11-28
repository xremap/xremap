use super::device::DeviceMatcher;
use crate::config::application::ApplicationMatch;
use crate::config::deserializers::{deserialize_key, deserialize_string_or_vec};
use crate::config::modmap_operator::{ModmapOperator, ParseModmapOperator};
use crate::config::ConfigBool;
use evdev::KeyCode as Key;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Debug)]
pub struct Modmap {
    pub remap: HashMap<Key, ModmapOperator>,
    pub application: Option<ApplicationMatch>,
    pub window: Option<ApplicationMatch>,
    pub device: Option<DeviceMatcher>,
    pub mode: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParseModmap {
    #[allow(dead_code)]
    #[serde(default = "String::new")]
    pub name: String,
    pub remap: HashMap<KeyWrapper, ParseModmapOperator>,
    pub application: Option<ApplicationMatch>,
    pub window: Option<ApplicationMatch>,
    pub device: Option<DeviceMatcher>,
    #[serde(default, deserialize_with = "deserialize_string_or_vec")]
    pub mode: Option<Vec<String>>,
    pub bypass: Option<bool>,
}

impl ParseModmap {
    pub fn finish(modmaps: Vec<ParseModmap>, bypass: ConfigBool) -> Vec<Modmap> {
        modmaps
            .into_iter()
            .map(|modmap| {
                let bypass = bypass.overwrite(modmap.bypass);
                let remap = modmap
                    .remap
                    .into_iter()
                    .map(|(KeyWrapper(key), operator)| (key, operator.finish(bypass)))
                    .collect();

                Modmap {
                    remap,
                    application: modmap.application,
                    window: modmap.window,
                    device: modmap.device,
                    mode: modmap.mode,
                }
            })
            .collect()
    }
}

#[derive(Deserialize, Eq, Hash, PartialEq, Debug, Clone)]
pub struct KeyWrapper(#[serde(deserialize_with = "deserialize_key")] pub Key);
