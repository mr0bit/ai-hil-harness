use std::collections::VecDeque;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use hil_core::{PluginRegistry, ResetOrchestrator};
use hil_proto::{BoardProfile, ResetMode};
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

pub struct McpServer {
    pub profile: BoardProfile,
    pub registry: Arc<PluginRegistry>,
    pub orchestrator: Arc<ResetOrchestrator>,
    tool_logs: Mutex<VecDeque<ToolLogEntry>>,
    uart_events: Mutex<VecDeque<UartTrafficEntry>>,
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
        let orchestrator = Arc::new(ResetOrchestrator::new(registry.clone()));
        Self {
            profile,
            registry,
            orchestrator,
            tool_logs: Mutex::new(VecDeque::with_capacity(MAX_TOOL_LOGS)),
            uart_events: Mutex::new(VecDeque::with_capacity(MAX_UART_EVENTS)),
            next_id: Mutex::new(1),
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

    fn record_uart(&self, port: &str, direction: &str, data: &[u8]) {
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

    fn record_tool_log(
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
            other => Err(anyhow::anyhow!("Unknown tool: {}", other)),
        }
    }
}

pub async fn run_stdio(profile: BoardProfile, registry: Arc<PluginRegistry>) -> Result<()> {
    let server = McpServer::new(profile, registry);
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
    profile
        .observers
        .iter()
        .find(|o| o.plugin == "uart_banner")
        .and_then(|o| o.config.get("port").and_then(Value::as_str))
        .unwrap_or("COM9")
        .to_string()
}
