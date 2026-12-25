use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use hil_core::logic2::{
    extract_analyzer_id, extract_capture_id, find_first_csv_in_dir, make_temp_export_dir,
    parse_i2c_data_table_csv, parse_raw_digital_csv,
};
use hil_core::usb_dfu::{self, DfuBootStatus};
use hil_core::{
    resolve_logic_defaults, DigitalChannelTrace, DigitalTriggerEdge, I2cTransaction, Logic2Client,
    LogicCaptureMode, PluginRegistry, ResetOrchestrator,
};
use hil_proto::{BoardProfile, ResetKind, ResetMode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const MAX_TOOL_LOGS: usize = 200;
const MAX_UART_EVENTS: usize = 500;

#[derive(Clone, Debug, Serialize)]
pub struct ToolLogEntry {
    pub id: u64,
    pub timestamp_ms: u128,
    pub source: String,
    pub tool: String,
    pub params: Value,
    pub duration_ms: u64,
    pub ok: bool,
    pub result: Value,
}

#[derive(Clone, Debug, Serialize)]
pub struct UartTrafficEntry {
    pub timestamp_ms: u128,
    pub port: String,
    pub direction: String,
    pub text: String,
    pub bytes: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BusyProcessInfo {
    pub pid: u32,
    pub name: String,
    pub command_line: String,
}

#[derive(Deserialize)]
struct Win32ProcessRow {
    #[serde(rename = "ProcessId")]
    process_id: Option<u32>,
    #[serde(rename = "Name")]
    name: Option<String>,
    #[serde(rename = "CommandLine")]
    command_line: Option<String>,
}

/// Returns `true` if `command_line` mentions `port` as a case-insensitive token
/// (so `COM9` matches `-p COM9` or `\\.\COM9`, but not `COM19`).
pub fn matches_port_command_line(command_line: &str, port: &str) -> bool {
    let token = port
        .trim()
        .trim_start_matches(r"\\.\")
        .trim_start_matches("//./");
    if token.is_empty() {
        return false;
    }
    command_line
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|part| part.eq_ignore_ascii_case(token))
}

/// Returns `true` if a process should be considered a busy UART holder for `port`.
/// Always excludes `pid == 0` and `self_pid` so `ai-hil` never targets itself.
pub fn is_busy_uart_process(
    pid: u32,
    name: &str,
    command_line: &str,
    port: &str,
    self_pid: u32,
) -> bool {
    if pid == 0 || pid == self_pid {
        return false;
    }
    let cmd_lower = command_line.to_ascii_lowercase();
    if cmd_lower.contains("/api/uart/force-kill")
        || cmd_lower.contains("force_kill_uart_busy")
        || cmd_lower.contains("get-ciminstance win32_process")
    {
        return false;
    }
    if matches_port_command_line(command_line, port) {
        return true;
    }
    name.to_ascii_lowercase().contains("ai-hil")
}

/// Inspects running Windows processes for any holding `port` or other `ai-hil` instances.
pub fn find_uart_busy_processes(port: &str) -> Result<Vec<BusyProcessInfo>> {
    #[cfg(windows)]
    {
        let output = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "@(Get-CimInstance Win32_Process | Select-Object ProcessId,Name,CommandLine) | ConvertTo-Json -Compress",
            ])
            .output()?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("Failed to query processes: {}", stderr.trim());
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let trimmed = stdout.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let rows: Vec<Win32ProcessRow> = serde_json::from_str(trimmed)?;
        let self_pid = std::process::id();
        let mut out = Vec::new();
        for row in rows {
            let pid = row.process_id.unwrap_or(0);
            let name = row.name.unwrap_or_default();
            let command_line = row.command_line.unwrap_or_default();
            if is_busy_uart_process(pid, &name, &command_line, port, self_pid) {
                out.push(BusyProcessInfo {
                    pid,
                    name,
                    command_line,
                });
            }
        }
        Ok(out)
    }
    #[cfg(not(windows))]
    {
        let _ = port;
        Ok(Vec::new())
    }
}

