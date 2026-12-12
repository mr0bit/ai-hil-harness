use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use anyhow::Result;
use hil_core::{PluginRegistry, ResetOrchestrator};
use hil_proto::{BoardProfile, ResetMode, ResetResult};
use serde::Deserialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;

const MAX_LOG_LINES: usize = 500;

struct AppState {
    profile: BoardProfile,
    orchestrator: Arc<ResetOrchestrator>,
    uart_port: String,
    uart_baud: u32,
    uart_lines: Arc<StdMutex<VecDeque<String>>>,
    uart_running: Arc<AtomicBool>,
    last_result: Mutex<Option<ResetResult>>,
    last_error: Mutex<Option<String>>,
    busy: Mutex<()>,
}

#[derive(Deserialize)]
struct ResetReq {
    mode: String,
    plugin: Option<String>,
}

impl AppState {
    fn start_uart(&self) -> Result<()> {
        if self.uart_running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let port_name = self.uart_port.clone();
        let baud = self.uart_baud;
        let lines = self.uart_lines.clone();
        let running = self.uart_running.clone();

        let mut port = match serialport::new(&port_name, baud)
            .timeout(Duration::from_millis(100))
            .open()
        {
            Ok(p) => p,
            Err(e) => {
                running.store(false, Ordering::SeqCst);
                return Err(anyhow::anyhow!("Failed to open {}: {}", port_name, e));
            }
        };

        std::thread::spawn(move || {
            let mut raw = [0u8; 256];
            let mut pending = String::new();
            while running.load(Ordering::SeqCst) {
                match std::io::Read::read(&mut port, &mut raw) {
                    Ok(0) => {}
                    Ok(n) => {
                        let text = String::from_utf8_lossy(&raw[..n]);
                        for ch in text.chars() {
                            if ch == '\n' {
                                let clean = pending.trim_end_matches('\r').to_string();
                                pending.clear();
                                push_line(&lines, clean);
                            } else if ch != '\r' {
                                pending.push(ch);
                            }
                        }
                        if !pending.is_empty() {
                            push_line(&lines, std::mem::take(&mut pending));
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => {
                        if !pending.is_empty() {
                            push_line(&lines, std::mem::take(&mut pending));
                        }
                    }
                    Err(_) => break,
                }
            }
            running.store(false, Ordering::SeqCst);
        });
        Ok(())
    }

    fn stop_uart(&self) {
        self.uart_running.store(false, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(120));
    }
}

fn push_line(lines: &Arc<StdMutex<VecDeque<String>>>, line: String) {
    if let Ok(mut guard) = lines.lock() {
        if guard.len() >= MAX_LOG_LINES {
            guard.pop_front();
        }
        guard.push_back(line);
    }
}

pub async fn run_server(
    profile_path: PathBuf,
    bind_addr: String,
    registry: Arc<PluginRegistry>,
) -> Result<()> {
    let profile = ResetOrchestrator::load_board_profile(&profile_path)?;
    let (uart_port, uart_baud) = profile
        .observers
        .iter()
        .find(|o| o.plugin == "uart_banner")
        .map(|o| {
            let port = o
                .config
                .get("port")
                .and_then(|v| v.as_str())
                .unwrap_or("COM9")
                .to_string();
            let baud = o
                .config
                .get("baud_rate")
                .and_then(|v| v.as_u64())
                .unwrap_or(115200) as u32;
            (port, baud)
        })
        .unwrap_or_else(|| ("COM9".to_string(), 115200));

    let uart_auto_attach = profile
        .observers
        .iter()
        .any(|o| o.plugin == "uart_banner" && o.enabled && o.primary);

    let state = Arc::new(AppState {
        profile,
        orchestrator: Arc::new(ResetOrchestrator::new(registry)),
        uart_port,
        uart_baud,
        uart_lines: Arc::new(StdMutex::new(VecDeque::with_capacity(MAX_LOG_LINES))),
        uart_running: Arc::new(AtomicBool::new(false)),
        last_result: Mutex::new(None),
        last_error: Mutex::new(None),
        busy: Mutex::new(()),
    });

    if uart_auto_attach {
        if let Err(e) = state.start_uart() {
            *state.last_error.lock().await = Some(e.to_string());
        }
    }

    let listener = TcpListener::bind(&bind_addr).await?;
    println!("ai-hil web console listening on http://{}", bind_addr);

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
        ("GET", "/api/status") => {
            let ports: Vec<String> = serialport::available_ports()
                .unwrap_or_default()
                .into_iter()
                .map(|p| format!("{} ({:?})", p.port_name, p.port_type))
                .collect();
            let uart_lines: Vec<String> = state
                .uart_lines
                .lock()
                .map(|g| g.iter().cloned().collect())
                .unwrap_or_default();
            let json = serde_json::json!({
                "board": state.profile,
                "ports": ports,
                "uart_port": state.uart_port,
                "uart_attached": state.uart_running.load(Ordering::SeqCst),
                "uart_lines": uart_lines,
                "last_result": *state.last_result.lock().await,
                "last_error": *state.last_error.lock().await,
            });
            ("200 OK", "application/json", json.to_string())
        }
        ("POST", "/api/uart/release") => {
            state.stop_uart();
            ("200 OK", "application/json", r#"{"ok":true}"#.to_string())
        }
        ("POST", "/api/uart/acquire") => {
            let res = state.start_uart();
            match res {
                Ok(()) => {
                    *state.last_error.lock().await = None;
                    ("200 OK", "application/json", r#"{"ok":true}"#.to_string())
                }
                Err(e) => {
                    *state.last_error.lock().await = Some(e.to_string());
                    (
                        "500 Internal Server Error",
                        "application/json",
                        serde_json::json!({"ok":false,"error":e.to_string()}).to_string(),
                    )
                }
            }
        }
        ("POST", "/api/reset") => {
            let _lock = state.busy.lock().await;
            let parsed: ResetReq = serde_json::from_str(&body).unwrap_or(ResetReq {
                mode: "auto".to_string(),
                plugin: None,
            });
            let mode = match parsed.mode.as_str() {
                "warm" => ResetMode::Warm,
                "cold" => ResetMode::Cold,
                _ => ResetMode::Auto,
            };
            let was_running = state.uart_running.load(Ordering::SeqCst);
            if was_running {
                state.stop_uart();
            }
            let res = state
                .orchestrator
                .reset_target(&state.profile, mode, parsed.plugin.as_deref())
                .await;
            if was_running {
                let _ = state.start_uart();
            }
            match res {
                Ok(r) => {
                    for line in &r.observer.tail {
                        push_line(&state.uart_lines, line.clone());
                    }
                    *state.last_error.lock().await = None;
                    *state.last_result.lock().await = Some(r.clone());
                    (
                        "200 OK",
                        "application/json",
                        serde_json::json!({"ok":true,"result":r}).to_string(),
                    )
                }
                Err(e) => {
                    *state.last_error.lock().await = Some(e.to_string());
                    (
                        "500 Internal Server Error",
                        "application/json",
                        serde_json::json!({"ok":false,"error":e.to_string()}).to_string(),
                    )
                }
            }
        }
        ("POST", "/api/xds110-reset") => {
            let _lock = state.busy.lock().await;
            let out = tokio::process::Command::new(
                r"C:\ti\ccs2031\ccs\ccs_base\common\uscif\xds110\xds110reset.exe",
            )
            .args(["-a", "toggle", "-d", "100"])
            .output()
            .await;
            match out {
                Ok(o) if o.status.success() => {
                    *state.last_error.lock().await = None;
                    ("200 OK", "application/json", r#"{"ok":true}"#.to_string())
                }
                Ok(o) => {
                    let msg = format!(
                        "xds110reset exited {}: {}",
                        o.status,
                        String::from_utf8_lossy(&o.stderr).trim()
                    );
                    *state.last_error.lock().await = Some(msg.clone());
                    (
                        "500 Internal Server Error",
                        "application/json",
                        serde_json::json!({"ok":false,"error":msg}).to_string(),
                    )
                }
                Err(e) => {
                    *state.last_error.lock().await = Some(e.to_string());
                    (
                        "500 Internal Server Error",
                        "application/json",
                        serde_json::json!({"ok":false,"error":e.to_string()}).to_string(),
                    )
                }
            }
        }
        _ => ("404 Not Found", "text/plain", "Not Found".to_string()),
    };

    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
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
<title>ai-hil-harness Console</title>
<style>
  :root { color-scheme: dark; --bg: #0f172a; --card: #1e293b; --text: #e2e8f0; --muted: #94a3b8; --ok: #10b981; --err: #ef4444; --accent: #38bdf8; }
  body { font-family: system-ui, sans-serif; background: var(--bg); color: var(--text); margin: 0; padding: 20px; }
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; max-width: 1100px; margin: 0 auto; }
  .card { background: var(--card); border-radius: 10px; padding: 16px; border: 1px solid #334155; }
  .full { grid-column: 1 / -1; }
  h1 { margin: 0 0 12px; font-size: 20px; }
  h2 { margin: 0 0 10px; font-size: 14px; text-transform: uppercase; letter-spacing: .05em; color: var(--muted); }
  button { background: #2563eb; color: #fff; border: 0; border-radius: 6px; padding: 8px 14px; cursor: pointer; font-weight: 600; margin: 4px 6px 4px 0; }
  button.warn { background: #d97706; }
  button.cold { background: #dc2626; }
  button.sec { background: #475569; }
  button:disabled { opacity: .5; cursor: wait; }
  pre { background: #020617; padding: 12px; border-radius: 6px; overflow: auto; max-height: 280px; font-size: 12px; line-height: 1.45; margin: 8px 0 0; }
  .pill { display: inline-block; padding: 2px 8px; border-radius: 999px; font-size: 12px; font-weight: 600; }
  .ok { background: rgba(16,185,129,.2); color: var(--ok); }
  .err { background: rgba(239,68,68,.2); color: var(--err); }
</style>
</head>
<body>
<div class="grid">
  <div class="card full">
    <h1>ai-hil-harness · Hardware Control &amp; Diagnostics</h1>
    <div id="boardMeta" style="color: var(--muted); font-size: 13px;">Loading...</div>
  </div>
  <div class="card">
    <h2>Reset Sequences</h2>
    <button onclick="runReset('warm')">Warm Reset (Firmata D2)</button>
    <button class="cold" onclick="runReset('cold')">Cold Reset (Firmata D3)</button>
    <button class="warn" onclick="runReset('auto')">Auto Escalate</button>
    <button class="sec" onclick="runXds()">XDS110 nRESET</button>
    <div id="resetOut" style="margin-top:10px;font-size:13px;"></div>
  </div>
  <div class="card">
    <h2>Connected COM Ports &amp; UART Ownership</h2>
    <div style="margin-bottom:8px;">
      <span id="uartPill" class="pill">...</span>
      <button class="sec" onclick="uartAction('acquire')">Acquire UART</button>
      <button class="sec" onclick="uartAction('release')">Release UART</button>
    </div>
    <pre id="portsOut">Scanning...</pre>
  </div>
  <div class="card full">
    <h2>Live UART Observer (<span id="uartPortName">COM9</span>)</h2>
    <pre id="uartLog">(waiting for data...)</pre>
  </div>
</div>
<script>
async function refresh() {
  const r = await fetch('/api/status');
  const d = await r.json();
  document.getElementById('boardMeta').textContent = `${d.board.display_name} (${d.board.id}) · SoC: ${d.board.soc}`;
  document.getElementById('uartPortName').textContent = d.uart_port;
  const pill = document.getElementById('uartPill');
  pill.textContent = d.uart_attached ? 'UART Attached' : 'UART Released';
  pill.className = 'pill ' + (d.uart_attached ? 'ok' : 'err');
  document.getElementById('portsOut').textContent = d.ports.length ? d.ports.join('\n') : 'No COM ports detected';
  document.getElementById('uartLog').textContent = d.uart_lines.length ? d.uart_lines.join('\n') : '(no UART bytes yet)';
  const out = document.getElementById('resetOut');
  if (d.last_error) {
    out.innerHTML = `<span class="pill err">Error</span> <code>${d.last_error}</code>`;
  } else if (d.last_result) {
    out.innerHTML = `<span class="pill ok">OK</span> ${d.last_result.plugin_used} (${d.last_result.kind}) in ${d.last_result.duration_ms} ms · matched: <code>${d.last_result.observer.matched_line || 'none'}</code>`;
  }
}
async function runReset(mode) {
  document.getElementById('resetOut').textContent = `Running ${mode} reset...`;
  await fetch('/api/reset', { method: 'POST', body: JSON.stringify({ mode }) });
  await refresh();
}
async function runXds() {
  document.getElementById('resetOut').textContent = 'Running xds110reset...';
  await fetch('/api/xds110-reset', { method: 'POST' });
  await refresh();
}
async function uartAction(act) {
  await fetch('/api/uart/' + act, { method: 'POST' });
  await refresh();
}
refresh();
setInterval(refresh, 750);
</script>
</body>
</html>
"#;
