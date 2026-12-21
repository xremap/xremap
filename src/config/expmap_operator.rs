use crate::config::deserialize_single_field;
use crate::config::deserializers::deserialize_duration;
use crate::config::expmap_actions::{ExpmapActions, ParseExpmapActions};
use crate::config::interruptable::Interruptable;
use crate::config::modmap_operator::{default_hold_threshold, default_tap_timeout};
use serde::{Deserialize, Deserializer};
use std::fmt::Debug;
use std::time::Duration;

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum ExpmapOperator {
    DoubleTap(ParseDoubleTap),
    Throttle(ParseThrottle),
    #[serde(deserialize_with = "deserialize_oneshot")]
    OneShot(ParseExpmapActions),
    MultiPurpose(ParseMultiPurposeKey),
    #[serde(deserialize_with = "deserialize_select")]
    Select(Vec<ExpmapOperator>),
}

pub fn deserialize_oneshot<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ParseExpmapActions, D::Error> {
    deserialize_single_field::<D, ParseExpmapActions>(deserializer, "oneshot")
}

pub fn deserialize_select<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<ExpmapOperator>, D::Error> {
    deserialize_single_field::<D, Vec<ExpmapOperator>>(deserializer, "select")
}

#[derive(Clone, Debug)]
pub struct DoubleTapDefinition {
    pub actions: ExpmapActions,
    pub timeout: Duration,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ParseDoubleTap {
    pub double: ParseExpmapActions,
    pub timeout: Option<u64>,
}

impl ParseDoubleTap {
    pub fn finish(self, bypass: bool) -> DoubleTapDefinition {
        DoubleTapDefinition {
            actions: self.double.finish(bypass),
            timeout: Duration::from_millis(self.timeout.unwrap_or(200)),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ThrottleDefinition {
    pub timeout: Duration,
    pub bypass: bool,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParseThrottle {
    pub throttle_ms: u64,
}

impl ParseThrottle {
    pub fn finish(self, bypass: bool) -> ThrottleDefinition {
        ThrottleDefinition {
            timeout: Duration::from_millis(self.throttle_ms),
            bypass,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParseMultiPurposeKey {
    #[serde(alias = "held")]
    pub hold: ParseExpmapActions,
    #[serde(alias = "alone")]
    pub tap: ParseExpmapActions,
    #[serde(
        default = "default_hold_threshold",
        alias = "hold_threshold_millis",
        alias = "held_threshold_millis",
        deserialize_with = "deserialize_duration"
    )]
    pub hold_threshold: Duration,
    #[serde(
        default = "default_tap_timeout",
        alias = "tap_timeout_millis",
        alias = "alone_timeout_millis",
        deserialize_with = "deserialize_duration"
    )]
    pub tap_timeout: Duration,
    #[serde(default)]
    pub free_hold: bool,
    #[serde(default)]
    pub interruptable: Interruptable,
}

impl ParseMultiPurposeKey {
    pub fn finish(self, bypass: bool) -> MultiPurposeKey {
        let hold_threshold = if self.hold_threshold <= self.tap_timeout {
            self.hold_threshold
        } else {
            log::warn!("hold_threshold_millis must be smaller than tap_timeout_millis.");
            log::warn!("Setting hold_threshold_millis to tap_timeout_millis: {:?}", self.tap_timeout);
            self.tap_timeout
        };

        MultiPurposeKey {
            tap: self.tap.finish(bypass),
            hold: self.hold.finish(bypass),
            hold_threshold: hold_threshold,
            tap_timeout: self.tap_timeout,
            free_hold: self.free_hold,
            interruptable: self.interruptable.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MultiPurposeKey {
    pub tap: ExpmapActions,
    pub hold: ExpmapActions,
    pub hold_threshold: Duration,
    pub tap_timeout: Duration,
    pub free_hold: bool,
    pub interruptable: Interruptable,
}
