use std::io::{Read, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use hil_core::{PluginRegistry, ResetOrchestrator};
use hil_proto::{BoardProfile, ResetMode};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[derive(Debug, Deserialize)]
struct JsonRpcReq {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

pub async fn run_stdio(
    profile: BoardProfile,
    registry: Arc<PluginRegistry>,
) -> Result<()> {
    let orchestrator = Arc::new(ResetOrchestrator::new(registry.clone()));
    let stdin = BufReader::new(tokio::io::stdin());
    let mut stdout = tokio::io::stdout();
    let mut lines = stdin.lines();

    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: JsonRpcReq = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": format!("Parse error: {}", e) }
                });
                write_msg(&mut stdout, &err_resp).await?;
                continue;
            }
        };

        // Notifications have no id and expect no response.
        let Some(id) = req.id.clone() else {
            continue;
        };

        let resp = match handle_request(&req.method, &req.params, &profile, &registry, &orchestrator).await {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(e) => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32000, "message": e.to_string() }
            }),
        };
        write_msg(&mut stdout, &resp).await?;
    }

    Ok(())
}

async fn write_msg(stdout: &mut tokio::io::Stdout, msg: &Value) -> Result<()> {
    let mut line = serde_json::to_string(msg)?;
    line.push('\n');
    stdout.write_all(line.as_bytes()).await?;
    stdout.flush().await?;
    Ok(())
}

async fn handle_request(
    method: &str,
    params: &Value,
    profile: &BoardProfile,
    registry: &PluginRegistry,
    orchestrator: &ResetOrchestrator,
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
            call_tool(name, &args, profile, registry, orchestrator).await
        }
        "resources/list" => Ok(json!({
            "resources": [
                {
                    "uri": "hil://board/profile",
                    "name": format!("{} ({})", profile.display_name, profile.id),
                    "mimeType": "application/json"
                }
            ]
        })),
        "resources/read" => {
            let uri = params
                .get("uri")
                .and_then(Value::as_str)
                .unwrap_or("");
            if uri == "hil://board/profile" {
                Ok(json!({
                    "contents": [{
                        "uri": uri,
                        "mimeType": "application/json",
                        "text": serde_json::to_string_pretty(profile)?
                    }]
                }))
            } else {
                Err(anyhow::anyhow!("Unknown resource URI: {}", uri))
            }
        }
        other => Err(anyhow::anyhow!("Method not found: {}", other)),
    }
}

async fn call_tool(
    name: &str,
    args: &Value,
    profile: &BoardProfile,
    registry: &PluginRegistry,
    orchestrator: &ResetOrchestrator,
) -> Result<Value> {
    let text = match name {
        "reset_target" => {
            let mode = match args.get("mode").and_then(Value::as_str).unwrap_or("auto") {
                "warm" => ResetMode::Warm,
                "cold" => ResetMode::Cold,
                _ => ResetMode::Auto,
            };
            let plugin = args.get("plugin").and_then(Value::as_str);
            let res = orchestrator.reset_target(profile, mode, plugin).await?;
            serde_json::to_string_pretty(&res)?
        }
        "list_ports" => {
            let ports: Vec<String> = serialport::available_ports()?
                .into_iter()
                .map(|p| format!("{} ({:?})", p.port_name, p.port_type))
                .collect();
            serde_json::to_string_pretty(&ports)?
        }
        "list_plugins" => {
            let out = json!({
                "reset": registry.list_resets(),
                "probe": registry.list_probes(),
                "observer": registry.list_observers(),
            });
            serde_json::to_string_pretty(&out)?
        }
        "get_board_profile" => serde_json::to_string_pretty(profile)?,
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
            format!("xds110reset -a {} -d {} succeeded", action, delay_ms)
        }
        "read_uart" => {
            let port_name = resolve_uart_port(args, profile);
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
            serde_json::to_string_pretty(&json!({
                "bytes": captured.len(),
                "text": String::from_utf8_lossy(&captured),
            }))?
        }
        "write_uart" => {
            let port_name = resolve_uart_port(args, profile);
            let baud = args.get("baud_rate").and_then(Value::as_u64).unwrap_or(115200) as u32;
            let data = args
                .get("data")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("Missing 'data' argument"))?
                .to_string();
            let append_nl = args.get("append_newline").and_then(Value::as_bool).unwrap_or(true);
            let read_ms = args.get("read_ms").and_then(Value::as_u64).unwrap_or(500);
            let captured = tokio::task::spawn_blocking(move || -> Result<Vec<u8>> {
                let mut port = serialport::new(&port_name, baud)
                    .timeout(Duration::from_millis(100))
                    .open()?;
                let _ = port.write_data_terminal_ready(true);
                let _ = port.write_request_to_send(true);
                port.write_all(data.as_bytes())?;
                if append_nl {
                    port.write_all(b"\r\n")?;
                }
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
            serde_json::to_string_pretty(&json!({
                "written": true,
                "response_bytes": captured.len(),
                "response_text": String::from_utf8_lossy(&captured),
            }))?
        }
        other => return Err(anyhow::anyhow!("Unknown tool: {}", other)),
    };

    Ok(json!({
        "content": [{ "type": "text", "text": text }]
    }))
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
