use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use hil_core::{PluginRegistry, ResetOrchestrator};
use hil_mcp::McpServer;
use serde::Deserialize;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;

struct AppState {
    mcp: Arc<McpServer>,
    bind_addr: String,
    busy: Mutex<()>,
}

#[derive(Deserialize)]
struct GuiToolReq {
    tool: String,
    #[serde(default)]
    arguments: Value,
}

pub async fn run_server(
    profile_path: PathBuf,
    bind_addr: String,
    registry: Arc<PluginRegistry>,
) -> Result<()> {
    let profile = ResetOrchestrator::load_board_profile(&profile_path)?;
    let mcp = Arc::new(McpServer::new(profile, registry));

    let state = Arc::new(AppState {
        mcp,
        bind_addr: bind_addr.clone(),
        busy: Mutex::new(()),
    });

    let listener = TcpListener::bind(&bind_addr).await?;
    println!("ai-hil GUI + MCP server listening on http://{}", bind_addr);
    println!("MCP HTTP endpoint: http://{}/mcp", bind_addr);

    loop {
        let (stream, _) = listener.accept().await?;
        let st = state.clone();
        tokio::spawn(async move {
            if let Err(e) = handle_conn(stream, st).await {
                eprintln!("HTTP error: {}", e);
            }
        });
    }
}

async fn handle_conn(mut stream: TcpStream, state: Arc<AppState>) -> Result<()> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    let header_end = loop {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > 32768 {
            return Ok(());
        }
    };

    let header_str = String::from_utf8_lossy(&buf[..header_end]);
    let content_len: usize = header_str
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            if k.eq_ignore_ascii_case("Content-Length") {
                v.trim().parse().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);

    while buf.len() < header_end + content_len {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }

    let req_head = String::from_utf8_lossy(&buf[..header_end]);
    let request_line = req_head.lines().next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/");
    let body_bytes = &buf[header_end..buf.len().min(header_end + content_len)];
    let body = String::from_utf8_lossy(body_bytes);

    let (status, content_type, resp_body) = match (method, path) {
        ("GET", "/") => ("200 OK", "text/html; charset=utf-8", INDEX_HTML.to_string()),
        ("POST", "/mcp") => {
            let _lock = state.busy.lock().await;
            match state.mcp.handle_jsonrpc_line(&body, "mcp-http").await {
                Some(resp) => ("200 OK", "application/json", resp.to_string()),
                None => ("204 No Content", "application/json", String::new()),
            }
        }
        ("GET", "/api/status") => {
            let ports: Vec<String> = serialport::available_ports()
                .unwrap_or_default()
                .into_iter()
                .map(|p| format!("{} ({:?})", p.port_name, p.port_type))
                .collect();
            let tools = state
                .mcp
                .handle_request("tools/list", &Value::Null, "gui")
                .await
                .unwrap_or_default();
            let json = serde_json::json!({
                "board": state.mcp.profile,
                "mcp_endpoint": format!("http://{}/mcp", state.bind_addr),
                "ports": ports,
                "tools": tools.get("tools").cloned().unwrap_or(Value::Array(vec![])),
                "tool_logs": state.mcp.tool_logs(),
                "uart_events": state.mcp.uart_events(),
            });
            ("200 OK", "application/json", json.to_string())
        }
        ("POST", "/api/tool") => {
            let _lock = state.busy.lock().await;
            let req: GuiToolReq = match serde_json::from_str(&body) {
                Ok(r) => r,
                Err(e) => {
                    return write_http(
                        &mut stream,
                        "400 Bad Request",
                        "application/json",
                        &serde_json::json!({"ok":false,"error":e.to_string()}).to_string(),
                    )
                    .await;
                }
            };
            match state
                .mcp
                .invoke_tool_logged("gui", &req.tool, &req.arguments)
                .await
            {
                Ok(r) => (
                    "200 OK",
                    "application/json",
                    serde_json::json!({"ok":true,"result":r}).to_string(),
                ),
                Err(e) => (
                    "500 Internal Server Error",
                    "application/json",
                    serde_json::json!({"ok":false,"error":e.to_string()}).to_string(),
                ),
            }
        }
        _ => ("404 Not Found", "text/plain", "Not Found".to_string()),
    };

    write_http(&mut stream, status, content_type, &resp_body).await
}

