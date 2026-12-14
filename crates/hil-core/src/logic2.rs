use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use hil_proto::{BoardProfile, LogicChannelConfig, LogicConfig};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Mutex;

pub const DEFAULT_LOGIC_GRPC_URL: &str = "http://127.0.0.1:10430";
pub const DEFAULT_LOGIC_MCP_URL: &str = "http://127.0.0.1:10530";
pub const DEFAULT_SAMPLE_RATE_HZ: u64 = 12_000_000;
pub const DEFAULT_DURATION_S: f64 = 2.0;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Logic2Backend {
    Auto,
    Grpc,
    Mcp,
}

impl Logic2Backend {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "grpc" => Self::Grpc,
            "mcp" => Self::Mcp,
            _ => Self::Auto,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Grpc => "grpc",
            Self::Mcp => "mcp",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LogicCaptureMode {
    Timed,
    Manual,
    DigitalTrigger,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DigitalTriggerEdge {
    Rising,
    Falling,
}

impl DigitalTriggerEdge {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Rising => "rising",
            Self::Falling => "falling",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DigitalTransition {
    pub time_s: f64,
    pub value: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct DigitalChannelTrace {
    pub channel: u8,
    pub label: String,
    pub transitions: Vec<DigitalTransition>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct I2cTransaction {
    pub timestamp_s: f64,
    #[serde(default)]
    pub duration_s: Option<f64>,
    pub address: String,
    pub direction: String,
    pub data_hex: Vec<String>,
    pub ack: bool,
    #[serde(default)]
    pub raw_type: String,
    #[serde(default)]
    pub packet_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResolvedLogicDefaults {
    pub backend: String,
    pub grpc_url: String,
    pub mcp_url: String,
    pub sample_rate_hz: u64,
    pub duration_s: f64,
    pub channels: Vec<LogicChannelConfig>,
    pub scl_channel: u8,
    pub sda_channel: u8,
}

pub fn resolve_logic_grpc_url(cli_override: Option<&str>, profile: &BoardProfile) -> String {
    if let Some(u) = cli_override.map(str::trim).filter(|s| !s.is_empty()) {
        if u.contains(":10430") || u.starts_with("grpc://") {
            return u.replacen("grpc://", "http://", 1);
        }
    }
    if let Ok(u) = std::env::var("AI_HIL_LOGIC_GRPC_URL") {
        let trimmed = u.trim();
        if !trimmed.is_empty() {
            return trimmed.replacen("grpc://", "http://", 1);
        }
    }
    if let Ok(u) = std::env::var("SALEAE_GRPC_URL") {
        let trimmed = u.trim();
        if !trimmed.is_empty() {
            return trimmed.replacen("grpc://", "http://", 1);
        }
    }
    if let Some(cfg) = &profile.logic {
        let trimmed = cfg.grpc_url.trim();
        if !trimmed.is_empty() {
            return trimmed.replacen("grpc://", "http://", 1);
        }
    }
    DEFAULT_LOGIC_GRPC_URL.to_string()
}

pub fn resolve_logic_mcp_url(cli_override: Option<&str>, profile: &BoardProfile) -> String {
    if let Some(u) = cli_override.map(str::trim).filter(|s| !s.is_empty()) {
        return u.to_string();
    }
    if let Ok(u) = std::env::var("AI_HIL_LOGIC_MCP_URL") {
        let trimmed = u.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Ok(u) = std::env::var("SALEAE_MCP_URL") {
        let trimmed = u.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Some(cfg) = &profile.logic {
        let trimmed = cfg.mcp_url.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    DEFAULT_LOGIC_MCP_URL.to_string()
}

pub fn resolve_logic_defaults(cli_override: Option<&str>, profile: &BoardProfile) -> ResolvedLogicDefaults {
    let grpc_url = resolve_logic_grpc_url(cli_override, profile);
    let mcp_url = resolve_logic_mcp_url(cli_override, profile);
    let cfg: Option<&LogicConfig> = profile.logic.as_ref();
    let backend = if let Some(u) = cli_override.map(str::trim).filter(|s| !s.is_empty()) {
        if u.contains(":10430") || u.starts_with("grpc://") {
            "grpc".to_string()
        } else {
            "mcp".to_string()
        }
    } else {
        cfg.map(|c| c.backend.clone()).unwrap_or_else(|| "auto".to_string())
    };
    let sample_rate_hz = cfg.map(|c| c.sample_rate_hz).unwrap_or(DEFAULT_SAMPLE_RATE_HZ);
    let duration_s = cfg.map(|c| c.duration_s).unwrap_or(DEFAULT_DURATION_S);
    let channels = cfg
        .filter(|c| !c.channels.is_empty())
        .map(|c| c.channels.clone())
        .unwrap_or_else(|| {
            vec![
                LogicChannelConfig {
                    channel: 0,
                    label: "MCU_I2C0_SCL".to_string(),
                    enabled: true,
                    role: Some("i2c_scl".to_string()),
                },
                LogicChannelConfig {
                    channel: 1,
                    label: "MCU_I2C0_SDA".to_string(),
                    enabled: true,
                    role: Some("i2c_sda".to_string()),
                },
                LogicChannelConfig {
                    channel: 2,
                    label: "GPIO_LED".to_string(),
                    enabled: true,
                    role: None,
                },
                LogicChannelConfig {
                    channel: 3,
                    label: "RESETz".to_string(),
                    enabled: true,
                    role: None,
                },
                LogicChannelConfig {
                    channel: 4,
                    label: "CH4".to_string(),
                    enabled: false,
                    role: None,
                },
                LogicChannelConfig {
                    channel: 5,
                    label: "CH5".to_string(),
                    enabled: false,
                    role: None,
                },
                LogicChannelConfig {
                    channel: 6,
                    label: "CH6".to_string(),
                    enabled: false,
                    role: None,
                },
                LogicChannelConfig {
                    channel: 7,
                    label: "CH7".to_string(),
                    enabled: false,
                    role: None,
                },
            ]
        });
    let scl_channel = cfg
        .and_then(|c| c.i2c.as_ref())
        .map(|i| i.scl_channel)
        .unwrap_or(0);
    let sda_channel = cfg
        .and_then(|c| c.i2c.as_ref())
        .map(|i| i.sda_channel)
        .unwrap_or(1);

    ResolvedLogicDefaults {
        backend,
        grpc_url,
        mcp_url,
        sample_rate_hz,
        duration_s,
        channels,
        scl_channel,
        sda_channel,
    }
}

/// Unified Logic 2 client supporting both gRPC Automation API (127.0.0.1:10430)
/// and Streamable HTTP MCP (127.0.0.1:10530) with automatic backend detection.
pub struct Logic2Client {
    preferred_backend: Logic2Backend,
    grpc: crate::logic2_grpc::Logic2GrpcClient,
    mcp: Logic2McpClient,
    detected: Mutex<Option<Logic2Backend>>,
}

impl Logic2Client {
    pub fn from_profile(cli_override: Option<&str>, profile: &BoardProfile) -> Self {
        let defaults = resolve_logic_defaults(cli_override, profile);
        let preferred_backend = Logic2Backend::parse(&defaults.backend);
        Self {
            preferred_backend,
            grpc: crate::logic2_grpc::Logic2GrpcClient::new(defaults.grpc_url),
            mcp: Logic2McpClient::new(defaults.mcp_url),
            detected: Mutex::new(None),
        }
    }

    pub fn new_grpc(url: impl Into<String>) -> Self {
        Self {
            preferred_backend: Logic2Backend::Grpc,
            grpc: crate::logic2_grpc::Logic2GrpcClient::new(url),
            mcp: Logic2McpClient::new(DEFAULT_LOGIC_MCP_URL),
            detected: Mutex::new(Some(Logic2Backend::Grpc)),
        }
    }

    pub fn new_mcp(url: impl Into<String>) -> Self {
        Self {
            preferred_backend: Logic2Backend::Mcp,
            grpc: crate::logic2_grpc::Logic2GrpcClient::new(DEFAULT_LOGIC_GRPC_URL),
            mcp: Logic2McpClient::new(url),
            detected: Mutex::new(Some(Logic2Backend::Mcp)),
        }
    }

    pub fn url(&self) -> &str {
        match self.preferred_backend {
            Logic2Backend::Mcp => self.mcp.url(),
            Logic2Backend::Grpc | Logic2Backend::Auto => self.grpc.url(),
        }
    }

    pub async fn active_backend(&self) -> Logic2Backend {
        match self.preferred_backend {
            Logic2Backend::Grpc => Logic2Backend::Grpc,
            Logic2Backend::Mcp => Logic2Backend::Mcp,
            Logic2Backend::Auto => {
                if let Some(cached) = *self.detected.lock().await {
                    return cached;
                }
                if self.grpc.get_app_info().await.is_ok() {
                    *self.detected.lock().await = Some(Logic2Backend::Grpc);
                    return Logic2Backend::Grpc;
                }
                if self.mcp.get_devices().await.is_ok() {
                    *self.detected.lock().await = Some(Logic2Backend::Mcp);
                    return Logic2Backend::Mcp;
                }
                Logic2Backend::Grpc
            }
        }
    }

    pub async fn active_url(&self) -> &str {
        match self.active_backend().await {
            Logic2Backend::Mcp => self.mcp.url(),
            Logic2Backend::Grpc | Logic2Backend::Auto => self.grpc.url(),
        }
    }

    pub async fn status_probe(&self) -> Result<(Logic2Backend, String, Option<Value>, Value)> {
        match self.preferred_backend {
            Logic2Backend::Grpc => {
                let app = self.grpc.get_app_info().await?;
                let devs = self.grpc.get_devices(true).await?;
                Ok((Logic2Backend::Grpc, self.grpc.url().to_string(), Some(app), devs))
            }
            Logic2Backend::Mcp => {
                let devs = self.mcp.get_devices().await?;
                Ok((Logic2Backend::Mcp, self.mcp.url().to_string(), None, devs))
            }
            Logic2Backend::Auto => {
                if let Ok(app) = self.grpc.get_app_info().await {
                    *self.detected.lock().await = Some(Logic2Backend::Grpc);
                    let devs = self.grpc.get_devices(true).await?;
                    return Ok((Logic2Backend::Grpc, self.grpc.url().to_string(), Some(app), devs));
                }
                if let Ok(devs) = self.mcp.get_devices().await {
                    *self.detected.lock().await = Some(Logic2Backend::Mcp);
                    return Ok((Logic2Backend::Mcp, self.mcp.url().to_string(), None, devs));
                }
                *self.detected.lock().await = None;
                let err = self.grpc.get_app_info().await.unwrap_err();
                Err(anyhow::anyhow!(
                    "Logic 2 unreachable on gRPC ({}) and MCP ({}): {}",
                    self.grpc.url(),
                    self.mcp.url(),
                    err
                ))
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn start_capture(
        &self,
        mode: LogicCaptureMode,
        sample_rate_hz: u64,
        duration_s: Option<f64>,
        digital_channels: &[u8],
        trigger_channel: Option<u8>,
        trigger_edge: Option<DigitalTriggerEdge>,
        device_id: Option<&str>,
    ) -> Result<Value> {
        match self.active_backend().await {
            Logic2Backend::Mcp => {
                self.mcp
                    .start_capture(
                        mode,
                        sample_rate_hz,
                        duration_s,
                        digital_channels,
                        trigger_channel,
                        trigger_edge,
                        device_id,
                    )
                    .await
            }
            Logic2Backend::Grpc | Logic2Backend::Auto => {
                self.grpc
                    .start_capture(
                        mode,
                        sample_rate_hz,
                        duration_s,
                        digital_channels,
                        trigger_channel,
                        trigger_edge,
                        device_id,
                    )
                    .await
            }
        }
    }

    pub async fn stop_capture(&self, capture_id: &str) -> Result<Value> {
        match self.active_backend().await {
            Logic2Backend::Mcp => self.mcp.stop_capture(capture_id).await,
            Logic2Backend::Grpc | Logic2Backend::Auto => self.grpc.stop_capture(capture_id).await,
        }
    }

    pub async fn wait_capture(&self, capture_id: &str, timeout_s: Option<f64>) -> Result<Value> {
        match self.active_backend().await {
            Logic2Backend::Mcp => self.mcp.wait_capture(capture_id, timeout_s).await,
            Logic2Backend::Grpc | Logic2Backend::Auto => self.grpc.wait_capture(capture_id).await,
        }
    }

    pub async fn close_capture(&self, capture_id: &str) -> Result<Value> {
        match self.active_backend().await {
            Logic2Backend::Mcp => self.mcp.close_capture(capture_id).await,
            Logic2Backend::Grpc | Logic2Backend::Auto => self.grpc.close_capture(capture_id).await,
        }
    }

    pub async fn add_analyzer(
        &self,
        capture_id: &str,
        name: &str,
        label: Option<&str>,
        settings: Value,
    ) -> Result<Value> {
        match self.active_backend().await {
            Logic2Backend::Mcp => self.mcp.add_analyzer(capture_id, name, label, settings).await,
            Logic2Backend::Grpc | Logic2Backend::Auto => {
                self.grpc.add_analyzer(capture_id, name, label, settings).await
            }
        }
    }

    pub async fn remove_analyzer(&self, capture_id: &str, analyzer_id: &str) -> Result<Value> {
        match self.active_backend().await {
            Logic2Backend::Mcp => self.mcp.remove_analyzer(capture_id, analyzer_id).await,
            Logic2Backend::Grpc | Logic2Backend::Auto => {
                self.grpc.remove_analyzer(capture_id, analyzer_id).await
            }
        }
    }

    pub async fn export_data_table_csv(
        &self,
        capture_id: &str,
        filepath: &str,
        analyzer_ids: &[String],
    ) -> Result<Value> {
        match self.active_backend().await {
            Logic2Backend::Mcp => {
                self.mcp
                    .export_data_table_csv(capture_id, filepath, analyzer_ids)
                    .await
            }
            Logic2Backend::Grpc | Logic2Backend::Auto => {
                self.grpc
                    .export_data_table_csv(capture_id, filepath, analyzer_ids)
                    .await
            }
        }
    }

    pub async fn export_raw_data_csv(
        &self,
        capture_id: &str,
        directory: &str,
        digital_channels: &[u8],
    ) -> Result<Value> {
        match self.active_backend().await {
            Logic2Backend::Mcp => {
                self.mcp
                    .export_raw_data_csv(capture_id, directory, digital_channels)
                    .await
            }
            Logic2Backend::Grpc | Logic2Backend::Auto => {
                self.grpc
                    .export_raw_data_csv(capture_id, directory, digital_channels)
                    .await
            }
        }
    }
}

#[derive(Clone, Debug)]
struct ParsedHttpUrl {
    host: String,
    port: u16,
    path: String,
}

fn parse_http_url(raw: &str) -> Result<ParsedHttpUrl> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("http://")
        .ok_or_else(|| anyhow::anyhow!("Only http:// URLs are supported for Logic 2 MCP (got {})", raw))?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = if let Some(colon) = authority.rfind(':') {
        let h = &authority[..colon];
        let p: u16 = authority[colon + 1..]
            .parse()
            .with_context(|| format!("Invalid port in URL {}", raw))?;
        (h.to_string(), p)
    } else {
        (authority.to_string(), 80)
    };
    if host.is_empty() {
        anyhow::bail!("Empty host in URL {}", raw);
    }
    Ok(ParsedHttpUrl {
        host,
        port,
        path: if path.is_empty() { "/".to_string() } else { path.to_string() },
    })
}

pub struct Logic2McpClient {
    url: String,
    session_id: Mutex<Option<String>>,
    initialized: Mutex<bool>,
    resolved_path: Mutex<Option<String>>,
    next_id: AtomicU64,
    timeout: Duration,
}

impl Logic2McpClient {
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            session_id: Mutex::new(None),
            initialized: Mutex::new(false),
            resolved_path: Mutex::new(None),
            next_id: AtomicU64::new(1),
            timeout: Duration::from_secs(15),
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub async fn initialize(&self) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {
                    "name": "ai-hil-harness",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        });

        let resp = self.post_jsonrpc(&req, Some(id)).await?;
        // Send notifications/initialized (best-effort)
        let notif = json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        let _ = self.post_jsonrpc(&notif, None).await;

        let mut init_guard = self.initialized.lock().await;
        *init_guard = true;
        Ok(resp)
    }

    async fn ensure_initialized(&self) -> Result<()> {
        let already = *self.initialized.lock().await;
        if !already {
            self.initialize().await?;
        }
        Ok(())
    }

    pub async fn list_tools(&self) -> Result<Value> {
        self.ensure_initialized().await?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/list",
            "params": {}
        });
        let resp = self.post_jsonrpc(&req, Some(id)).await?;
        extract_jsonrpc_result(resp)
    }

    pub async fn call_tool(&self, name: &str, arguments: Value) -> Result<Value> {
        self.ensure_initialized().await?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": {
                "name": name,
                "arguments": arguments
            }
        });
        let resp = match self.post_jsonrpc(&req, Some(id)).await {
            Ok(r) => r,
            Err(e) => {
                // Reset initialized state if transport/session failed so next call can re-init
                let mut init_guard = self.initialized.lock().await;
                *init_guard = false;
                return Err(e);
            }
        };
        let result = extract_jsonrpc_result(resp)?;
        parse_mcp_tool_result(result)
    }

    pub async fn get_devices(&self) -> Result<Value> {
        self.call_tool("get_devices", json!({})).await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn start_capture(
        &self,
        mode: LogicCaptureMode,
        sample_rate_hz: u64,
        duration_s: Option<f64>,
        digital_channels: &[u8],
        trigger_channel: Option<u8>,
        trigger_edge: Option<DigitalTriggerEdge>,
        device_id: Option<&str>,
    ) -> Result<Value> {
        let mut args = json!({
            "digital_sample_rate": sample_rate_hz,
            "digital_channels": digital_channels,
        });
        if let Some(dev) = device_id {
            args["device_id"] = json!(dev);
        }
        match mode {
            LogicCaptureMode::Timed => {
                args["capture_mode"] = json!("timed");
                args["duration_seconds"] = json!(duration_s.unwrap_or(DEFAULT_DURATION_S));
            }
            LogicCaptureMode::Manual => {
                args["capture_mode"] = json!("manual");
            }
            LogicCaptureMode::DigitalTrigger => {
                args["capture_mode"] = json!("digital_trigger");
                args["trigger_channel"] = json!(trigger_channel.unwrap_or(0));
                args["trigger_type"] = json!(trigger_edge.unwrap_or(DigitalTriggerEdge::Rising).as_str());
                args["after_trigger_seconds"] = json!(duration_s.unwrap_or(DEFAULT_DURATION_S));
            }
        }
        self.call_tool("start_capture", args).await
    }

    pub async fn stop_capture(&self, capture_id: &str) -> Result<Value> {
        self.call_tool("stop_capture", json!({ "capture_id": capture_id }))
            .await
    }

    pub async fn wait_capture(&self, capture_id: &str, timeout_s: Option<f64>) -> Result<Value> {
        let mut args = json!({ "capture_id": capture_id });
        if let Some(t) = timeout_s {
            args["timeout_seconds"] = json!(t);
        }
        self.call_tool("wait_capture", args).await
    }

    pub async fn close_capture(&self, capture_id: &str) -> Result<Value> {
        self.call_tool("close_capture", json!({ "capture_id": capture_id }))
            .await
    }

    pub async fn add_analyzer(
        &self,
        capture_id: &str,
        name: &str,
        label: Option<&str>,
        settings: Value,
    ) -> Result<Value> {
        let mut args = json!({
            "capture_id": capture_id,
            "name": name,
            "settings": settings,
        });
        if let Some(lbl) = label {
            args["label"] = json!(lbl);
        }
        self.call_tool("add_analyzer", args).await
    }

    pub async fn remove_analyzer(&self, capture_id: &str, analyzer_id: &str) -> Result<Value> {
        self.call_tool(
            "remove_analyzer",
            json!({
                "capture_id": capture_id,
                "analyzer_id": analyzer_id,
            }),
        )
        .await
    }

    pub async fn export_data_table_csv(
        &self,
        capture_id: &str,
        filepath: &str,
        analyzer_ids: &[String],
    ) -> Result<Value> {
        self.call_tool(
            "export_data_table_csv",
            json!({
                "capture_id": capture_id,
                "filepath": filepath,
                "analyzer_ids": analyzer_ids,
            }),
        )
        .await
    }

    pub async fn export_raw_data_csv(
        &self,
        capture_id: &str,
        directory: &str,
        digital_channels: &[u8],
    ) -> Result<Value> {
        self.call_tool(
            "export_raw_data_csv",
            json!({
                "capture_id": capture_id,
                "directory": directory,
                "digital_channels": digital_channels,
            }),
        )
        .await
    }

    pub async fn export_raw_data_binary(
        &self,
        capture_id: &str,
        directory: &str,
        digital_channels: &[u8],
    ) -> Result<Value> {
        self.call_tool(
            "export_raw_data_binary",
            json!({
                "capture_id": capture_id,
                "directory": directory,
                "digital_channels": digital_channels,
            }),
        )
        .await
    }

    async fn post_jsonrpc(&self, payload: &Value, expected_id: Option<u64>) -> Result<Value> {
        let parsed = parse_http_url(&self.url)?;
        let candidate_paths: Vec<String> = {
            let cached = self.resolved_path.lock().await.clone();
            if let Some(p) = cached {
                vec![p]
            } else if parsed.path == "/" {
                vec!["/mcp".to_string(), "/".to_string()]
            } else {
                vec![parsed.path.clone()]
            }
        };

        let mut last_err = None;
        for path in candidate_paths {
            match self.post_once(&parsed.host, parsed.port, &path, payload, expected_id).await {
                Ok(HttpRpcOutcome::Ok(val)) => {
                    let mut cached = self.resolved_path.lock().await;
                    *cached = Some(path);
                    return Ok(val);
                }
                Ok(HttpRpcOutcome::NotFound) => {
                    last_err = Some(anyhow::anyhow!("HTTP 404 at http://{}:{}{}", parsed.host, parsed.port, path));
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
        Err(last_err.unwrap_or_else(|| anyhow::anyhow!("Failed to reach Logic 2 MCP at {}", self.url)))
    }

    async fn post_once(
        &self,
        host: &str,
        port: u16,
        path: &str,
        payload: &Value,
        expected_id: Option<u64>,
    ) -> Result<HttpRpcOutcome> {
        let body_str = serde_json::to_string(payload)?;
        let session = self.session_id.lock().await.clone();

        let mut req_head = format!(
            "POST {} HTTP/1.1\r\nHost: {}:{}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n",
            path,
            host,
            port,
            body_str.len()
        );
        if let Some(sid) = &session {
            req_head.push_str(&format!("Mcp-Session-Id: {}\r\n", sid));
        }
        req_head.push_str("\r\n");

        let addr = format!("{}:{}", host, port);
        let mut stream = tokio::time::timeout(self.timeout, TcpStream::connect(&addr))
            .await
            .with_context(|| format!("Timed out connecting to Logic 2 MCP at {}", addr))?
            .with_context(|| format!("Failed to connect to Logic 2 MCP at {}", addr))?;

        tokio::time::timeout(self.timeout, async {
            stream.write_all(req_head.as_bytes()).await?;
            stream.write_all(body_str.as_bytes()).await?;
            stream.flush().await?;
            Ok::<_, anyhow::Error>(())
        })
        .await
        .with_context(|| format!("Timed out writing to Logic 2 MCP at {}", addr))??;

        let mut raw_resp = Vec::new();
        tokio::time::timeout(self.timeout, stream.read_to_end(&mut raw_resp))
            .await
            .with_context(|| format!("Timed out reading response from Logic 2 MCP at {}", addr))??;

        let (status_code, headers, body_bytes) = parse_http_response(&raw_resp)?;
        if status_code == 404 {
            return Ok(HttpRpcOutcome::NotFound);
        }
        if let Some(new_sid) = headers.get("mcp-session-id") {
            let mut sid_guard = self.session_id.lock().await;
            *sid_guard = Some(new_sid.clone());
        }
        if !(200..300).contains(&status_code) {
            let err_body = String::from_utf8_lossy(&body_bytes);
            anyhow::bail!("Logic 2 MCP HTTP {} from {}{}: {}", status_code, addr, path, err_body.trim());
        }
        if expected_id.is_none() || status_code == 202 || status_code == 204 || body_bytes.is_empty() {
            return Ok(HttpRpcOutcome::Ok(json!({})));
        }

        let content_type = headers
            .get("content-type")
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let body_text = String::from_utf8_lossy(&body_bytes);

        if content_type.contains("text/event-stream") || body_text.trim_start().starts_with("event:") || body_text.trim_start().starts_with("data:") {
            let val = parse_sse_jsonrpc(&body_text, expected_id)?;
            return Ok(HttpRpcOutcome::Ok(val));
        }

        let val: Value = serde_json::from_str(body_text.trim())
            .with_context(|| format!("Invalid JSON-RPC response from Logic 2 MCP: {}", body_text.trim()))?;
        Ok(HttpRpcOutcome::Ok(val))
    }
}

enum HttpRpcOutcome {
    Ok(Value),
    NotFound,
}

fn parse_http_response(raw: &[u8]) -> Result<(u16, BTreeMap<String, String>, Vec<u8>)> {
    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| anyhow::anyhow!("Malformed HTTP response from Logic 2 MCP (missing header terminator)"))?;
    let head_str = String::from_utf8_lossy(&raw[..header_end]);
    let mut lines = head_str.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status_code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| anyhow::anyhow!("Malformed HTTP status line: {}", status_line))?;

    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let raw_body = &raw[header_end + 4..];
    let is_chunked = headers
        .get("transfer-encoding")
        .map(|v| v.to_ascii_lowercase().contains("chunked"))
        .unwrap_or(false);

    let body = if is_chunked {
        decode_chunked_body(raw_body)?
    } else if let Some(len_str) = headers.get("content-length") {
        let len: usize = len_str.parse().unwrap_or(raw_body.len());
        raw_body[..raw_body.len().min(len)].to_vec()
    } else {
        raw_body.to_vec()
    };

    Ok((status_code, headers, body))
}

fn decode_chunked_body(raw: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while pos < raw.len() {
        let Some(rel_end) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let size_line = String::from_utf8_lossy(&raw[pos..pos + rel_end]);
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(size_hex, 16)
            .with_context(|| format!("Invalid chunked size '{}'", size_hex))?;
        pos += rel_end + 2;
        if chunk_len == 0 {
            break;
        }
        let end = (pos + chunk_len).min(raw.len());
        out.extend_from_slice(&raw[pos..end]);
        pos = end;
        if raw[pos..].starts_with(b"\r\n") {
            pos += 2;
        }
    }
    Ok(out)
}

fn parse_sse_jsonrpc(sse_text: &str, expected_id: Option<u64>) -> Result<Value> {
    let mut last_json: Option<Value> = None;
    let mut data_buf = Vec::new();

    for line in sse_text.lines().chain(std::iter::once("")) {
        let trimmed = line.trim_end_matches('\r');
        if trimmed.is_empty() {
            if !data_buf.is_empty() {
                let payload = data_buf.join("\n");
                data_buf.clear();
                if let Ok(val) = serde_json::from_str::<Value>(&payload) {
                    if let Some(eid) = expected_id {
                        if val.get("id").and_then(Value::as_u64) == Some(eid) {
                            return Ok(val);
                        }
                    }
                    last_json = Some(val);
                }
            }
        } else if let Some(rest) = trimmed.strip_prefix("data:") {
            data_buf.push(rest.trim_start().to_string());
        }
    }

    last_json.ok_or_else(|| anyhow::anyhow!("No JSON-RPC payload found in SSE response"))
}

fn extract_jsonrpc_result(resp: Value) -> Result<Value> {
    if let Some(err) = resp.get("error") {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Unknown JSON-RPC error");
        anyhow::bail!("Logic 2 MCP error: {}", msg);
    }
    Ok(resp.get("result").cloned().unwrap_or(resp))
}

fn parse_mcp_tool_result(result: Value) -> Result<Value> {
    let is_error = result
        .get("isError")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if let Some(structured) = result.get("structuredContent") {
        if is_error {
            anyhow::bail!("Logic 2 tool error: {}", structured);
        }
        return Ok(structured.clone());
    }

    if let Some(content) = result.get("content").and_then(Value::as_array) {
        let mut texts = Vec::new();
        for item in content {
            if let Some(t) = item.get("text").and_then(Value::as_str) {
                texts.push(t);
            }
        }
        let combined = texts.join("\n");
        if is_error {
            anyhow::bail!("Logic 2 tool error: {}", combined);
        }
        if let Ok(parsed) = serde_json::from_str::<Value>(combined.trim()) {
            return Ok(parsed);
        }
        return Ok(json!({ "text": combined }));
    }

    Ok(result)
}

pub fn extract_capture_id(val: &Value) -> Option<String> {
    val.get("capture_id")
        .or_else(|| val.get("captureId"))
        .or_else(|| val.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

pub fn extract_analyzer_id(val: &Value) -> Option<String> {
    val.get("analyzer_id")
        .or_else(|| val.get("analyzerId"))
        .or_else(|| val.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Parses Saleae Logic 2 raw digital CSV (`Time [s],Channel 0,Channel 1,...`).
pub fn parse_raw_digital_csv(
    csv_text: &str,
    channel_labels: &[(u8, String)],
) -> Result<Vec<DigitalChannelTrace>> {
    let mut lines = csv_text.lines().filter(|l| !l.trim().is_empty());
    let header_line = lines
        .next()
        .ok_or_else(|| anyhow::anyhow!("Empty raw digital CSV"))?;
    let headers: Vec<&str> = header_line.split(',').map(str::trim).collect();
    if headers.len() < 2 {
        anyhow::bail!("Raw digital CSV must have Time [s] and at least one channel column");
    }

    let mut col_channels: Vec<(usize, u8, String)> = Vec::new();
    for (idx, col) in headers.iter().enumerate().skip(1) {
        let ch_num = parse_channel_header(col).unwrap_or((idx - 1) as u8);
        let label = channel_labels
            .iter()
            .find(|(c, _)| *c == ch_num)
            .map(|(_, l)| l.clone())
            .unwrap_or_else(|| format!("CH{}", ch_num));
        col_channels.push((idx, ch_num, label));
    }

    let mut traces: Vec<DigitalChannelTrace> = col_channels
        .iter()
        .map(|(_, ch, label)| DigitalChannelTrace {
            channel: *ch,
            label: label.clone(),
            transitions: Vec::new(),
        })
        .collect();

    for line in lines {
        let fields: Vec<&str> = line.split(',').map(str::trim).collect();
        if fields.len() < 2 {
            continue;
        }
        let Ok(time_s) = fields[0].parse::<f64>() else {
            continue;
        };
        for (trace_idx, (col_idx, _, _)) in col_channels.iter().enumerate() {
            if let Some(raw_val) = fields.get(*col_idx) {
                let val = if *raw_val == "1" || raw_val.eq_ignore_ascii_case("true") {
                    1u8
                } else {
                    0u8
                };
                let transitions = &mut traces[trace_idx].transitions;
                if transitions.last().map(|t| t.value) != Some(val) {
                    transitions.push(DigitalTransition { time_s, value: val });
                }
            }
        }
    }

    Ok(traces)
}

fn parse_channel_header(col: &str) -> Option<u8> {
    let trimmed = col.trim().trim_matches('"');
    if let Ok(n) = trimmed.parse::<u8>() {
        return Some(n);
    }
    let lower = trimmed.to_ascii_lowercase();
    for prefix in ["channel ", "ch", "d"] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            if let Ok(n) = rest.trim().parse::<u8>() {
                return Some(n);
            }
        }
    }
    None
}

/// Parses Saleae Logic 2 `export_data_table_csv` I2C output.
/// Supports both:
/// 1) Logic 2 frame-level table: `name,type,start_time,duration,ack,address,read,data`
/// 2) Flat transaction table: `timestamp,address,direction,data,ack` (or `Time [s],Address,Read/Write,Data,ACK/NAK`)
pub fn parse_i2c_data_table_csv(csv_text: &str) -> Result<Vec<I2cTransaction>> {
    let mut lines = csv_text.lines().filter(|l| !l.trim().is_empty());
    let Some(header_line) = lines.next() else {
        return Ok(Vec::new());
    };
    let headers: Vec<String> = split_csv_row(header_line)
        .into_iter()
        .map(|h| h.trim().trim_matches('"').to_ascii_lowercase())
        .collect();

    let col_idx = |candidates: &[&str]| -> Option<usize> {
        headers
            .iter()
            .position(|h| candidates.iter().any(|c| h == c))
    };

    let idx_type = col_idx(&["type"]);
    let idx_start = col_idx(&["start_time", "time [s]", "timestamp", "time"]);
    let idx_duration = col_idx(&["duration", "duration [s]"]);
    let idx_ack = col_idx(&["ack", "ack/nak"]);
    let idx_addr = col_idx(&["address", "addr"]);
    let idx_read = col_idx(&["read", "read/write", "direction", "r/w"]);
    let idx_data = col_idx(&["data", "payload"]);
    let idx_packet = col_idx(&["packet id", "packet_id"]);

    let mut out = Vec::new();

    if idx_type.is_some() {
        // Logic 2 frame-level I2C table: group start..stop into transactions,
        // or emit standalone address/data rows if no start/stop framing.
        let mut current: Option<I2cTransaction> = None;

        for line in lines {
            let cols = split_csv_row(line);
            let get = |i: Option<usize>| -> String {
                i.and_then(|idx| cols.get(idx))
                    .map(|s| s.trim().trim_matches('"').to_string())
                    .unwrap_or_default()
            };
            let row_type = get(idx_type).to_ascii_lowercase();
            let t = get(idx_start).parse::<f64>().unwrap_or(0.0);
            let dur = get(idx_duration).parse::<f64>().ok();
            let ack_str = get(idx_ack);
            let addr_str = get(idx_addr);
            let read_str = get(idx_read);
            let data_str = get(idx_data);
            let packet_id = {
                let p = get(idx_packet);
                if p.is_empty() { None } else { Some(p) }
            };

            match row_type.as_str() {
                "start" => {
                    if let Some(prev) = current.take() {
                        if !prev.address.is_empty() || !prev.data_hex.is_empty() {
                            out.push(prev);
                        }
                    }
                    current = Some(I2cTransaction {
                        timestamp_s: t,
                        duration_s: dur,
                        address: String::new(),
                        direction: "W".to_string(),
                        data_hex: Vec::new(),
                        ack: true,
                        raw_type: "i2c_transaction".to_string(),
                        packet_id,
                    });
                }
                "address" => {
                    let dir = normalize_i2c_dir(&read_str);
                    let ack = parse_ack_bool(&ack_str);
                    if let Some(tx) = current.as_mut() {
                        if tx.address.is_empty() {
                            tx.address = addr_str;
                            tx.direction = dir;
                            tx.ack &= ack;
                        } else {
                            // Repeated start without explicit stop
                            let finished = current.take().unwrap();
                            out.push(finished);
                            current = Some(I2cTransaction {
                                timestamp_s: t,
                                duration_s: dur,
                                address: addr_str,
                                direction: dir,
                                data_hex: Vec::new(),
                                ack,
                                raw_type: "i2c_transaction".to_string(),
                                packet_id,
                            });
                        }
                    } else {
                        current = Some(I2cTransaction {
                            timestamp_s: t,
                            duration_s: dur,
                            address: addr_str,
                            direction: dir,
                            data_hex: Vec::new(),
                            ack,
                            raw_type: "i2c_transaction".to_string(),
                            packet_id,
                        });
                    }
                }
                "data" => {
                    let ack = parse_ack_bool(&ack_str);
                    let bytes = parse_hex_tokens(&data_str);
                    if let Some(tx) = current.as_mut() {
                        tx.data_hex.extend(bytes);
                        tx.ack &= ack;
                        if let (Some(d_tx), Some(d_row)) = (tx.duration_s, dur) {
                            tx.duration_s = Some((t + d_row - tx.timestamp_s).max(d_tx));
                        }
                    } else {
                        out.push(I2cTransaction {
                            timestamp_s: t,
                            duration_s: dur,
                            address: addr_str,
                            direction: normalize_i2c_dir(&read_str),
                            data_hex: bytes,
                            ack,
                            raw_type: "data".to_string(),
                            packet_id,
                        });
                    }
                }
                "stop" => {
                    if let Some(mut tx) = current.take() {
                        tx.duration_s = Some((t - tx.timestamp_s).max(tx.duration_s.unwrap_or(0.0)));
                        if !tx.address.is_empty() || !tx.data_hex.is_empty() {
                            out.push(tx);
                        }
                    }
                }
                _ => {
                    if !addr_str.is_empty() || !data_str.is_empty() {
                        out.push(I2cTransaction {
                            timestamp_s: t,
                            duration_s: dur,
                            address: addr_str,
                            direction: normalize_i2c_dir(&read_str),
                            data_hex: parse_hex_tokens(&data_str),
                            ack: parse_ack_bool(&ack_str),
                            raw_type: row_type,
                            packet_id,
                        });
                    }
                }
            }
        }
        if let Some(tx) = current.take() {
            if !tx.address.is_empty() || !tx.data_hex.is_empty() {
                out.push(tx);
            }
        }
    } else {
        for line in lines {
            let cols = split_csv_row(line);
            let get = |i: Option<usize>| -> String {
                i.and_then(|idx| cols.get(idx))
                    .map(|s| s.trim().trim_matches('"').to_string())
                    .unwrap_or_default()
            };
            let t = get(idx_start).parse::<f64>().unwrap_or(0.0);
            let dur = get(idx_duration).parse::<f64>().ok();
            let addr = get(idx_addr);
            let dir = normalize_i2c_dir(&get(idx_read));
            let data = parse_hex_tokens(&get(idx_data));
            let ack = parse_ack_bool(&get(idx_ack));
            let packet_id = {
                let p = get(idx_packet);
                if p.is_empty() { None } else { Some(p) }
            };
            if addr.is_empty() && data.is_empty() {
                continue;
            }
            out.push(I2cTransaction {
                timestamp_s: t,
                duration_s: dur,
                address: addr,
                direction: dir,
                data_hex: data,
                ack,
                raw_type: "i2c_transaction".to_string(),
                packet_id,
            });
        }
    }

    Ok(out)
}

fn split_csv_row(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in line.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                cur.push(ch);
            }
            ',' if !in_quotes => {
                out.push(cur.clone());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    out.push(cur);
    out
}

fn normalize_i2c_dir(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if lower == "true" || lower == "r" || lower == "read" || lower == "1" {
        "R".to_string()
    } else {
        "W".to_string()
    }
}

fn parse_ack_bool(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }
    !(lower == "false" || lower == "nak" || lower == "nack" || lower == "0")
}

fn parse_hex_tokens(raw: &str) -> Vec<String> {
    raw.split(|c: char| c.is_whitespace() || c == ';' || c == ',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}

pub fn make_temp_export_dir(prefix: &str) -> Result<PathBuf> {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("ai_hil_{}_{}_{}", prefix, std::process::id(), ts));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn find_first_csv_in_dir(dir: &Path) -> Option<PathBuf> {
    let digital = dir.join("digital.csv");
    if digital.exists() {
        return Some(digital);
    }
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| p.extension().and_then(|s| s.to_str()) == Some("csv"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, BufReader};
    use tokio::net::TcpListener;

    #[test]
    fn parses_raw_digital_csv_and_compresses_runs() {
        let csv = "\
Time [s],Channel 0,Channel 1,Channel 2
0.000000,1,1,0
0.000001,1,1,0
0.000002,0,1,1
0.000003,1,0,1
";
        let labels = vec![
            (0, "MCU_I2C0_SCL".to_string()),
            (1, "MCU_I2C0_SDA".to_string()),
            (2, "GPIO_LED".to_string()),
        ];
        let traces = parse_raw_digital_csv(csv, &labels).unwrap();
        assert_eq!(traces.len(), 3);
        assert_eq!(traces[0].label, "MCU_I2C0_SCL");
        assert_eq!(traces[0].transitions.len(), 3);
        assert_eq!(traces[0].transitions[0].value, 1);
        assert_eq!(traces[0].transitions[1].value, 0);
        assert_eq!(traces[0].transitions[2].value, 1);
        assert_eq!(traces[2].transitions.len(), 2);
    }

    #[test]
    fn parses_logic2_frame_level_i2c_csv() {
        let csv = "\
name,type,start_time,duration,ack,address,read,data
I2C,start,0.001000,0.000005,,,,
I2C,address,0.001005,0.000020,true,0x48,false,
I2C,data,0.001030,0.000020,true,,,0x01
I2C,data,0.001055,0.000020,false,,,0xFF
I2C,stop,0.001080,0.000005,,,,
";
        let txs = parse_i2c_data_table_csv(csv).unwrap();
        assert_eq!(txs.len(), 1);
        assert_eq!(txs[0].address, "0x48");
        assert_eq!(txs[0].direction, "W");
        assert_eq!(txs[0].data_hex, vec!["0x01", "0xFF"]);
        assert!(!txs[0].ack);
    }

    #[test]
    fn parses_flat_i2c_csv() {
        let csv = "\
Time [s],Address,Read/Write,Data,ACK/NAK
0.002500,0x50,Read,0xAA 0xBB,ACK
";
        let txs = parse_i2c_data_table_csv(csv).unwrap();
        assert_eq!(txs.len(), 1);
        assert_eq!(txs[0].address, "0x50");
        assert_eq!(txs[0].direction, "R");
        assert_eq!(txs[0].data_hex, vec!["0xAA", "0xBB"]);
        assert!(txs[0].ack);
    }

    #[tokio::test]
    async fn client_talks_to_mock_streamable_http_logic2_mcp_server() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let temp_dir = make_temp_export_dir("mock_logic2").unwrap();
        let temp_dir_srv = temp_dir.clone();

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let temp_dir_req = temp_dir_srv.clone();
                tokio::spawn(async move {
                    let mut reader = BufReader::new(&mut sock);
                    let mut header_lines = Vec::new();
                    let mut content_len = 0usize;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let trimmed = line.trim_end_matches(&['\r', '\n'][..]).to_string();
                        if trimmed.is_empty() {
                            break;
                        }
                        if let Some((k, v)) = trimmed.split_once(':') {
                            if k.eq_ignore_ascii_case("content-length") {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                        header_lines.push(trimmed);
                    }
                    let mut body_buf = vec![0u8; content_len];
                    if content_len > 0 {
                        reader.read_exact(&mut body_buf).await.unwrap();
                    }
                    let req: Value = serde_json::from_slice(&body_buf).unwrap_or(Value::Null);
                    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
                    let id = req.get("id").cloned();

                    if method == "notifications/initialized" {
                        let resp = "HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                        let _ = sock.write_all(resp.as_bytes()).await;
                        return;
                    }

                    let rpc_resp = match method {
                        "initialize" => json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "protocolVersion": "2024-11-05",
                                "capabilities": { "tools": {} },
                                "serverInfo": { "name": "Saleae Logic 2 Mock", "version": "2.4.0" }
                            }
                        }),
                        "tools/call" => {
                            let tool_name = req["params"]["name"].as_str().unwrap_or("");
                            let args = &req["params"]["arguments"];
                            let payload = match tool_name {
                                "get_devices" => json!({
                                    "devices": [{ "device_id": "MOCK-24MHZ-8CH", "device_type": "Logic 8", "is_simulation": false }]
                                }),
                                "start_capture" => json!({
                                    "capture_id": "cap_1",
                                    "capture_mode": args["capture_mode"]
                                }),
                                "wait_capture" => json!({ "capture_id": "cap_1", "completed": true }),
                                "add_analyzer" => json!({ "analyzer_id": "ana_i2c_1" }),
                                "export_data_table_csv" => {
                                    let fp = args["filepath"].as_str().unwrap();
                                    std::fs::write(
                                        fp,
                                        "name,type,start_time,duration,ack,address,read,data\nI2C,start,0.001,0.00001,,,,\nI2C,address,0.00101,0.00002,true,0x48,false,\nI2C,data,0.00103,0.00002,true,,,0x12\nI2C,stop,0.00105,0.00001,,,,\n",
                                    ).unwrap();
                                    json!({ "exported": true, "filepath": fp })
                                }
                                "export_raw_data_csv" => {
                                    let dir = args["directory"].as_str().unwrap();
                                    std::fs::create_dir_all(dir).unwrap();
                                    let csv_path = Path::new(dir).join("digital.csv");
                                    std::fs::write(
                                        &csv_path,
                                        "Time [s],Channel 0,Channel 1\n0.0000,1,1\n0.0001,0,1\n0.0002,1,0\n",
                                    ).unwrap();
                                    json!({ "exported": true, "directory": dir })
                                }
                                "remove_analyzer" | "close_capture" | "stop_capture" => json!({ "ok": true }),
                                _ => json!({ "unknown": tool_name }),
                            };
                            json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "content": [{ "type": "text", "text": payload.to_string() }]
                                }
                            })
                        }
                        _ => json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32601, "message": "Method not found" }
                        }),
                    };

                    // Return SSE for tools/call to verify SSE parsing, JSON for initialize
                    if method == "tools/call" {
                        let sse = format!("event: message\ndata: {}\n\n", rpc_resp);
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nMcp-Session-Id: mock-sess-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            sse.len(),
                            sse
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    } else {
                        let body = rpc_resp.to_string();
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: mock-sess-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = sock.write_all(resp.as_bytes()).await;
                    }
                    let _ = temp_dir_req;
                });
            }
        });

        let client = Logic2McpClient::new(format!("http://{}", addr));
        let devs = client.get_devices().await.unwrap();
        assert_eq!(devs["devices"][0]["device_id"], "MOCK-24MHZ-8CH");

        let cap = client
            .start_capture(
                LogicCaptureMode::DigitalTrigger,
                12_000_000,
                Some(2.0),
                &[0, 1],
                Some(0),
                Some(DigitalTriggerEdge::Falling),
                None,
            )
            .await
            .unwrap();
        assert_eq!(cap["capture_id"], "cap_1");
        assert_eq!(cap["capture_mode"], "digital_trigger");

        let _ = client.wait_capture("cap_1", Some(5.0)).await.unwrap();
        let ana = client
            .add_analyzer("cap_1", "I2C", Some("MCU_I2C0"), json!({ "SCL": 0, "SDA": 1 }))
            .await
            .unwrap();
        let ana_id = extract_analyzer_id(&ana).unwrap();
        assert_eq!(ana_id, "ana_i2c_1");

        let csv_file = temp_dir.join("i2c.csv");
        client
            .export_data_table_csv("cap_1", csv_file.to_str().unwrap(), &[ana_id.clone()])
            .await
            .unwrap();
        let i2c_csv = std::fs::read_to_string(&csv_file).unwrap();
        let txs = parse_i2c_data_table_csv(&i2c_csv).unwrap();
        assert_eq!(txs.len(), 1);
        assert_eq!(txs[0].address, "0x48");
        assert_eq!(txs[0].data_hex, vec!["0x12"]);

        let raw_dir = temp_dir.join("raw");
        client
            .export_raw_data_csv("cap_1", raw_dir.to_str().unwrap(), &[0, 1])
            .await
            .unwrap();
        let raw_csv = std::fs::read_to_string(find_first_csv_in_dir(&raw_dir).unwrap()).unwrap();
        let traces = parse_raw_digital_csv(&raw_csv, &[(0, "SCL".into()), (1, "SDA".into())]).unwrap();
        assert_eq!(traces.len(), 2);
        assert_eq!(traces[0].transitions.len(), 3);

        client.remove_analyzer("cap_1", &ana_id).await.unwrap();
        client.close_capture("cap_1").await.unwrap();
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
