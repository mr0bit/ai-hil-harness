use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResetKind {
    Warm,
    Cold,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ResetMode {
    Auto,
    Warm,
    Cold,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BoardProfile {
    pub id: String,
    pub display_name: String,
    pub soc: String,
    #[serde(default)]
    pub probe: Option<PluginBinding>,
    #[serde(default)]
    pub observers: Vec<ObserverBinding>,
    #[serde(default)]
    pub reset_chain: Vec<ResetStepConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PluginBinding {
    pub plugin: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub config: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ObserverBinding {
    pub plugin: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub primary: bool,
    #[serde(default)]
    pub config: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResetStepConfig {
    pub plugin: String,
    pub kind: ResetKind,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_wait_ms")]
    pub boot_timeout_ms: u64,
    #[serde(default)]
    pub config: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResetOutcome {
    pub plugin_id: String,
    pub kind: ResetKind,
    pub applied: bool,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ObserverReport {
    pub plugin_id: String,
    pub booted: bool,
    pub matched_line: Option<String>,
    pub tail: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResetResult {
    pub board_id: String,
    pub plugin_used: String,
    pub kind: ResetKind,
    pub duration_ms: u64,
    pub observer: ObserverReport,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum TelemetryEvent {
    PluginInvoked {
        board_id: String,
        plugin_id: String,
        role: String,
    },
    ResetTriggered {
        board_id: String,
        plugin_id: String,
        kind: ResetKind,
        applied: bool,
    },
    ObserverLine {
        board_id: String,
        plugin_id: String,
        line: String,
    },
    BootConfirmed {
        board_id: String,
        plugin_id: String,
        booted: bool,
    },
}

fn default_true() -> bool {
    true
}

fn default_wait_ms() -> u64 {
    3000
}