/// Force-terminates a process by PID on Windows, refusing `pid == 0` or self-PID.
pub fn force_kill_pid(pid: u32) -> Result<()> {
    let self_pid = std::process::id();
    if pid == 0 || pid == self_pid {
        anyhow::bail!("Refusing to kill protected PID {}", pid);
    }
    #[cfg(windows)]
    {
        let output = std::process::Command::new("taskkill")
            .args(["/F", "/PID", &pid.to_string()])
            .output()?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            let msg = if !stderr.trim().is_empty() {
                stderr.trim().to_string()
            } else {
                stdout.trim().to_string()
            };
            anyhow::bail!("taskkill /F /PID {} failed: {}", pid, msg);
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        anyhow::bail!("force_kill_pid is only supported on Windows (pid {})", pid);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogicCaptureSnapshot {
    pub capture_id: String,
    pub mode: String,
    pub sample_rate_hz: u64,
    pub duration_s: f64,
    pub channels: Vec<u8>,
    pub traces: Vec<DigitalChannelTrace>,
    pub i2c_transactions: Vec<I2cTransaction>,
    pub timestamp_ms: u128,
    pub active: bool,
}

pub trait UartBridge: Send + Sync {
    /// Returns true if the Studio GUI currently holds an open serial reader on `port`.
    fn is_attached(&self, port: &str) -> bool;
    /// Current stream sequence number for `port` (used as baseline before reading).
    fn current_seq(&self, port: &str) -> Option<u64>;
    /// Returns all bytes appended to `port`'s stream with `seq > since_seq`.
    fn read_since(&self, port: &str, since_seq: u64) -> Vec<u8>;
    /// Writes raw bytes to an already-attached `port` without reopening the OS handle.
    fn write_raw(&self, port: &str, bytes: &[u8]) -> Result<()>;
    /// Publishes external (non-attached) TX/RX bytes into the shared stream & WebSocket broadcast.
    fn publish_traffic(&self, port: &str, direction: &str, data: &[u8]);
}

pub struct McpServer {
    pub profile: BoardProfile,
    pub registry: Arc<PluginRegistry>,
    pub orchestrator: Arc<ResetOrchestrator>,
    pub logic_client: Arc<Logic2Client>,
    tool_logs: Mutex<VecDeque<ToolLogEntry>>,
    uart_events: Mutex<VecDeque<UartTrafficEntry>>,
    logic_last_capture: Mutex<Option<LogicCaptureSnapshot>>,
    dfu_boot: Mutex<DfuBootStatus>,
    uart_bridge: Mutex<Option<Arc<dyn UartBridge>>>,
    next_id: Mutex<u64>,
}

#[derive(Debug, Deserialize)]
struct JsonRpcReq {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

impl McpServer {
    pub fn new(profile: BoardProfile, registry: Arc<PluginRegistry>) -> Self {
        Self::with_logic_url(profile, registry, None)
    }

    pub fn with_logic_url(
        profile: BoardProfile,
        registry: Arc<PluginRegistry>,
        logic_url_override: Option<String>,
    ) -> Self {
        let orchestrator = Arc::new(ResetOrchestrator::new(registry.clone()));
        let logic_client = Arc::new(Logic2Client::from_profile(
            logic_url_override.as_deref(),
            &profile,
        ));
        Self {
            profile,
            registry,
            orchestrator,
            logic_client,
            tool_logs: Mutex::new(VecDeque::with_capacity(MAX_TOOL_LOGS)),
            uart_events: Mutex::new(VecDeque::with_capacity(MAX_UART_EVENTS)),
            logic_last_capture: Mutex::new(None),
            dfu_boot: Mutex::new(DfuBootStatus::default()),
            uart_bridge: Mutex::new(None),
            next_id: Mutex::new(1),
        }
    }

    pub fn set_uart_bridge(&self, bridge: Arc<dyn UartBridge>) {
        if let Ok(mut guard) = self.uart_bridge.lock() {
            *guard = Some(bridge);
        }
    }

    fn uart_bridge(&self) -> Option<Arc<dyn UartBridge>> {
        self.uart_bridge.lock().ok().and_then(|g| g.clone())
    }

    pub fn dfu_boot_status(&self) -> DfuBootStatus {
        self.dfu_boot
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn set_dfu_boot_status(&self, status: DfuBootStatus) {
        if let Ok(mut guard) = self.dfu_boot.lock() {
            *guard = status;
        }
    }

    pub fn update_dfu_boot_status(&self, f: impl FnOnce(&mut DfuBootStatus)) {
        if let Ok(mut guard) = self.dfu_boot.lock() {
            f(&mut guard);
        }
    }

    pub fn logic_last_capture(&self) -> Option<LogicCaptureSnapshot> {
        self.logic_last_capture.lock().ok().and_then(|g| g.clone())
    }

    pub fn set_logic_last_capture(&self, snap: LogicCaptureSnapshot) {
        if let Ok(mut guard) = self.logic_last_capture.lock() {
            *guard = Some(snap);
        }
    }

    pub fn tool_logs(&self) -> Vec<ToolLogEntry> {
        self.tool_logs
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn uart_events(&self) -> Vec<UartTrafficEntry> {
        self.uart_events
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn record_uart(&self, port: &str, direction: &str, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        let entry = UartTrafficEntry {
            timestamp_ms: now_ms(),
            port: port.to_string(),
            direction: direction.to_string(),
            text: String::from_utf8_lossy(data).to_string(),
            bytes: data.len(),
        };
        if let Ok(mut guard) = self.uart_events.lock() {
            if guard.len() >= MAX_UART_EVENTS {
                guard.pop_front();
            }
            guard.push_back(entry);
        }
    }

    pub fn record_tool_log(
        &self,
        source: &str,
        tool: &str,
        params: Value,
        duration_ms: u64,
        ok: bool,
        result: Value,
    ) {
        let id = self
            .next_id
            .lock()
            .map(|mut g| {
                let v = *g;
                *g += 1;
                v
            })
            .unwrap_or(0);
        let entry = ToolLogEntry {
            id,
            timestamp_ms: now_ms(),
            source: source.to_string(),
            tool: tool.to_string(),
            params,
            duration_ms,
            ok,
            result,
        };
        if let Ok(mut guard) = self.tool_logs.lock() {
            if guard.len() >= MAX_TOOL_LOGS {
                guard.pop_front();
            }
            guard.push_back(entry);
        }
    }

    pub async fn handle_jsonrpc_line(&self, raw: &str, source: &str) -> Option<Value> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let req: JsonRpcReq = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                return Some(json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": format!("Parse error: {}", e) }
                }));
            }
        };

        let id = req.id?;
        let resp = match self.handle_request(&req.method, &req.params, source).await {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(e) => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32000, "message": e.to_string() }
            }),
        };
        Some(resp)
    }

    pub async fn handle_request(
        &self,
        method: &str,
        params: &Value,
        source: &str,
    ) -> Result<Value> {
        match method {
            "initialize" => Ok(json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {
                    "tools": {},
                    "resources": {}
                },
                "serverInfo": {
                    "name": "ai-hil-harness",
                    "version": env!("CARGO_PKG_VERSION")
                }
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({
                "tools": [
                    {
                        "name": "reset_target",
                        "description": "Execute warm, cold, or auto-escalated reset on the configured board.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "mode": { "type": "string", "enum": ["auto", "warm", "cold"], "default": "auto" },
                                "plugin": { "type": "string", "description": "Optional specific ResetPlugin id (e.g. firmata)" }
                            }
                        }
                    },
                    {
                        "name": "list_ports",
                        "description": "List connected serial/COM ports on the host.",
                        "inputSchema": { "type": "object", "properties": {} }
                    },
                    {
                        "name": "list_plugins",
                        "description": "List registered Reset, Probe, and Observer plugins.",
                        "inputSchema": { "type": "object", "properties": {} }
                    },
                    {
                        "name": "get_board_profile",
                        "description": "Return the active board profile configuration (YAML/JSON).",
                        "inputSchema": { "type": "object", "properties": {} }
                    },
                    {
                        "name": "xds110_reset",
                        "description": "Pulse or toggle XDS110 nRESET via TI xds110reset.exe.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "action": { "type": "string", "enum": ["toggle", "assert", "deassert"], "default": "toggle" },
                                "delay_ms": { "type": "integer", "default": 100 }
                            }
                        }
                    },
                    {
                        "name": "read_uart",
                        "description": "Temporarily open a COM/UART port for duration_ms, capture output, and close it immediately (never holds a lock).",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "port": { "type": "string", "description": "Serial port name (defaults to profile uart_banner port or COM9)" },
                                "baud_rate": { "type": "integer", "default": 115200 },
                                "duration_ms": { "type": "integer", "default": 1500 }
                            }
                        }
                    },
                    {
                        "name": "write_uart",
                        "description": "Temporarily open a COM/UART port, write data, optionally capture response for read_ms, and close it immediately.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "port": { "type": "string", "description": "Serial port name (defaults to profile uart_banner port or COM9)" },
                                "baud_rate": { "type": "integer", "default": 115200 },
                                "data": { "type": "string", "description": "UTF-8 string to write to the UART port" },
                                "append_newline": { "type": "boolean", "default": true },
                                "read_ms": { "type": "integer", "default": 500 }
                            },
                            "required": ["data"]
                        }
                    },
                    {
                        "name": "force_kill_uart_busy",
                        "description": "Find and force-kill processes holding a COM/UART port (or other ai-hil.exe instances, never self).",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "port": { "type": "string", "description": "Serial port name (defaults to profile uart_banner port or COM9)" },
                                "pid": { "type": "integer", "description": "Optional specific PID to force-kill" }
                            }
                        }
                    },
                    {
                        "name": "logic_status",
                        "description": "Check Saleae Logic 2 Streamable HTTP MCP connectivity, connected devices, and board profile logic defaults.",
                        "inputSchema": { "type": "object", "properties": {} }
                    },
                    {
                        "name": "logic_capture",
                        "description": "Start a Saleae Logic 2 digital capture (timed, manual, or digital_trigger) using board profile channel/rate defaults, and optionally export raw digital transitions and decoded I2C frames.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "mode": { "type": "string", "enum": ["timed", "manual", "digital_trigger"], "default": "timed" },
                                "sample_rate_hz": { "type": "integer", "description": "Digital sample rate in Hz (defaults to board profile)" },
                                "duration_s": { "type": "number", "description": "Capture duration in seconds (defaults to board profile)" },
                                "channels": { "type": "array", "items": { "type": "integer" }, "description": "Digital channels to capture (defaults to enabled channels in board profile)" },
                                "trigger_channel": { "type": "integer", "description": "Trigger channel for digital_trigger mode" },
                                "trigger_edge": { "type": "string", "enum": ["rising", "falling"], "default": "falling" },
                                "decode_i2c": { "type": "boolean", "default": true },
                                "export_raw": { "type": "boolean", "default": true },
                                "device_id": { "type": "string" }
                            }
                        }
                    },
                    {
                        "name": "logic_stop_capture",
                        "description": "Stop an active manual Saleae Logic 2 capture, wait for completion, export raw/I2C data, and close the capture.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "capture_id": { "type": "string", "description": "Capture ID (defaults to last active capture)" },
                                "decode_i2c": { "type": "boolean", "default": true },
                                "export_raw": { "type": "boolean", "default": true }
                            }
                        }
                    },
                    {
                        "name": "logic_read_i2c",
                        "description": "Capture (or analyze an existing capture_id) and decode I2C transactions using board profile SCL/SDA defaults.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "capture_id": { "type": "string", "description": "Optional existing capture ID to analyze" },
                                "scl_channel": { "type": "integer", "description": "SCL channel (defaults to board profile i2c.scl_channel)" },
                                "sda_channel": { "type": "integer", "description": "SDA channel (defaults to board profile i2c.sda_channel)" },
                                "mode": { "type": "string", "enum": ["timed", "digital_trigger"], "default": "timed" },
                                "sample_rate_hz": { "type": "integer" },
                                "duration_s": { "type": "number" },
                                "trigger_channel": { "type": "integer" },
                                "trigger_edge": { "type": "string", "enum": ["rising", "falling"], "default": "falling" },
                                "include_traces": { "type": "boolean", "default": false }
                            }
                        }
                    },
                    {
                        "name": "boot_usb_dfu",
                        "description": "Boot the 3-stage AM62x-LP GP U-Boot firmware (tiboot3.bin -> tispl.bin -> u-boot.img) into RAM over USB DFU (zero eMMC writes). Optionally resets the board via Firmata first and verifies the U-Boot prompt (=>) on the main UART.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "image_directory": { "type": "string", "description": "Absolute Windows path to a folder containing tiboot3.bin, tispl.bin, and u-boot.img" },
                                "reset_mode": { "type": "string", "enum": ["auto", "cold", "warm", "none"], "default": "auto", "description": "Firmata reset mode to trigger ROM USB DFU before transfer" },
                                "uart_port": { "type": "string", "description": "Main UART port to verify the U-Boot prompt (defaults to profile main UART)" },
                                "baud_rate": { "type": "integer", "default": 115200 },
                                "verify_prompt": { "type": "boolean", "default": true, "description": "Wait for the U-Boot => prompt on UART after the three DFU transfers finish" },
                                "prompt_timeout_s": { "type": "integer", "default": 12, "description": "Seconds to wait for the U-Boot => prompt" }
                            },
                            "required": ["image_directory"]
                        }
                    },
                    {
                        "name": "usb_dfu_status",
                        "description": "Return the current status of the 3-stage USB DFU RAM boot sequence and optionally probe connected TI USB DFU targets via dfu-util -l when idle.",
                        "inputSchema": {
                            "type": "object",
                            "properties": {
                                "probe": { "type": "boolean", "default": false, "description": "When true and no DFU boot is active, run dfu-util -l to list connected TI 0451:* DFU targets" }
                            }
                        }
                    }
                ]
            })),
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow::anyhow!("Missing tool name"))?;
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                self.invoke_tool_logged(source, name, &args).await
            }
            "resources/list" => Ok(json!({
                "resources": [
                    {
                        "uri": "hil://board/profile",
                        "name": format!("{} ({})", self.profile.display_name, self.profile.id),
                        "mimeType": "application/json"
                    }
                ]
            })),
            "resources/read" => {
                let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
                if uri == "hil://board/profile" {
                    Ok(json!({
                        "contents": [{
                            "uri": uri,
                            "mimeType": "application/json",
                            "text": serde_json::to_string_pretty(&self.profile)?
                        }]
                    }))
                } else {
                    Err(anyhow::anyhow!("Unknown resource URI: {}", uri))
                }
            }
            other => Err(anyhow::anyhow!("Method not found: {}", other)),
        }
    }

    pub async fn invoke_tool_logged(
        &self,
        source: &str,
        name: &str,
        args: &Value,
    ) -> Result<Value> {
        let started = Instant::now();
        match self.call_tool_inner(name, args).await {
            Ok((parsed_result, text)) => {
                self.record_tool_log(
                    source,
                    name,
                    args.clone(),
                    started.elapsed().as_millis() as u64,
                    true,
                    parsed_result,
                );
                Ok(json!({
                    "content": [{ "type": "text", "text": text }]
                }))
            }
            Err(e) => {
                self.record_tool_log(
                    source,
                    name,
                    args.clone(),
                    started.elapsed().as_millis() as u64,
                    false,
                    json!({ "error": e.to_string() }),
                );
                Err(e)
            }
        }
    }

    async fn call_tool_inner(&self, name: &str, args: &Value) -> Result<(Value, String)> {
        match name {
            "reset_target" => {
                let mode = match args.get("mode").and_then(Value::as_str).unwrap_or("auto") {
                    "warm" => ResetMode::Warm,
                    "cold" => ResetMode::Cold,
                    _ => ResetMode::Auto,
                };
                let plugin = args.get("plugin").and_then(Value::as_str);
                let res = self
                    .orchestrator
                    .reset_target(&self.profile, mode, plugin)
                    .await?;
                let val = serde_json::to_value(&res)?;
                let text = serde_json::to_string_pretty(&res)?;
                Ok((val, text))
            }
            "list_ports" => {
                let ports: Vec<String> = serialport::available_ports()?
                    .into_iter()
                    .map(|p| format!("{} ({:?})", p.port_name, p.port_type))
                    .collect();
                let val = serde_json::to_value(&ports)?;
                let text = serde_json::to_string_pretty(&ports)?;
                Ok((val, text))
            }
            "list_plugins" => {
                let out = json!({
                    "reset": self.registry.list_resets(),
                    "probe": self.registry.list_probes(),
                    "observer": self.registry.list_observers(),
                });
                let text = serde_json::to_string_pretty(&out)?;
                Ok((out, text))
            }
            "get_board_profile" => {
                let val = serde_json::to_value(&self.profile)?;
                let text = serde_json::to_string_pretty(&self.profile)?;
                Ok((val, text))
            }
            "xds110_reset" => {
                let action = args.get("action").and_then(Value::as_str).unwrap_or("toggle");
                let delay_ms = args.get("delay_ms").and_then(Value::as_u64).unwrap_or(100);
                let out = tokio::process::Command::new(
                    r"C:\ti\ccs2031\ccs\ccs_base\common\uscif\xds110\xds110reset.exe",
                )
                .args(["-a", action, "-d", &delay_ms.to_string()])
                .output()
                .await?;
                if !out.status.success() {
                    return Err(anyhow::anyhow!(
                        "xds110reset failed ({}): {}",
                        out.status,
                        String::from_utf8_lossy(&out.stderr).trim()
                    ));
                }
                let msg = format!("xds110reset -a {} -d {} succeeded", action, delay_ms);
                Ok((json!({ "message": msg }), msg))
            }
            "read_uart" => {
                let port_name = resolve_uart_port(args, &self.profile);
                let port_for_log = port_name.clone();
                let baud = args.get("baud_rate").and_then(Value::as_u64).unwrap_or(115200) as u32;
                let duration_ms = args.get("duration_ms").and_then(Value::as_u64).unwrap_or(1500);
                let bridge = self.uart_bridge();
                let captured = if let Some(b) = bridge.as_ref().filter(|b| b.is_attached(&port_name)) {
                    let baseline = b.current_seq(&port_name).unwrap_or(0);
                    tokio::time::sleep(Duration::from_millis(duration_ms)).await;
                    b.read_since(&port_name, baseline)
                } else {
                    let captured = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
                        let mut port = serialport::new(&port_name, baud)
                            .timeout(Duration::from_millis(100))
                            .open()?;
                        let _ = port.write_data_terminal_ready(true);
                        let _ = port.write_request_to_send(true);
                        let mut out = Vec::new();
                        let mut buf = [0u8; 256];
                        let deadline = Instant::now() + Duration::from_millis(duration_ms);
                        while Instant::now() < deadline {
                            match port.read(&mut buf) {
                                Ok(0) => {}
                                Ok(n) => out.extend_from_slice(&buf[..n]),
                                Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                                Err(e) => return Err(e.into()),
                            }
                        }
                        Ok(out)
                    })
                    .await??;
                    if let Some(b) = bridge.as_ref() {
                        b.publish_traffic(&port_for_log, "RX", &captured);
                    }
                    captured
                };
                self.record_uart(&port_for_log, "RX", &captured);
                let val = json!({
                    "port": port_for_log,
                    "bytes": captured.len(),
                    "text": String::from_utf8_lossy(&captured),
                });
                let text = serde_json::to_string_pretty(&val)?;
                Ok((val, text))
            }
            "write_uart" => {
                let port_name = resolve_uart_port(args, &self.profile);
                let port_for_log = port_name.clone();
                let baud = args.get("baud_rate").and_then(Value::as_u64).unwrap_or(115200) as u32;
                let data = args
                    .get("data")
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow::anyhow!("Missing 'data' argument"))?
                    .to_string();
                let append_nl = args.get("append_newline").and_then(Value::as_bool).unwrap_or(true);
                let read_ms = args.get("read_ms").and_then(Value::as_u64).unwrap_or(500);

                let mut tx_bytes = data.as_bytes().to_vec();
                if append_nl {
                    tx_bytes.extend_from_slice(b"\r\n");
                }
                self.record_uart(&port_for_log, "TX", &tx_bytes);

                let bridge = self.uart_bridge();
                let captured = if let Some(b) = bridge.as_ref().filter(|b| b.is_attached(&port_name)) {
                    let baseline = b.current_seq(&port_name).unwrap_or(0);
                    b.write_raw(&port_name, &tx_bytes)?;
                    tokio::time::sleep(Duration::from_millis(read_ms)).await;
                    b.read_since(&port_name, baseline)
                } else {
                    if let Some(b) = bridge.as_ref() {
                        b.publish_traffic(&port_for_log, "TX", &tx_bytes);
                    }
                    let tx_send = tx_bytes.clone();
                    let captured = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
                        let mut port = serialport::new(&port_name, baud)
                            .timeout(Duration::from_millis(100))
                            .open()?;
                        let _ = port.write_data_terminal_ready(true);
                        let _ = port.write_request_to_send(true);
                        port.write_all(&tx_send)?;
                        port.flush()?;
                        let mut out = Vec::new();
                        let mut buf = [0u8; 256];
                        let deadline = Instant::now() + Duration::from_millis(read_ms);
                        while Instant::now() < deadline {
                            match port.read(&mut buf) {
                                Ok(0) => {}
                                Ok(n) => out.extend_from_slice(&buf[..n]),
                                Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                                Err(e) => return Err(e.into()),
                            }
                        }
                        Ok(out)
                    })
                    .await??;
                    if let Some(b) = bridge.as_ref() {
                        b.publish_traffic(&port_for_log, "RX", &captured);
                    }
                    captured
                };
                self.record_uart(&port_for_log, "RX", &captured);

                let val = json!({
                    "port": port_for_log,
                    "written": true,
                    "response_bytes": captured.len(),
                    "response_text": String::from_utf8_lossy(&captured),
                });
                let text = serde_json::to_string_pretty(&val)?;
                Ok((val, text))
            }
            "force_kill_uart_busy" => {
                let port_name = resolve_uart_port(args, &self.profile);
                let target_pid = args.get("pid").and_then(Value::as_u64).map(|p| p as u32);
                let port_for_task = port_name.clone();
                let (killed, errors) = tokio::task::spawn_blocking(move || -> Result<(Vec<BusyProcessInfo>, Vec<String>)> {
                    let targets = if let Some(pid) = target_pid {
                        if pid == std::process::id() || pid == 0 {
                            anyhow::bail!("Refusing to kill protected PID {}", pid);
                        }
                        let found = find_uart_busy_processes(&port_for_task).unwrap_or_default();
                        if let Some(info) = found.into_iter().find(|p| p.pid == pid) {
                            vec![info]
                        } else {
                            vec![BusyProcessInfo {
                                pid,
                                name: format!("pid-{}", pid),
                                command_line: String::new(),
                            }]
                        }
                    } else {
                        find_uart_busy_processes(&port_for_task)?
                    };
                    let mut killed = Vec::new();
                    let mut errors = Vec::new();
                    for proc_info in targets {
                        match force_kill_pid(proc_info.pid) {
                            Ok(()) => killed.push(proc_info),
                            Err(e) => errors.push(e.to_string()),
                        }
                    }
                    Ok((killed, errors))
                })
                .await??;

                let val = json!({
                    "port": port_name,
                    "killed": killed,
                    "errors": errors,
                });
                let text = serde_json::to_string_pretty(&val)?;
                Ok((val, text))
            }
            "logic_status" => {
                let val = self.logic_status_json().await;
                let text = serde_json::to_string_pretty(&val)?;
                Ok((val, text))
            }
            "logic_capture" => {
                let val = self.logic_capture_run(args).await?;
                let text = serde_json::to_string_pretty(&val)?;
                Ok((val, text))
            }
            "logic_stop_capture" => {
                let val = self.logic_stop_and_export(args).await?;
                let text = serde_json::to_string_pretty(&val)?;
                Ok((val, text))
            }
            "logic_read_i2c" => {
                let val = self.logic_read_i2c_run(args).await?;
                let text = serde_json::to_string_pretty(&val)?;
                Ok((val, text))
            }
            "boot_usb_dfu" => {
                let val = self.boot_usb_dfu_run(args).await?;
                let text = serde_json::to_string_pretty(&val)?;
                Ok((val, text))
            }
            "usb_dfu_status" => {
                let val = self.usb_dfu_status_json(args).await;
                let text = serde_json::to_string_pretty(&val)?;
                Ok((val, text))
            }
            other => Err(anyhow::anyhow!("Unknown tool: {}", other)),
        }
    }

    pub async fn usb_dfu_status_json(&self, args: &Value) -> Value {
        let status = self.dfu_boot_status();
        let probe = args.get("probe").and_then(Value::as_bool).unwrap_or(false);
        let mut out = serde_json::to_value(&status).unwrap_or_else(|_| json!({}));
        if probe && !status.active {
            match usb_dfu::probe_targets().await {
                Ok(targets) => {
                    out["connected_targets"] = serde_json::to_value(&targets).unwrap_or_else(|_| json!([]));
                }
                Err(e) => {
                    out["connected_targets"] = json!([]);
                    out["probe_error"] = json!(e.to_string());
                }
            }
        }
        out
    }

    pub fn resolve_auto_dfu_reset_mode(&self) -> Option<&'static str> {
        let has_cold = self
            .profile
            .reset_chain
            .iter()
            .any(|s| s.plugin == "firmata" && s.enabled && s.kind == ResetKind::Cold);
        let has_warm = self
            .profile
            .reset_chain
            .iter()
            .any(|s| s.plugin == "firmata" && s.enabled && s.kind == ResetKind::Warm);
        if has_cold {
            Some("cold")
        } else if has_warm {
            Some("warm")
        } else {
            None
        }
    }

    pub async fn boot_usb_dfu_run(&self, args: &Value) -> Result<Value> {
        let dir_str = args
            .get("image_directory")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| anyhow::anyhow!("Missing 'image_directory' argument"))?;
        let image_directory = PathBuf::from(dir_str);
        if !image_directory.is_absolute() {
            anyhow::bail!("'image_directory' must be an absolute path: {}", dir_str);
        }
        usb_dfu::validate_image_directory(&image_directory)?;

        let reset_mode_arg = args
            .get("reset_mode")
            .and_then(Value::as_str)
            .unwrap_or("auto");
        let reset_mode = match reset_mode_arg {
            "none" => None,
            "cold" => Some("cold"),
            "warm" => Some("warm"),
            "auto" => self.resolve_auto_dfu_reset_mode(),
            other => anyhow::bail!("Invalid reset_mode '{}' (expected auto, cold, warm, or none)", other),
        };
        let verify_prompt = args
            .get("verify_prompt")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let prompt_timeout_s = args
            .get("prompt_timeout_s")
            .and_then(Value::as_u64)
            .unwrap_or(12)
            .max(1);
        let uart_port = args
            .get("uart_port")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| resolve_uart_port(args, &self.profile));
        let baud_rate = args
            .get("baud_rate")
            .and_then(Value::as_u64)
            .unwrap_or(115_200) as u32;

        {
            let mut guard = self
                .dfu_boot
                .lock()
                .map_err(|_| anyhow::anyhow!("dfu_boot lock poisoned"))?;
            if guard.active {
                anyhow::bail!("A USB DFU boot operation is already running");
            }
            *guard = DfuBootStatus {
                active: true,
                stage: 0,
                stage_name: String::new(),
                message: "Checking firmware files".to_string(),
                failed: false,
                image_directory: Some(dir_str.to_string()),
                uart_port: Some(uart_port.clone()),
                prompt_verified: false,
                elapsed_ms: Some(0),
                reset_mode: Some(reset_mode.unwrap_or("none").to_string()),
                source: Some("mcp".to_string()),
            };
        }

        let started = Instant::now();
        let bridge = self.uart_bridge();
        let attached_baseline = bridge
            .as_ref()
            .filter(|b| b.is_attached(&uart_port))
            .and_then(|b| b.current_seq(&uart_port));

        if let Some(mode) = reset_mode {
            self.update_dfu_boot_status(|st| {
                st.message = format!("Resetting target via Firmata ({mode})");
                st.elapsed_ms = Some(started.elapsed().as_millis() as u64);
            });
            let rm = match mode {
                "cold" => ResetMode::Cold,
                "warm" => ResetMode::Warm,
                _ => ResetMode::Auto,
            };
            if let Err(error) = self
                .orchestrator
                .reset_target(&self.profile, rm, None)
                .await
            {
                let elapsed = started.elapsed().as_millis() as u64;
                let msg = format!("Firmata {mode} reset failed: {error:#}");
                self.update_dfu_boot_status(|st| {
                    st.active = false;
                    st.failed = true;
                    st.message = msg.clone();
                    st.elapsed_ms = Some(elapsed);
                });
                anyhow::bail!(msg);
            }
            tokio::time::sleep(Duration::from_millis(600)).await;
        }

        let transfers = usb_dfu::boot(&image_directory, |stage, message| {
            let s1 = stage + 1;
            self.update_dfu_boot_status(|st| {
                st.stage = s1;
                st.stage_name = usb_dfu::stage_name_for(s1).to_string();
                st.message = message;
                st.elapsed_ms = Some(started.elapsed().as_millis() as u64);
            });
        })
        .await;

        if let Err(error) = transfers {
            let elapsed = started.elapsed().as_millis() as u64;
            let msg = format!("{error:#}");
            self.update_dfu_boot_status(|st| {
                st.active = false;
                st.failed = true;
                st.message = msg.clone();
                st.elapsed_ms = Some(elapsed);
            });
            return Err(error);
        }

        let mut prompt_verified = false;
        let mut uart_excerpt = String::new();
        if verify_prompt {
            self.update_dfu_boot_status(|st| {
                st.message = format!("Transfers complete. Waiting for the U-Boot prompt on {uart_port}");
                st.elapsed_ms = Some(started.elapsed().as_millis() as u64);
            });
            let wait_res = if let (Some(b), Some(baseline)) = (bridge.as_ref().filter(|b| b.is_attached(&uart_port)), attached_baseline) {
                let deadline = Instant::now() + Duration::from_secs(prompt_timeout_s);
                let mut interrupted = false;
                let mut found = false;
                let mut out_bytes = Vec::new();
                while Instant::now() < deadline {
                    out_bytes = b.read_since(&uart_port, baseline);
                    let text = String::from_utf8_lossy(&out_bytes);
                    if text.lines().any(|line| line.trim_start().starts_with("=>")) {
                        found = true;
                        break;
                    }
                    if !interrupted && (text.contains("Hit any key") || text.contains("stop autoboot")) {
                        let _ = b.write_raw(&uart_port, b" ");
                        interrupted = true;
                    }
                    self.update_dfu_boot_status(|st| {
                        st.elapsed_ms = Some(started.elapsed().as_millis() as u64);
                    });
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                Ok((found, out_bytes))
            } else {
                let port_for_task = uart_port.clone();
                let timeout_dur = Duration::from_secs(prompt_timeout_s);
                let res = tokio::task::spawn_blocking(move || -> Result<(bool, Vec<u8>)> {
                    let mut port = serialport::new(&port_for_task, baud_rate)
                        .timeout(Duration::from_millis(100))
                        .open()?;
                    let _ = port.write_data_terminal_ready(true);
                    let _ = port.write_request_to_send(true);
                    let mut out = Vec::new();
                    let mut buf = [0u8; 256];
                    let mut interrupted = false;
                    let deadline = Instant::now() + timeout_dur;
                    while Instant::now() < deadline {
                        match port.read(&mut buf) {
                            Ok(0) => {}
                            Ok(n) => {
                                out.extend_from_slice(&buf[..n]);
                                let text = String::from_utf8_lossy(&out);
                                if text.lines().any(|line| line.trim_start().starts_with("=>")) {
                                    return Ok((true, out));
                                }
                                if !interrupted
                                    && (text.contains("Hit any key") || text.contains("stop autoboot"))
                                {
                                    let _ = port.write_all(b" ");
                                    let _ = port.flush();
                                    interrupted = true;
                                }
                            }
                            Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                            Err(e) => return Err(e.into()),
                        }
                    }
                    Ok((false, out))
                })
                .await?;
                if let (Ok((_, ref bytes)), Some(b)) = (&res, bridge.as_ref()) {
                    b.publish_traffic(&uart_port, "RX", bytes);
                }
                res
            };

            match wait_res {
                Ok((found, bytes)) => {
                    self.record_uart(&uart_port, "RX", &bytes);
                    uart_excerpt = String::from_utf8_lossy(&bytes).into_owned();
                    prompt_verified = found;
                    if !found {
                        let elapsed = started.elapsed().as_millis() as u64;
                        let msg = format!(
                            "All three DFU transfers completed, but no U-Boot prompt appeared on {uart_port} within {prompt_timeout_s}s"
                        );
                        self.update_dfu_boot_status(|st| {
                            st.active = false;
                            st.failed = true;
                            st.prompt_verified = false;
                            st.message = msg.clone();
                            st.elapsed_ms = Some(elapsed);
                        });
                        anyhow::bail!(msg);
                    }
                }
                Err(error) => {
                    let elapsed = started.elapsed().as_millis() as u64;
                    let msg = format!(
                        "All three DFU transfers completed, but failed to open {uart_port} for prompt verification: {error:#}"
                    );
                    self.update_dfu_boot_status(|st| {
                        st.active = false;
                        st.failed = true;
                        st.prompt_verified = false;
                        st.message = msg.clone();
                        st.elapsed_ms = Some(elapsed);
                    });
                    anyhow::bail!(msg);
                }
            }
        }

        let elapsed = started.elapsed().as_millis() as u64;
        let final_msg = if prompt_verified {
            format!("U-Boot prompt verified on {uart_port}")
        } else {
            "All three DFU transfers completed (prompt verification skipped)".to_string()
        };
        self.update_dfu_boot_status(|st| {
            st.active = false;
            st.failed = false;
            st.stage = 3;
            st.stage_name = usb_dfu::stage_name_for(3).to_string();
            st.prompt_verified = prompt_verified;
            st.message = final_msg;
            st.elapsed_ms = Some(elapsed);
        });

        let mut val = serde_json::to_value(self.dfu_boot_status())?;
        if !uart_excerpt.is_empty() {
            let tail = if uart_excerpt.len() > 2000 {
                &uart_excerpt[uart_excerpt.len() - 2000..]
            } else {
                &uart_excerpt
            };
            val["uart_tail"] = json!(tail);
        }
        Ok(val)
    }

    pub async fn logic_status_json(&self) -> Value {
        let defaults = resolve_logic_defaults(None, &self.profile);
        let last = self.logic_last_capture();
        match self.logic_client.status_probe().await {
            Ok((backend, active_url, app_info, devices)) => json!({
                "connected": true,
                "backend": backend.as_str(),
                "endpoint": active_url,
                "mcp_url": active_url,
                "app_info": app_info,
                "devices": devices.get("devices").cloned().unwrap_or(devices),
                "defaults": defaults,
                "last_capture": last,
            }),
            Err(e) => json!({
                "connected": false,
                "backend": defaults.backend,
                "endpoint": self.logic_client.url(),
                "mcp_url": self.logic_client.url(),
                "error": e.to_string(),
                "devices": [],
                "defaults": defaults,
                "last_capture": last,
            }),
        }
    }

    pub async fn logic_capture_run(&self, args: &Value) -> Result<Value> {
        let defaults = resolve_logic_defaults(Some(self.logic_client.url()), &self.profile);
        let mode_str = args.get("mode").and_then(Value::as_str).unwrap_or("timed");
        let mode = match mode_str {
            "manual" => LogicCaptureMode::Manual,
            "digital_trigger" | "trigger" => LogicCaptureMode::DigitalTrigger,
            _ => LogicCaptureMode::Timed,
        };
        let sample_rate_hz = args
            .get("sample_rate_hz")
            .and_then(Value::as_u64)
            .unwrap_or(defaults.sample_rate_hz);
        let duration_s = args
            .get("duration_s")
            .and_then(Value::as_f64)
            .unwrap_or(defaults.duration_s);
        let channels: Vec<u8> = args
            .get("channels")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_u64().map(|n| n as u8))
                    .collect()
            })
            .filter(|v: &Vec<u8>| !v.is_empty())
            .unwrap_or_else(|| {
                defaults
                    .channels
                    .iter()
                    .filter(|c| c.enabled)
                    .map(|c| c.channel)
                    .collect()
            });
        let trigger_channel = args
            .get("trigger_channel")
            .and_then(Value::as_u64)
            .map(|n| n as u8)
            .or(Some(defaults.scl_channel));
        let trigger_edge = match args
            .get("trigger_edge")
            .and_then(Value::as_str)
            .unwrap_or("falling")
        {
            "rising" => DigitalTriggerEdge::Rising,
            _ => DigitalTriggerEdge::Falling,
        };
        let device_id = args.get("device_id").and_then(Value::as_str);
        let decode_i2c = args
            .get("decode_i2c")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let export_raw = args
            .get("export_raw")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        let started = self
            .logic_client
            .start_capture(
                mode,
                sample_rate_hz,
                Some(duration_s),
                &channels,
                trigger_channel,
                Some(trigger_edge),
                device_id,
            )
            .await?;
        let capture_id = extract_capture_id(&started)
            .ok_or_else(|| anyhow::anyhow!("Logic 2 start_capture returned no capture_id: {}", started))?;

        if mode == LogicCaptureMode::Manual {
            let snap = LogicCaptureSnapshot {
                capture_id: capture_id.clone(),
                mode: mode_str.to_string(),
                sample_rate_hz,
                duration_s,
                channels: channels.clone(),
                traces: Vec::new(),
                i2c_transactions: Vec::new(),
                timestamp_ms: now_ms(),
                active: true,
            };
            self.set_logic_last_capture(snap.clone());
            return serde_json::to_value(&snap).map_err(Into::into);
        }

        let wait_timeout = (duration_s + 10.0).max(5.0);
        if let Err(e) = self
            .logic_client
            .wait_capture(&capture_id, Some(wait_timeout))
            .await
        {
            let _ = self.logic_client.stop_capture(&capture_id).await;
            let _ = self.logic_client.close_capture(&capture_id).await;
            return Err(e);
        }

        let snap = self
            .export_and_close_capture(
                &capture_id,
                mode_str,
                sample_rate_hz,
                duration_s,
                &channels,
                defaults.scl_channel,
                defaults.sda_channel,
                decode_i2c,
                export_raw,
                true,
            )
            .await?;
        self.set_logic_last_capture(snap.clone());
        serde_json::to_value(&snap).map_err(Into::into)
    }

    pub async fn logic_stop_and_export(&self, args: &Value) -> Result<Value> {
        let defaults = resolve_logic_defaults(Some(self.logic_client.url()), &self.profile);
        let last = self.logic_last_capture();
        let capture_id = args
            .get("capture_id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| last.as_ref().map(|s| s.capture_id.clone()))
            .ok_or_else(|| anyhow::anyhow!("No active capture_id to stop"))?;
        let decode_i2c = args
            .get("decode_i2c")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let export_raw = args
            .get("export_raw")
            .and_then(Value::as_bool)
            .unwrap_or(true);

        if let Err(e) = self.logic_client.stop_capture(&capture_id).await {
            let _ = self.logic_client.close_capture(&capture_id).await;
            return Err(e);
        }
        let _ = self.logic_client.wait_capture(&capture_id, Some(10.0)).await;

        let channels = last
            .as_ref()
            .map(|s| s.channels.clone())
            .unwrap_or_else(|| {
                defaults
                    .channels
                    .iter()
                    .filter(|c| c.enabled)
                    .map(|c| c.channel)
                    .collect()
            });
        let sample_rate_hz = last
            .as_ref()
            .map(|s| s.sample_rate_hz)
            .unwrap_or(defaults.sample_rate_hz);
        let duration_s = last.as_ref().map(|s| s.duration_s).unwrap_or(defaults.duration_s);

        let snap = self
            .export_and_close_capture(
                &capture_id,
                "manual",
                sample_rate_hz,
                duration_s,
                &channels,
                defaults.scl_channel,
                defaults.sda_channel,
                decode_i2c,
                export_raw,
                true,
            )
            .await?;
        self.set_logic_last_capture(snap.clone());
        serde_json::to_value(&snap).map_err(Into::into)
    }

    pub async fn logic_read_i2c_run(&self, args: &Value) -> Result<Value> {
        let defaults = resolve_logic_defaults(Some(self.logic_client.url()), &self.profile);
        let scl = args
            .get("scl_channel")
            .and_then(Value::as_u64)
            .map(|n| n as u8)
            .unwrap_or(defaults.scl_channel);
        let sda = args
            .get("sda_channel")
            .and_then(Value::as_u64)
            .map(|n| n as u8)
            .unwrap_or(defaults.sda_channel);
        let include_traces = args
            .get("include_traces")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        if let Some(cid) = args.get("capture_id").and_then(Value::as_str) {
            let channels: Vec<u8> = defaults
                .channels
                .iter()
                .filter(|c| c.enabled)
                .map(|c| c.channel)
                .collect();
            let snap = self
                .export_and_close_capture(
                    cid,
                    "existing",
                    defaults.sample_rate_hz,
                    defaults.duration_s,
                    &channels,
                    scl,
                    sda,
                    true,
                    include_traces,
                    false,
                )
                .await?;
            self.set_logic_last_capture(snap.clone());
            return Ok(json!({
                "capture_id": snap.capture_id,
                "scl_channel": scl,
                "sda_channel": sda,
                "count": snap.i2c_transactions.len(),
                "transactions": snap.i2c_transactions,
                "traces": if include_traces { json!(snap.traces) } else { json!([]) },
            }));
        }

        let mut cap_args = args.clone();
        if !cap_args.is_object() {
            cap_args = json!({});
        }
        cap_args["decode_i2c"] = json!(true);
        cap_args["export_raw"] = json!(include_traces);
        let snap_val = self.logic_capture_run(&cap_args).await?;
        let txs = snap_val
            .get("i2c_transactions")
            .cloned()
            .unwrap_or_else(|| json!([]));
        let count = txs.as_array().map(|a| a.len()).unwrap_or(0);
        Ok(json!({
            "capture_id": snap_val["capture_id"],
            "scl_channel": scl,
            "sda_channel": sda,
            "count": count,
            "transactions": txs,
            "traces": if include_traces { snap_val["traces"].clone() } else { json!([]) },
        }))
    }

    #[allow(clippy::too_many_arguments)]
    async fn export_and_close_capture(
        &self,
        capture_id: &str,
        mode: &str,
        sample_rate_hz: u64,
        duration_s: f64,
        channels: &[u8],
        scl_channel: u8,
        sda_channel: u8,
        decode_i2c: bool,
        export_raw: bool,
        close_after: bool,
    ) -> Result<LogicCaptureSnapshot> {
        let defaults = resolve_logic_defaults(Some(self.logic_client.url()), &self.profile);
        let labels: Vec<(u8, String)> = defaults
            .channels
            .iter()
            .map(|c| (c.channel, c.label.clone()))
            .collect();

        let export_dir = make_temp_export_dir("logic_export")?;
        let mut i2c_transactions = Vec::new();
        let mut traces = Vec::new();

        if decode_i2c {
            let ana = self
                .logic_client
                .add_analyzer(
                    capture_id,
                    "I2C",
                    Some("AI_HIL_I2C"),
                    json!({
                        "SCL": scl_channel,
                        "SDA": sda_channel,
                    }),
                )
                .await;
            if let Ok(ana_val) = ana {
                if let Some(ana_id) = extract_analyzer_id(&ana_val) {
                    let i2c_csv_path = export_dir.join("i2c_table.csv");
                    if self
                        .logic_client
                        .export_data_table_csv(
                            capture_id,
                            i2c_csv_path.to_string_lossy().as_ref(),
                            &[ana_id.clone()],
                        )
                        .await
                        .is_ok()
                    {
                        if let Ok(csv_text) = std::fs::read_to_string(&i2c_csv_path) {
                            if let Ok(parsed) = parse_i2c_data_table_csv(&csv_text) {
                                i2c_transactions = parsed;
                            }
                        }
                    }
                    let _ = self.logic_client.remove_analyzer(capture_id, &ana_id).await;
                }
            }
        }

        if export_raw {
            let raw_dir = export_dir.join("raw");
            let _ = std::fs::create_dir_all(&raw_dir);
            if self
                .logic_client
                .export_raw_data_csv(
                    capture_id,
                    raw_dir.to_string_lossy().as_ref(),
                    channels,
                )
                .await
                .is_ok()
            {
                if let Some(csv_file) = find_first_csv_in_dir(&raw_dir) {
                    if let Ok(csv_text) = std::fs::read_to_string(&csv_file) {
                        if let Ok(parsed) = parse_raw_digital_csv(&csv_text, &labels) {
                            traces = parsed;
                        }
                    }
                }
            }
        }

        if close_after {
            let _ = self.logic_client.close_capture(capture_id).await;
        }
        let _ = std::fs::remove_dir_all(&export_dir);

        Ok(LogicCaptureSnapshot {
            capture_id: capture_id.to_string(),
            mode: mode.to_string(),
            sample_rate_hz,
            duration_s,
            channels: channels.to_vec(),
            traces,
            i2c_transactions,
            timestamp_ms: now_ms(),
            active: false,
        })
    }
}