async fn write_http(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    resp_body: &str,
) -> Result<()> {
    let header = format!(
        "HTTP/1.1 {}\r\nAccess-Control-Allow-Origin: *\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        status,
        content_type,
        resp_body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(resp_body.as_bytes()).await?;
    stream.flush().await?;
    Ok(())
}

const INDEX_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>ai-hil-harness · MCP &amp; UART Console</title>
<style>
  :root { color-scheme: dark; --bg: #0f172a; --card: #1e293b; --text: #e2e8f0; --muted: #94a3b8; --ok: #10b981; --err: #ef4444; --tx: #38bdf8; --rx: #34d399; }
  body { font-family: system-ui, sans-serif; background: var(--bg); color: var(--text); margin: 0; padding: 20px; }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; max-width: 1280px; margin: 0 auto; }
  .card { background: var(--card); border-radius: 10px; padding: 16px; border: 1px solid #334155; }
  .full { grid-column: 1 / -1; }
  h1 { margin: 0 0 6px; font-size: 20px; }
  h2 { margin: 0 0 10px; font-size: 13px; text-transform: uppercase; letter-spacing: .05em; color: var(--muted); }
  button { background: #2563eb; color: #fff; border: 0; border-radius: 6px; padding: 7px 12px; cursor: pointer; font-weight: 600; margin: 3px 6px 3px 0; font-size: 12px; }
  button.warn { background: #d97706; }
  button.cold { background: #dc2626; }
  button.sec { background: #475569; }
  input, select { background: #020617; color: var(--text); border: 1px solid #334155; border-radius: 6px; padding: 6px 8px; font-size: 12px; }
  pre { background: #020617; padding: 10px; border-radius: 6px; overflow: auto; max-height: 240px; font-size: 12px; line-height: 1.45; margin: 8px 0 0; }
  .pill { display: inline-block; padding: 2px 8px; border-radius: 999px; font-size: 11px; font-weight: 600; }
  .ok { background: rgba(16,185,129,.2); color: var(--ok); }
  .err { background: rgba(239,68,68,.2); color: var(--err); }
  .src { background: rgba(56,189,248,.18); color: var(--tx); }
  table { width: 100%; border-collapse: collapse; font-size: 12px; }
  th, td { text-align: left; padding: 6px 8px; border-bottom: 1px solid #334155; vertical-align: top; }
  th { color: var(--muted); font-weight: 600; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; }
  .tx { color: var(--tx); }
  .rx { color: var(--rx); }
</style>
</head>
<body>
<div class="grid">
  <div class="card full">
    <h1>ai-hil-harness · MCP Server &amp; Hardware Monitor</h1>
    <div id="boardMeta" style="color: var(--muted); font-size: 13px;">Loading...</div>
  </div>

  <div class="card">
    <h2>MCP Controls &amp; Reset Sequences</h2>
    <div>
      <button onclick="callTool('reset_target', {mode:'warm'})">Warm Reset (D2)</button>
      <button class="cold" onclick="callTool('reset_target', {mode:'cold'})">Cold Reset (D3)</button>
      <button class="warn" onclick="callTool('reset_target', {mode:'auto'})">Auto Escalate</button>
      <button class="sec" onclick="callTool('xds110_reset', {action:'toggle', delay_ms:100})">XDS110 nRESET</button>
    </div>
    <div style="margin-top:10px; display:flex; gap:6px; flex-wrap:wrap; align-items:center;">
      <input id="uartPort" value="COM9" style="width:70px;" title="COM port">
      <input id="uartTx" placeholder="Send UART text..." style="flex:1; min-width:160px;">
      <button class="sec" onclick="sendUart()">Write UART</button>
      <button class="sec" onclick="readUart()">Read UART (1.5s)</button>
    </div>
    <h2 style="margin-top:14px;">Available MCP Tools</h2>
    <div id="toolsList" style="font-size:12px; color:var(--muted);"></div>
  </div>

  <div class="card">
    <h2>Connected COM Ports (Non-Locking)</h2>
    <pre id="portsOut">Scanning...</pre>
  </div>

  <div class="card full">
    <h2>UART Serial Monitor (AI &amp; GUI TX/RX)</h2>
    <pre id="uartMonitor" class="mono">(no UART traffic yet)</pre>
  </div>

  <div class="card full">
    <h2>Session Tool Invocation Log</h2>
    <div style="max-height: 320px; overflow: auto;">
      <table>
        <thead>
          <tr><th>#</th><th>Time</th><th>Source</th><th>Tool</th><th>Params</th><th>Result</th><th>ms</th></tr>
        </thead>
        <tbody id="toolLogsBody"></tbody>
      </table>
    </div>
  </div>
</div>
<script>
function fmtTime(ms) {
  return new Date(ms).toLocaleTimeString();
}
function esc(s) {
  return String(s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;');
}
async function refresh() {
  const r = await fetch('/api/status');
  const d = await r.json();
  document.getElementById('boardMeta').innerHTML =
    `${esc(d.board.display_name)} (<code>${esc(d.board.id)}</code>) · SoC: ${esc(d.board.soc)} · MCP HTTP: <code>${esc(d.mcp_endpoint)}</code>`;
  document.getElementById('portsOut').textContent = d.ports.length ? d.ports.join('\n') : 'No COM ports detected';
  document.getElementById('toolsList').innerHTML = (d.tools || []).map(t =>
    `<div style="margin-bottom:4px;"><code>${esc(t.name)}</code> — ${esc(t.description)}</div>`
  ).join('');

  const uartEl = document.getElementById('uartMonitor');
  if (!d.uart_events.length) {
    uartEl.textContent = '(no UART TX/RX recorded yet — ports stay unlocked until read_uart/write_uart is called)';
  } else {
    uartEl.innerHTML = d.uart_events.map(ev => {
      const cls = ev.direction === 'TX' ? 'tx' : 'rx';
      const arrow = ev.direction === 'TX' ? '>>' : '<<';
      return `<div class="${cls}">[${fmtTime(ev.timestamp_ms)}] ${esc(ev.port)} ${arrow} (${ev.bytes}B) ${esc(ev.text)}</div>`;
    }).join('');
    uartEl.scrollTop = uartEl.scrollHeight;
  }

  const tbody = document.getElementById('toolLogsBody');
  const logs = [...(d.tool_logs || [])].reverse();
  tbody.innerHTML = logs.map(l => `
    <tr>
      <td>${l.id}</td>
      <td>${fmtTime(l.timestamp_ms)}</td>
      <td><span class="pill src">${esc(l.source)}</span></td>
      <td class="mono">${esc(l.tool)}</td>
      <td class="mono">${esc(JSON.stringify(l.params))}</td>
      <td class="mono"><span class="pill ${l.ok ? 'ok' : 'err'}">${l.ok ? 'OK' : 'ERR'}</span> ${esc(JSON.stringify(l.result))}</td>
      <td>${l.duration_ms}</td>
    </tr>
  `).join('');
}
async function callTool(tool, arguments) {
  await fetch('/api/tool', { method: 'POST', body: JSON.stringify({ tool, arguments }) });
  await refresh();
}
async function sendUart() {
  const port = document.getElementById('uartPort').value || 'COM9';
  const data = document.getElementById('uartTx').value;
  if (!data) return;
  await callTool('write_uart', { port, data, append_newline: true, read_ms: 500 });
  document.getElementById('uartTx').value = '';
}
async function readUart() {
  const port = document.getElementById('uartPort').value || 'COM9';
  await callTool('read_uart', { port, duration_ms: 1500 });
}
refresh();
setInterval(refresh, 800);
</script>
</body>
</html>
"#;
