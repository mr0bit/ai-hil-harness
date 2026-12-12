use std::collections::HashMap;

use anyhow::{anyhow, Result};
use hil_proto::ResetKind;
use serde_json::Value;

use crate::traits::{
    ObserverPlugin, ObserverPluginFactory, ProbePlugin, ProbePluginFactory, ResetPlugin,
    ResetPluginFactory,
};

/// Central registry for Reset, Probe, and Observer plugins.
#[derive(Default)]
pub struct PluginRegistry {
    resets: HashMap<String, ResetPluginFactory>,
    probes: HashMap<String, ProbePluginFactory>,
    observers: HashMap<String, ObserverPluginFactory>,
}

impl PluginRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_reset(&mut self, id: impl Into<String>, factory: ResetPluginFactory) {
        self.resets.insert(id.into(), factory);
    }

    pub fn register_probe(&mut self, id: impl Into<String>, factory: ProbePluginFactory) {
        self.probes.insert(id.into(), factory);
    }

    pub fn register_observer(&mut self, id: impl Into<String>, factory: ObserverPluginFactory) {
        self.observers.insert(id.into(), factory);
    }

    pub fn create_reset(&self, id: &str, kind: ResetKind, config: &Value) -> Result<Box<dyn ResetPlugin>> {
        let factory = self
            .resets
            .get(id)
            .ok_or_else(|| anyhow!("ResetPlugin '{}' is not registered", id))?;
        factory(kind, config)
    }

    pub fn create_probe(&self, id: &str, config: &Value) -> Result<Box<dyn ProbePlugin>> {
        let factory = self
            .probes
            .get(id)
            .ok_or_else(|| anyhow!("ProbePlugin '{}' is not registered", id))?;
        factory(config)
    }

    pub fn create_observer(&self, id: &str, config: &Value) -> Result<Box<dyn ObserverPlugin>> {
        let factory = self
            .observers
            .get(id)
            .ok_or_else(|| anyhow!("ObserverPlugin '{}' is not registered", id))?;
        factory(config)
    }

    pub fn list_resets(&self) -> Vec<&str> {
        let mut keys: Vec<&str> = self.resets.keys().map(String::as_str).collect();
        keys.sort_unstable();
        keys
    }

    pub fn list_probes(&self) -> Vec<&str> {
        let mut keys: Vec<&str> = self.probes.keys().map(String::as_str).collect();
        keys.sort_unstable();
        keys
    }

    pub fn list_observers(&self) -> Vec<&str> {
        let mut keys: Vec<&str> = self.observers.keys().map(String::as_str).collect();
        keys.sort_unstable();
        keys
    }
}
