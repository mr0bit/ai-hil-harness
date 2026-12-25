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

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct UartConfig {
    pub port: String,
    pub label: String,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default = "default_uart_baud_rate")]
    pub baud_rate: u32,
    #[serde(default)]
    pub auto_attach: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct InterfaceOverrides {
    #[serde(default)]
    pub reset_port: Option<String>,
    #[serde(default)]
    pub uarts: Option<Vec<UartConfig>>,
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
    #[serde(default)]
    pub uarts: Vec<UartConfig>,
    #[serde(default)]
    pub logic: Option<LogicConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LogicConfig {
    #[serde(default = "default_logic_backend")]
    pub backend: String,
    #[serde(default = "default_logic_grpc_url")]
    pub grpc_url: String,
    #[serde(default = "default_logic_mcp_url")]
    pub mcp_url: String,
    #[serde(default = "default_logic_sample_rate_hz")]
    pub sample_rate_hz: u64,
    #[serde(default = "default_logic_duration_s")]
    pub duration_s: f64,
    #[serde(default)]
    pub channels: Vec<LogicChannelConfig>,
    #[serde(default)]
    pub i2c: Option<LogicI2cConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LogicChannelConfig {
    pub channel: u8,
    pub label: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub role: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LogicI2cConfig {
    #[serde(default)]
    pub scl_channel: u8,
    #[serde(default = "default_one")]
    pub sda_channel: u8,
    #[serde(default = "default_i2c_address_display")]
    pub address_display: String,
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

fn default_logic_backend() -> String {
    "auto".to_string()
}

fn default_logic_grpc_url() -> String {
    "http://127.0.0.1:10430".to_string()
}

fn default_logic_mcp_url() -> String {
    "http://127.0.0.1:10530".to_string()
}

fn default_logic_sample_rate_hz() -> u64 {
    12_000_000
}

fn default_logic_duration_s() -> f64 {
    2.0
}

fn default_one() -> u8 {
    1
}

fn default_i2c_address_display() -> String {
    "7-bit".to_string()
}

fn default_uart_baud_rate() -> u32 {
    115_200
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uart_config_applies_serde_defaults() {
        let json = r#"{"port":"COM14","label":"Main UART0"}"#;
        let cfg: UartConfig = serde_json::from_str(json).unwrap();
        assert_eq!(cfg.port, "COM14");
        assert_eq!(cfg.label, "Main UART0");
        assert_eq!(cfg.role, None);
        assert_eq!(cfg.baud_rate, 115_200);
        assert!(!cfg.auto_attach);
    }

    #[test]
    fn board_profile_defaults_uarts_to_empty() {
        let json = r#"{"id":"test","display_name":"Test","soc":"AM62X"}"#;
        let profile: BoardProfile = serde_json::from_str(json).unwrap();
        assert!(profile.uarts.is_empty());
    }

    #[test]
    fn interface_overrides_roundtrip_json() {
        let json = r#"{
            "reset_port": "COM8",
            "uarts": [
                { "port": "COM14", "label": "Main UART0", "role": "main" },
                { "port": "COM15", "label": "WKUP UART0", "role": "wkup", "baud_rate": 921600, "auto_attach": true }
            ]
        }"#;
        let ov: InterfaceOverrides = serde_json::from_str(json).unwrap();
        assert_eq!(ov.reset_port.as_deref(), Some("COM8"));
        let uarts = ov.uarts.as_ref().unwrap();
        assert_eq!(uarts.len(), 2);
        assert_eq!(uarts[0].baud_rate, 115_200);
        assert!(!uarts[0].auto_attach);
        assert_eq!(uarts[1].baud_rate, 921_600);
        assert!(uarts[1].auto_attach);
        let serialized = serde_json::to_string(&ov).unwrap();
        let reparsed: InterfaceOverrides = serde_json::from_str(&serialized).unwrap();
        assert_eq!(ov, reparsed);
    }
}