pub async fn run_stdio(profile: BoardProfile, registry: Arc<PluginRegistry>) -> Result<()> {
    run_stdio_with_logic_url(profile, registry, None).await
}

pub async fn run_stdio_with_logic_url(
    profile: BoardProfile,
    registry: Arc<PluginRegistry>,
    logic_url: Option<String>,
) -> Result<()> {
    let server = McpServer::with_logic_url(profile, registry, logic_url);
    let stdin = BufReader::new(tokio::io::stdin());
    let mut stdout = tokio::io::stdout();
    let mut lines = stdin.lines();

    while let Some(line) = lines.next_line().await? {
        if let Some(resp) = server.handle_jsonrpc_line(&line, "mcp-stdio").await {
            let mut out = serde_json::to_string(&resp)?;
            out.push('\n');
            stdout.write_all(out.as_bytes()).await?;
            stdout.flush().await?;
        }
    }

    Ok(())
}

fn resolve_uart_port(args: &Value, profile: &BoardProfile) -> String {
    if let Some(p) = args.get("port").and_then(Value::as_str) {
        return p.to_string();
    }
    if let Some(main) = profile
        .uarts
        .iter()
        .find(|u| u.role.as_deref().is_some_and(|r| r.eq_ignore_ascii_case("main")))
        .or_else(|| profile.uarts.first())
    {
        return main.port.clone();
    }
    profile
        .observers
        .iter()
        .find(|o| o.plugin == "uart_banner")
        .and_then(|o| o.config.get("port").and_then(Value::as_str))
        .unwrap_or("COM9")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt};
    use tokio::net::TcpListener;

    async fn spawn_mock_logic2_server() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut reader = BufReader::new(&mut sock);
                    let mut content_len = 0usize;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
                        if trimmed.is_empty() {
                            break;
                        }
                        if let Some((k, v)) = trimmed.split_once(':') {
                            if k.eq_ignore_ascii_case("content-length") {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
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
                                "serverInfo": { "name": "Mock Logic 2", "version": "2.4.0" }
                            }
                        }),
                        "tools/call" => {
                            let tool_name = req["params"]["name"].as_str().unwrap_or("");
                            let args = &req["params"]["arguments"];
                            let payload = match tool_name {
                                "get_devices" => json!({
                                    "devices": [{ "device_id": "CLONE-24M-8CH", "device_type": "Logic 8", "is_simulation": false }]
                                }),
                                "start_capture" => json!({
                                    "capture_id": "cap_mcp_1",
                                    "capture_mode": args["capture_mode"]
                                }),
                                "wait_capture" | "stop_capture" | "close_capture" | "remove_analyzer" => {
                                    json!({ "ok": true })
                                }
                                "add_analyzer" => json!({ "analyzer_id": "ana_i2c" }),
                                "export_data_table_csv" => {
                                    let fp = args["filepath"].as_str().unwrap();
                                    std::fs::write(
                                        fp,
                                        "name,type,start_time,duration,ack,address,read,data\nI2C,start,0.001,0.00001,,,,\nI2C,address,0.00101,0.00002,true,0x48,false,\nI2C,data,0.00103,0.00002,true,,,0xA5\nI2C,stop,0.00105,0.00001,,,,\n",
                                    ).unwrap();
                                    json!({ "exported": true })
                                }
                                "export_raw_data_csv" => {
                                    let dir = args["directory"].as_str().unwrap();
                                    std::fs::create_dir_all(dir).unwrap();
                                    std::fs::write(
                                        Path::new(dir).join("digital.csv"),
                                        "Time [s],Channel 0,Channel 1,Channel 2,Channel 3\n0.0000,1,1,0,1\n0.0001,0,1,1,1\n0.0002,1,0,1,0\n",
                                    ).unwrap();
                                    json!({ "exported": true })
                                }
                                _ => json!({}),
                            };
                            json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": { "content": [{ "type": "text", "text": payload.to_string() }] }
                            })
                        }
                        _ => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Method not found" } }),
                    };

                    let body = rpc_resp.to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nMcp-Session-Id: sess-mcp\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        format!("http://{}", addr)
    }

    fn test_profile() -> BoardProfile {
        BoardProfile {
            id: "am62x_sk".to_string(),
            display_name: "Test AM62x-SK".to_string(),
            soc: "AM62X".to_string(),
            probe: None,
            observers: vec![],
            reset_chain: vec![],
            uarts: vec![],
            logic: None,
        }
    }

    #[tokio::test]
    async fn mcp_logic_tools_work_with_mock_logic2() {
        let url = spawn_mock_logic2_server().await;
        let server = McpServer::with_logic_url(test_profile(), Arc::new(PluginRegistry::new()), Some(url));

        let list = server.handle_request("tools/list", &Value::Null, "test").await.unwrap();
        let names: Vec<&str> = list["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(names.contains(&"logic_status"));
        assert!(names.contains(&"logic_capture"));
        assert!(names.contains(&"logic_read_i2c"));

        let st = server.logic_status_json().await;
        assert_eq!(st["connected"], true);
        assert_eq!(st["devices"][0]["device_id"], "CLONE-24M-8CH");

        let cap = server
            .logic_capture_run(&json!({ "mode": "timed" }))
            .await
            .unwrap();
        assert_eq!(cap["capture_id"], "cap_mcp_1");
        assert_eq!(cap["i2c_transactions"].as_array().unwrap().len(), 1);
        assert_eq!(cap["i2c_transactions"][0]["address"], "0x48");
        assert!(!cap["traces"].as_array().unwrap().is_empty());

        let i2c = server
            .logic_read_i2c_run(&json!({ "mode": "digital_trigger", "trigger_channel": 0, "trigger_edge": "falling" }))
            .await
            .unwrap();
        assert_eq!(i2c["count"], 1);
        assert_eq!(i2c["transactions"][0]["data_hex"][0], "0xA5");
    }

    #[tokio::test]
    async fn mcp_lists_and_validates_usb_dfu_tools() {
        let server = McpServer::new(test_profile(), Arc::new(PluginRegistry::new()));
        let list = server
            .handle_request("tools/list", &Value::Null, "test")
            .await
            .unwrap();
        let names: Vec<&str> = list["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert!(names.contains(&"boot_usb_dfu"));
        assert!(names.contains(&"usb_dfu_status"));

        let st = server.usb_dfu_status_json(&json!({})).await;
        assert_eq!(st["active"], false);
        assert_eq!(st["failed"], false);
        assert_eq!(st["stage"], 0);

        // Relative paths must be rejected before starting a DFU transfer.
        let err = server
            .boot_usb_dfu_run(&json!({ "image_directory": "relative/path" }))
            .await
            .unwrap_err();
        assert!(err.to_string().contains("absolute path"));
    }
}
