use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use hil_core::{PluginRegistry, ResetOrchestrator};
use hil_mcp::McpServer;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;
use tokio::sync::Mutex;

const MAX_PANE_LINES: usize = 400;

struct AttachedUart {
    running: Arc<AtomicBool>,
    lines: Arc<StdMutex<VecDeque<String>>>,
}

#[derive(Clone, Debug, Serialize)]
struct BootStepStatus {
    id: String,
    label: String,
    status: String,
    detail: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
struct CoreStates {
    rbl: String,
    r5f: String,
    m4f: String,
    a53: String,
}

impl Default for CoreStates {
    fn default() -> Self {
        Self {
            rbl: "idle".to_string(),
            r5f: "idle".to_string(),
            m4f: "idle".to_string(),
            a53: "idle".to_string(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
struct BootPipelineState {
    active: bool,
    stage: String,
    progress_pct: u8,
    current_file: Option<String>,
    core_states: CoreStates,
    last_reset_id: u64,
    last_reset_mode: Option<String>,
    error: Option<String>,
    steps: Vec<BootStepStatus>,
    #[serde(skip)]
    com10_baseline: usize,
    #[serde(skip)]
    com11_baseline: usize,
    #[serde(skip)]
    app_load_success: bool,
}

impl Default for BootPipelineState {
    fn default() -> Self {
        Self {
            active: false,
            stage: "idle".to_string(),
            progress_pct: 0,
            current_file: None,
            core_states: CoreStates::default(),
            last_reset_id: 0,
            last_reset_mode: None,
            error: None,
            steps: default_boot_steps(),
            com10_baseline: 0,
            com11_baseline: 0,
            app_load_success: false,
        }
    }
}

fn default_boot_steps() -> Vec<BootStepStatus> {
    vec![
        BootStepStatus {
            id: "reset".to_string(),
            label: "Reset (D2)".to_string(),
            status: "idle".to_string(),
            detail: None,
        },
        BootStepStatus {
            id: "rbl".to_string(),
            label: "RBL Ready (COM9)".to_string(),
            status: "idle".to_string(),
            detail: None,
        },
        BootStepStatus {
            id: "sbl".to_string(),
            label: "SBL UART".to_string(),
            status: "idle".to_string(),
            detail: None,
        },
        BootStepStatus {
            id: "appimages".to_string(),
            label: "Appimages".to_string(),
            status: "idle".to_string(),
            detail: None,
        },
        BootStepStatus {
            id: "verified".to_string(),
            label: "Output Verified".to_string(),
            status: "idle".to_string(),
            detail: None,
        },
    ]
}

struct AppState {
    mcp: Arc<McpServer>,
    bind_addr: String,
    busy: Mutex<()>,
    attached_uarts: StdMutex<HashMap<String, AttachedUart>>,
    boot_pipeline: StdMutex<BootPipelineState>,
}

#[derive(Deserialize)]
struct BootReq {
    #[serde(default = "default_boot_port")]
    port: String,
    #[serde(default = "default_boot_config")]
    config: String,
    #[serde(default = "default_boot_script")]
    script: String,
}

impl Default for BootReq {
    fn default() -> Self {
        Self {
            port: default_boot_port(),
            config: default_boot_config(),
            script: default_boot_script(),
        }
    }
}

fn default_boot_port() -> String {
    "COM9".to_string()
}

fn default_boot_config() -> String {
    r"D:\p\ti\am62x\scripts\sbl_uart_hello_world_gp.cfg".to_string()
}

fn default_boot_script() -> String {
    r"D:\p\ti\am62x\scripts\boot_uart.ps1".to_string()
}

#[derive(Deserialize)]
struct GuiToolReq {
    tool: String,
    #[serde(default)]
    arguments: Value,
}

#[derive(Deserialize)]
struct PortReq {
    port: String,
    #[serde(default = "default_baud")]
    baud_rate: u32,
}

fn default_baud() -> u32 {
    115_200
}

impl AppState {
    fn attach_uart(&self, port_name: &str, baud: u32) -> Result<()> {
        let mut map = self
            .attached_uarts
            .lock()
            .map_err(|_| anyhow::anyhow!("UART map poisoned"))?;
        if let Some(existing) = map.get(port_name) {
            if existing.running.load(Ordering::SeqCst) {
                return Ok(());
            }
        }

        let lines = Arc::new(StdMutex::new(VecDeque::with_capacity(MAX_PANE_LINES)));
        let running = Arc::new(AtomicBool::new(true));

        let mut port = serialport::new(port_name, baud)
            .timeout(Duration::from_millis(100))
            .open()
            .map_err(|e| anyhow::anyhow!("Failed to attach {}: {}", port_name, e))?;
        let _ = port.write_data_terminal_ready(true);
        let _ = port.write_request_to_send(true);

        let lines_bg = lines.clone();
        let running_bg = running.clone();
        std::thread::spawn(move || {
            let mut raw = [0u8; 256];
            let mut pending = String::new();
            while running_bg.load(Ordering::SeqCst) {
                match port.read(&mut raw) {
                    Ok(0) => {}
                    Ok(n) => {
                        let text = String::from_utf8_lossy(&raw[..n]);
                        for ch in text.chars() {
                            if ch == '\n' {
                                let clean = pending.trim_end_matches('\r').to_string();
                                pending.clear();
                                push_pane_line(&lines_bg, clean);
                            } else if ch != '\r' {
                                pending.push(ch);
                            }
                        }
                        if !pending.is_empty() {
                            push_pane_line(&lines_bg, std::mem::take(&mut pending));
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => {
                        if !pending.is_empty() {
                            push_pane_line(&lines_bg, std::mem::take(&mut pending));
                        }
                    }
                    Err(_) => break,
                }
            }
            running_bg.store(false, Ordering::SeqCst);
        });

        map.insert(port_name.to_string(), AttachedUart { running, lines });
        Ok(())
    }

    fn yield_uart(&self, port_name: &str) {
        if let Ok(mut map) = self.attached_uarts.lock() {
            if let Some(entry) = map.remove(port_name) {
                entry.running.store(false, Ordering::SeqCst);
            }
        }
        std::thread::sleep(Duration::from_millis(120));
    }

    fn yield_all(&self) {
        if let Ok(mut map) = self.attached_uarts.lock() {
            for (_, entry) in map.drain() {
                entry.running.store(false, Ordering::SeqCst);
            }
        }
        std::thread::sleep(Duration::from_millis(120));
    }

    fn attached_snapshot(&self) -> HashMap<String, Vec<String>> {
        let mut out = HashMap::new();
        if let Ok(map) = self.attached_uarts.lock() {
            for (port, entry) in map.iter() {
                if entry.running.load(Ordering::SeqCst) {
                    let lines = entry
                        .lines
                        .lock()
                        .map(|g| g.iter().cloned().collect())
                        .unwrap_or_default();
                    out.insert(port.clone(), lines);
                }
            }
        }
        out
    }

    fn sync_boot_pipeline_passive(&self) -> BootPipelineState {
        let tool_logs = self.mcp.tool_logs();
        let attached = self.attached_snapshot();

        let Ok(mut bp) = self.boot_pipeline.lock() else {
            return BootPipelineState::default();
        };

        if let Some(last_rst) = tool_logs
            .iter()
            .rev()
            .find(|l| l.tool == "reset_target" && l.ok)
        {
            if last_rst.id > bp.last_reset_id {
                bp.last_reset_id = last_rst.id;
                bp.last_reset_mode = last_rst
                    .params
                    .get("mode")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| Some("warm".to_string()));
                bp.com10_baseline = attached.get("COM10").map(|v| v.len()).unwrap_or(0);
                bp.com11_baseline = attached.get("COM11").map(|v| v.len()).unwrap_or(0);
                if !bp.active {
                    bp.error = None;
                    bp.app_load_success = false;
                    bp.stage = "reset".to_string();
                    bp.progress_pct = 15;
                    bp.current_file = None;
                    bp.core_states = CoreStates {
                        rbl: "loading".to_string(),
                        r5f: "idle".to_string(),
                        m4f: "idle".to_string(),
                        a53: "idle".to_string(),
                    };
                    for (idx, step) in bp.steps.iter_mut().enumerate() {
                        step.status = match idx {
                            0 => "done",
                            1 => "active",
                            _ => "idle",
                        }
                        .to_string();
                        step.detail = None;
                    }
                }
            }
        }

        let com10_lines = attached.get("COM10").map(Vec::as_slice).unwrap_or(&[]);
        let com11_lines = attached.get("COM11").map(Vec::as_slice).unwrap_or(&[]);
        if com10_lines.len() < bp.com10_baseline {
            bp.com10_baseline = 0;
        }
        if com11_lines.len() < bp.com11_baseline {
            bp.com11_baseline = 0;
        }
        let new_com10 = &com10_lines[bp.com10_baseline..];
        let new_com11 = &com11_lines[bp.com11_baseline..];

        let has_verified_line = |lines: &[String]| {
            lines.iter().any(|l| {
                l.contains("Hello World!") || (l.contains("Sciserver") && l.contains("PASSED"))
            })
        };

        if has_verified_line(new_com10) || has_verified_line(new_com11) {
            bp.core_states.rbl = "running".to_string();
            bp.core_states.r5f = "running".to_string();
            bp.core_states.m4f = "running".to_string();
            bp.stage = "verified".to_string();
            bp.progress_pct = 100;
            bp.active = false;
            bp.error = None;
            for step in bp.steps.iter_mut() {
                step.status = "done".to_string();
            }
        }

        bp.clone()
    }
}

#[derive(Debug, PartialEq, Eq)]
enum BootLineKind {
    ExecutingCommand,
    SblTransfer,
    M4fAppimage,
    R5fAppimage,
    GenericAppimage,
    AppLoadSuccess,
    Error,
}

#[derive(Debug, PartialEq, Eq)]
struct ParsedBootLine {
    kind: Option<BootLineKind>,
    file: Option<String>,
    progress_pct: Option<u8>,
    error: Option<String>,
}

fn extract_tqdm_pct(line: &str) -> Option<u8> {
    let idx = line.find("%|")?;
    let prefix = &line[..idx];
    let digits: String = prefix
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if digits.is_empty() {
        return None;
    }
    let val: u16 = digits.parse().ok()?;
    Some(val.min(100) as u8)
}

fn extract_boot_filename(line: &str) -> Option<String> {
    for raw in line.split_whitespace() {
        let token = raw.trim_matches(|c: char| {
            matches!(c, '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']')
        });
        let token = token.trim_end_matches(':');
        if token.contains(".tiimage") || token.contains(".appimage") {
            let short = token.rsplit(['/', '\\']).next().unwrap_or(token);
            if token.contains("m4fss0-0") {
                return Some(format!("m4fss0-0/{}", short));
            }
            if token.contains("r5fss0-0") {
                return Some(format!("r5fss0-0/{}", short));
            }
            return Some(short.to_string());
        }
    }
    None
}

fn mark_boot_error(bp: &mut BootPipelineState, msg: impl Into<String>) {
    if bp.error.is_none() {
        bp.error = Some(msg.into());
    }
    bp.active = false;
    bp.stage = "error".to_string();
    for step in bp.steps.iter_mut() {
        if step.status == "active" {
            step.status = "error".to_string();
        }
    }
}

fn parse_boot_line(line: &str) -> ParsedBootLine {
    let trimmed = line.trim();
    if trimmed.contains("[ERROR]")
        || trimmed.contains("send error:")
        || trimmed.contains("XMODEM send failed")
    {
        return ParsedBootLine {
            kind: Some(BootLineKind::Error),
            file: None,
            progress_pct: None,
            error: Some(trimmed.to_string()),
        };
    }

    let file = extract_boot_filename(trimmed);
    let progress_pct = extract_tqdm_pct(trimmed);
    let kind = if trimmed.contains("Application load SUCCESS") {
        Some(BootLineKind::AppLoadSuccess)
    } else if trimmed.contains("m4fss0-0") {
        Some(BootLineKind::M4fAppimage)
    } else if trimmed.contains("r5fss0-0") {
        Some(BootLineKind::R5fAppimage)
    } else if trimmed.contains("sbl_uart") || trimmed.contains(".tiimage") {
        Some(BootLineKind::SblTransfer)
    } else if trimmed.contains(".appimage") {
        Some(BootLineKind::GenericAppimage)
    } else if trimmed.contains("Executing command") || trimmed.contains("Running uart_bootloader.py")
    {
        Some(BootLineKind::ExecutingCommand)
    } else {
        None
    };
    ParsedBootLine {
        kind,
        file,
        progress_pct,
        error: None,
    }
}

fn apply_parsed_boot_line(bp: &mut BootPipelineState, parsed: &ParsedBootLine) {
    if parsed.kind == Some(BootLineKind::Error) {
        mark_boot_error(bp, parsed.error.as_deref().unwrap_or("Bootloader error"));
        return;
    }
    if bp.error.is_some() || bp.stage == "error" {
        return;
    }

    match parsed.kind {
        Some(BootLineKind::ExecutingCommand) => {
            if bp.steps[1].status != "done" {
                bp.steps[1].status = "active".to_string();
                bp.stage = "rbl_ready".to_string();
                bp.core_states.rbl = "loading".to_string();
            }
        }
        Some(BootLineKind::SblTransfer) => {
            bp.steps[1].status = "done".to_string();
            bp.steps[2].status = "active".to_string();
            bp.stage = "sbl_uart".to_string();
            bp.core_states.rbl = "running".to_string();
        }
        Some(BootLineKind::M4fAppimage) => {
            bp.steps[1].status = "done".to_string();
            bp.steps[2].status = "done".to_string();
            bp.steps[3].status = "active".to_string();
            bp.stage = "appimages".to_string();
            bp.core_states.rbl = "running".to_string();
            bp.core_states.m4f = "loading".to_string();
        }
        Some(BootLineKind::R5fAppimage) => {
            bp.steps[1].status = "done".to_string();
            bp.steps[2].status = "done".to_string();
            bp.steps[3].status = "active".to_string();
            bp.stage = "appimages".to_string();
            bp.core_states.rbl = "running".to_string();
            bp.core_states.r5f = "loading".to_string();
        }
        Some(BootLineKind::GenericAppimage) => {
            bp.steps[1].status = "done".to_string();
            bp.steps[2].status = "done".to_string();
            bp.steps[3].status = "active".to_string();
            bp.stage = "appimages".to_string();
            bp.core_states.rbl = "running".to_string();
        }
        Some(BootLineKind::AppLoadSuccess) => {
            bp.app_load_success = true;
            bp.steps[1].status = "done".to_string();
            bp.steps[2].status = "done".to_string();
            bp.steps[3].status = "done".to_string();
            bp.progress_pct = bp.progress_pct.max(95);
        }
        Some(BootLineKind::Error) | None => {}
    }
    if let Some(ref f) = parsed.file {
        bp.current_file = Some(f.clone());
    }
    if let Some(pct) = parsed.progress_pct {
        bp.progress_pct = pct;
    }
}

async fn read_boot_stream<R: AsyncRead + Unpin>(mut reader: R, state: Arc<AppState>) {
    let mut buf = [0u8; 512];
    let mut pending = String::new();
    loop {
        match reader.read(&mut buf).await {
            Ok(0) => break,
            Ok(n) => {
                let text = String::from_utf8_lossy(&buf[..n]);
                for ch in text.chars() {
                    if ch == '\r' || ch == '\n' {
                        let line = pending.trim();
                        if !line.is_empty() {
                            let parsed = parse_boot_line(line);
                            if let Ok(mut bp) = state.boot_pipeline.lock() {
                                apply_parsed_boot_line(&mut bp, &parsed);
                            }
                        }
                        pending.clear();
                    } else {
                        pending.push(ch);
                    }
                }
            }
            Err(_) => break,
        }
    }
    let rem = pending.trim();
    if !rem.is_empty() {
        let parsed = parse_boot_line(rem);
        if let Ok(mut bp) = state.boot_pipeline.lock() {
            apply_parsed_boot_line(&mut bp, &parsed);
        }
    }
}

async fn run_boot_pipeline(state: Arc<AppState>, req: BootReq) {
    state.yield_uart(&req.port);
    let _ = state.attach_uart("COM10", 115_200);
    let _ = state.attach_uart("COM11", 115_200);

    {
        let attached = state.attached_snapshot();
        if let Ok(mut bp) = state.boot_pipeline.lock() {
            bp.com10_baseline = attached.get("COM10").map(|v| v.len()).unwrap_or(0);
            bp.com11_baseline = attached.get("COM11").map(|v| v.len()).unwrap_or(0);
        }
    }

    let reset_res = {
        let _lock = state.busy.lock().await;
        state
            .mcp
            .invoke_tool_logged("gui", "reset_target", &serde_json::json!({ "mode": "warm" }))
            .await
    };

    if let Err(e) = reset_res {
        if let Ok(mut bp) = state.boot_pipeline.lock() {
            bp.active = false;
            bp.stage = "error".to_string();
            bp.error = Some(format!("reset_target failed: {}", e));
            bp.steps[0].status = "error".to_string();
        }
        return;
    }

    {
        let tool_logs = state.mcp.tool_logs();
        if let Ok(mut bp) = state.boot_pipeline.lock() {
            if let Some(last_rst) = tool_logs
                .iter()
                .rev()
                .find(|l| l.tool == "reset_target" && l.ok)
            {
                bp.last_reset_id = last_rst.id;
                bp.last_reset_mode = Some("warm".to_string());
            }
            bp.steps[0].status = "done".to_string();
            bp.steps[1].status = "active".to_string();
            bp.stage = "rbl_ready".to_string();
            bp.progress_pct = 10;
            bp.core_states.rbl = "loading".to_string();
        }
    }

    let mut child = match Command::new("powershell")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &req.script,
            "-Port",
            &req.port,
            "-Config",
            &req.config,
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            if let Ok(mut bp) = state.boot_pipeline.lock() {
                bp.active = false;
                bp.stage = "error".to_string();
                bp.error = Some(format!("Failed to launch boot_uart.ps1: {}", e));
                bp.steps[1].status = "error".to_string();
            }
            return;
        }
    };

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let st_out = state.clone();
    let st_err = state.clone();

    let out_task = tokio::spawn(async move {
        if let Some(r) = stdout {
            read_boot_stream(r, st_out).await;
        }
    });
    let err_task = tokio::spawn(async move {
        if let Some(r) = stderr {
            read_boot_stream(r, st_err).await;
        }
    });

    let wait_res = child.wait().await;
    let _ = tokio::join!(out_task, err_task);

    match wait_res {
        Ok(status) if status.success() => {
            let ready_to_verify = if let Ok(mut bp) = state.boot_pipeline.lock() {
                if bp.error.is_some() || bp.stage == "error" {
                    mark_boot_error(&mut bp, "Bootloader reported an error");
                    false
                } else if !bp.app_load_success {
                    mark_boot_error(
                        &mut bp,
                        "Application load SUCCESS was not observed in uart_bootloader output",
                    );
                    false
                } else {
                    bp.steps[1].status = "done".to_string();
                    bp.steps[2].status = "done".to_string();
                    bp.steps[3].status = "done".to_string();
                    if bp.steps[4].status != "done" {
                        bp.steps[4].status = "active".to_string();
                        bp.stage = "verifying".to_string();
                        bp.progress_pct = 95;
                    }
                    true
                }
            } else {
                false
            };
            if !ready_to_verify {
                return;
            }
            for _ in 0..25 {
                let snap = state.sync_boot_pipeline_passive();
                if snap.stage == "verified" {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            if let Ok(mut bp) = state.boot_pipeline.lock() {
                if bp.stage != "verified" {
                    bp.active = false;
                    bp.stage = "complete".to_string();
                    bp.progress_pct = 100;
                    if bp.core_states.r5f == "loading" {
                        bp.core_states.r5f = "running".to_string();
                    }
                    if bp.core_states.m4f == "loading" {
                        bp.core_states.m4f = "running".to_string();
                    }
                }
            }
        }
        Ok(status) => {
            if let Ok(mut bp) = state.boot_pipeline.lock() {
                mark_boot_error(&mut bp, format!("boot_uart.ps1 exited with {}", status));
            }
        }
        Err(e) => {
            if let Ok(mut bp) = state.boot_pipeline.lock() {
                mark_boot_error(&mut bp, format!("Failed waiting on boot_uart.ps1: {}", e));
            }
        }
    }
}

fn push_pane_line(lines: &Arc<StdMutex<VecDeque<String>>>, line: String) {
    if let Ok(mut guard) = lines.lock() {
        if guard.len() >= MAX_PANE_LINES {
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
    let mcp = Arc::new(McpServer::new(profile, registry));

    let state = Arc::new(AppState {
        mcp,
        bind_addr: bind_addr.clone(),
        busy: Mutex::new(()),
        attached_uarts: StdMutex::new(HashMap::new()),
        boot_pipeline: StdMutex::new(BootPipelineState::default()),
    });

    let listener = TcpListener::bind(&bind_addr).await?;
    println!("ai-hil Studio + MCP server listening on http://{}", bind_addr);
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
            let boot_pipeline = state.sync_boot_pipeline_passive();
            let json = serde_json::json!({
                "board": state.mcp.profile,
                "mcp_endpoint": format!("http://{}/mcp", state.bind_addr),
                "ports": ports,
                "tools": tools.get("tools").cloned().unwrap_or(Value::Array(vec![])),
                "tool_logs": state.mcp.tool_logs(),
                "uart_events": state.mcp.uart_events(),
                "attached_uarts": state.attached_snapshot(),
                "boot_pipeline": boot_pipeline,
            });
            ("200 OK", "application/json", json.to_string())
        }
        ("POST", "/api/boot") => {
            let req: BootReq = if body.trim().is_empty() {
                BootReq::default()
            } else {
                serde_json::from_str(&body).unwrap_or_default()
            };
            let already_active = {
                let Ok(mut bp) = state.boot_pipeline.lock() else {
                    return write_http(
                        &mut stream,
                        "500 Internal Server Error",
                        "application/json",
                        r#"{"ok":false,"error":"boot_pipeline lock poisoned"}"#,
                    )
                    .await;
                };
                if bp.active {
                    true
                } else {
                    *bp = BootPipelineState {
                        active: true,
                        stage: "reset".to_string(),
                        progress_pct: 5,
                        current_file: None,
                        core_states: CoreStates::default(),
                        last_reset_id: bp.last_reset_id,
                        last_reset_mode: bp.last_reset_mode.clone(),
                        error: None,
                        steps: default_boot_steps(),
                        com10_baseline: bp.com10_baseline,
                        com11_baseline: bp.com11_baseline,
                        app_load_success: false,
                    };
                    bp.steps[0].status = "active".to_string();
                    false
                }
            };
            if already_active {
                (
                    "409 Conflict",
                    "application/json",
                    r#"{"ok":false,"error":"Boot pipeline already running"}"#.to_string(),
                )
            } else {
                tokio::spawn(run_boot_pipeline(state.clone(), req));
                (
                    "202 Accepted",
                    "application/json",
                    r#"{"ok":true,"started":true}"#.to_string(),
                )
            }
        }
        ("POST", "/api/uart/attach") => {
            let req: PortReq = serde_json::from_str(&body).unwrap_or(PortReq {
                port: "COM9".to_string(),
                baud_rate: 115200,
            });
            match state.attach_uart(&req.port, req.baud_rate) {
                Ok(()) => ("200 OK", "application/json", r#"{"ok":true}"#.to_string()),
                Err(e) => (
                    "500 Internal Server Error",
                    "application/json",
                    serde_json::json!({"ok":false,"error":e.to_string()}).to_string(),
                ),
            }
        }
        ("POST", "/api/uart/yield") => {
            let req: PortReq = serde_json::from_str(&body).unwrap_or(PortReq {
                port: "COM9".to_string(),
                baud_rate: 115200,
            });
            state.yield_uart(&req.port);
            ("200 OK", "application/json", r#"{"ok":true}"#.to_string())
        }
        ("POST", "/api/uart/yield-all") => {
            state.yield_all();
            ("200 OK", "application/json", r#"{"ok":true}"#.to_string())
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
            // If GUI calls read_uart/write_uart on an attached port, temporarily yield it first.
            let temp_port = if req.tool == "read_uart" || req.tool == "write_uart" {
                req.arguments
                    .get("port")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            } else {
                None
            };
            let was_attached = temp_port
                .as_deref()
                .map(|p| state.attached_snapshot().contains_key(p))
                .unwrap_or(false);
            if let (Some(p), true) = (temp_port.as_deref(), was_attached) {
                state.yield_uart(p);
            }

            let t0 = Instant::now();
            let res = state
                .mcp
                .invoke_tool_logged("gui", &req.tool, &req.arguments)
                .await;
            if let (Some(p), true) = (temp_port.as_deref(), was_attached) {
                let _ = state.attach_uart(p, 115200);
            }
            let _ = t0;
            match res {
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

const INDEX_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>ai-hil-harness Studio</title>
<style>
  * { box-sizing: border-box; }
  html, body {
    margin: 0; padding: 0; height: 100dvh; overflow: hidden;
    font-family: Inter, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
    font-size: 12px; background: #0B0E14; color: #E2E8F0;
  }
  .mono { font-family: "JetBrains Mono", ui-monospace, Menlo, Consolas, monospace; font-variant-numeric: tabular-nums; }
  .app { display: flex; flex-direction: column; height: 100dvh; }
  .topbar {
    height: 44px; flex-shrink: 0; display: flex; align-items: center; justify-content: space-between;
    padding: 0 12px; background: #111622; border-bottom: 1px solid rgba(255,255,255,0.07); gap: 8px;
  }
  .brand { display: flex; align-items: center; gap: 8px; font-weight: 600; font-size: 13px; color: #F8FAFC; }
  .dot { width: 7px; height: 7px; border-radius: 50%; display: inline-block; flex-shrink: 0; }
  .d-ok { background: #10B981; } .d-warn { background: #F59E0B; } .d-idle { background: #64748B; }
  .top-group { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  button {
    padding: 4px 10px; border-radius: 6px; border: 1px solid rgba(255,255,255,0.1);
    background: #182032; color: #E2E8F0; font-size: 11px; font-weight: 600; cursor: pointer;
  }
  button:hover { background: #232E47; }
  button:focus-visible { outline: 2px solid #38BDF8; outline-offset: 1px; }
  button.active { background: #0C4A6E; color: #7DD3FC; border-color: #0284C7; }
  button.warm { border-color: #D97706; color: #FCD34D; }
  button.cold { border-color: #DC2626; color: #FCA5A5; }
  button.yield { border-color: #F59E0B; background: #451A03; color: #FCD34D; }
  input {
    background: #080A0F; color: #E2E8F0; border: 1px solid rgba(255,255,255,0.12);
    border-radius: 5px; padding: 4px 7px; font-size: 11px;
  }

  /* Dockable Desktop Grid */
  .dock-grid {
    flex: 1; min-height: 0; display: grid;
    grid-template-columns: 240px 4px 1fr;
    grid-template-rows: 1fr 4px 210px;
    background: #0B0E14;
  }
  .dock-zone {
    min-width: 0; min-height: 0; overflow: hidden; display: flex; flex-direction: column;
    background: #111622;
  }
  .zone-left { grid-column: 1; grid-row: 1 / 4; border-right: 1px solid rgba(255,255,255,0.07); }
  .split-v { grid-column: 2; grid-row: 1 / 4; cursor: ew-resize; background: #0B0E14; }
  .split-v:hover { background: #38BDF8; }
  .zone-center { grid-column: 3; grid-row: 1; background: #0B0E14; }
  .split-h { grid-column: 3; grid-row: 2; cursor: ns-resize; background: #0B0E14; }
  .split-h:hover { background: #38BDF8; }
  .zone-bottom { grid-column: 3; grid-row: 3; border-top: 1px solid rgba(255,255,255,0.07); }

  /* Dockable Window Chrome */
  .win {
    display: flex; flex-direction: column; flex: 1; min-height: 0; min-width: 0;
    background: #111622; border: 1px solid rgba(255,255,255,0.07); border-radius: 6px; margin: 4px; overflow: hidden;
  }
  .win.dragging { opacity: 0.5; }
  .dock-zone.drag-over { outline: 2px dashed #38BDF8; outline-offset: -3px; }
  .win-bar {
    height: 28px; flex-shrink: 0; display: flex; align-items: center; justify-content: space-between;
    padding: 0 8px; background: #161D2D; border-bottom: 1px solid rgba(255,255,255,0.07);
    cursor: grab; user-select: none; font-size: 11px; font-weight: 600; color: #CBD5E1;
  }
  .win-actions { display: flex; gap: 4px; align-items: center; }
  .win-btn { padding: 1px 6px; font-size: 10px; border-radius: 4px; }
  .win-btn.win-close-btn:hover { background: #7F1D1D; border-color: #EF4444; color: #FCA5A5; }
  .win-btn.win-min-btn.active { background: #0C4A6E; color: #7DD3FC; border-color: #0284C7; }
  .win-body { flex: 1; min-height: 0; overflow: auto; padding: 8px; }
  .win.minimized { flex: 0 0 auto; }
  .win.minimized .win-bar { border-bottom: 0; }
  .win.minimized .win-body { display: none !important; }
  .win.closed { display: none !important; }
  .win.floating {
    position: fixed; z-index: 90; width: 520px; height: 340px;
    box-shadow: 0 18px 48px rgba(0,0,0,0.65); border-color: #38BDF8;
  }
  .win.floating.minimized { height: auto; width: 280px; }

  /* Restore Bar & Panes Menu */
  .restore-bar {
    display: none; align-items: center; justify-content: space-between; gap: 8px;
    padding: 4px 12px; background: #0E131D; border-bottom: 1px solid rgba(255,255,255,0.07);
    font-size: 11px; flex-shrink: 0; flex-wrap: wrap;
  }
  .restore-bar.visible { display: flex; }
  .restore-chips { display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }
  .restore-chip {
    display: inline-flex; align-items: center; gap: 5px;
    padding: 2px 8px; border-radius: 999px; font-size: 10.5px;
    background: #182032; border: 1px solid rgba(56,189,248,0.35); color: #CBD5E1;
  }
  .restore-chip:hover { background: #1E293B; border-color: #38BDF8; color: #F8FAFC; }
  .restore-chip .chip-state { color: #7DD3FC; font-size: 9.5px; text-transform: uppercase; }

  .panes-menu-wrap { position: relative; display: inline-block; }
  .panes-menu {
    position: absolute; right: 0; top: calc(100% + 4px); z-index: 120;
    min-width: 300px; background: #161D2D; border: 1px solid rgba(255,255,255,0.14);
    border-radius: 8px; box-shadow: 0 12px 32px rgba(0,0,0,0.65); padding: 6px;
  }
  .panes-menu[hidden] { display: none; }
  .panes-menu-item {
    display: flex; align-items: center; justify-content: space-between; gap: 8px;
    padding: 6px 8px; border-radius: 5px; font-size: 11px; color: #E2E8F0;
  }
  .panes-menu-item:hover { background: #1E293B; }
  .panes-menu-meta { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .panes-menu-title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .panes-menu-actions { display: flex; gap: 4px; flex-shrink: 0; }
  .panes-menu-sep { height: 1px; background: rgba(255,255,255,0.08); margin: 5px 0; }

  /* Left Rail */
  .rail-row {
    display: flex; justify-content: space-between; align-items: center;
    padding: 6px 0; border-bottom: 1px solid rgba(255,255,255,0.06); font-size: 11px;
  }
  .rail-row:last-child { border-bottom: 0; }
  .glow-amber { box-shadow: 0 0 10px #F59E0B; background: #F59E0B !important; }

  /* Wokwi ESD Mat */
  .esd-mat {
    background-color: #131924;
    background-image: radial-gradient(rgba(255,255,255,0.07) 1px, transparent 1px);
    background-size: 16px 16px;
    padding: 8px; border-bottom: 1px solid rgba(255,255,255,0.07);
  }
  .wire-glow { filter: drop-shadow(0 0 6px #F59E0B); stroke: #FCD34D !important; }
  .boot-bar {
    display: flex; flex-direction: column; gap: 5px;
    background: #0E131D; border: 1px solid rgba(255,255,255,0.08); border-radius: 6px;
    padding: 6px 8px; margin-bottom: 6px;
  }
  .boot-bar-top { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  button.boot-btn {
    background: #065F46; border-color: #10B981; color: #ECFDF5; font-weight: 700;
  }
  button.boot-btn:hover { background: #047857; }
  button.boot-btn:disabled { opacity: 0.65; cursor: wait; }
  .boot-steps { display: flex; align-items: center; gap: 5px; flex-wrap: wrap; flex: 1; }
  .boot-step {
    display: inline-flex; align-items: center; gap: 4px;
    padding: 2px 7px; border-radius: 999px; font-size: 10px; font-weight: 600;
    border: 1px solid #334155; background: #1E293B; color: #94A3B8;
  }
  .bs-active { border-color: #38BDF8; background: #0C4A6E; color: #BAE6FD; }
  .bs-done { border-color: #10B981; background: #064E3B; color: #6EE7B7; }
  .bs-error { border-color: #EF4444; background: #7F1D1D; color: #FCA5A5; }
  .boot-file { color: #CBD5E1; font-size: 10.5px; max-width: 240px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .boot-pct { color: #7DD3FC; font-size: 10.5px; font-weight: 700; min-width: 34px; text-align: right; }
  .boot-prog-wrap { height: 4px; background: #1E293B; border-radius: 999px; overflow: hidden; }
  .boot-prog-fill { height: 100%; background: linear-gradient(90deg, #0284C7, #10B981); transition: width 0.2s ease; }
  .soc-idle { fill: #0F172A; stroke: #475569; }
  .soc-loading { fill: #0C4A6E; stroke: #38BDF8; filter: drop-shadow(0 0 4px #38BDF8); }
  .soc-running { fill: #064E3B; stroke: #10B981; filter: drop-shadow(0 0 4px #10B981); }
  @keyframes uartFlow { to { stroke-dashoffset: -24; } }
  .uart-trace-active {
    stroke: #38BDF8 !important; stroke-dasharray: 6 6;
    animation: uartFlow 0.55s linear infinite; filter: drop-shadow(0 0 5px #38BDF8);
  }

  /* 2x2 UART Grid */
  .uart-grid {
    display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; height: 100%; min-height: 0;
  }
  .uart-grid.focus-one { grid-template-columns: 1fr; }
  .uart-pane {
    min-width: 0; min-height: 110px; display: flex; flex-direction: column;
    border-radius: 7px; background: #080A0F; overflow: hidden;
  }
  .pane-obs { border: 1px dashed rgba(255,255,255,0.16); }
  .pane-att { border: 1px solid #10B981; }
  .uart-head {
    background: #111622; padding: 5px 8px; display: flex; justify-content: space-between; align-items: center;
    border-bottom: 1px solid rgba(255,255,255,0.07); font-size: 11px; gap: 6px;
  }
  .pill { padding: 1px 6px; border-radius: 999px; font-size: 10px; font-weight: 600; white-space: nowrap; }
  .p-obs { background: #1E293B; color: #CBD5E1; border: 1px solid #475569; }
  .p-att { background: #064E3B; color: #6EE7B7; border: 1px solid #10B981; }
  .uart-log {
    flex: 1; min-height: 0; overflow: auto; padding: 7px 8px;
    font-size: 11.5px; line-height: 1.5; color: #CBD5E1; white-space: pre-wrap; overflow-wrap: anywhere;
  }
  .marker { color: #7DD3FC; font-size: 10px; user-select: none; margin: 2px 0; }
  .uart-foot {
    background: #111622; border-top: 1px solid rgba(255,255,255,0.07);
    padding: 4px 8px; display: flex; gap: 6px; align-items: center;
  }

  /* Timeline Master-Detail */
  .tl-split { display: grid; grid-template-columns: 1.4fr 1fr; gap: 8px; height: 100%; min-height: 0; }
  .tl-list { overflow: auto; min-height: 0; }
  .tl-row {
    display: grid; grid-template-columns: 74px 80px 105px 1fr 54px; gap: 6px;
    padding: 4px 6px; border-radius: 4px; cursor: pointer; align-items: center; font-size: 11px;
  }
  .tl-row:hover { background: #182032; }
  .tl-row.sel { background: #1E293B; border: 1px solid rgba(255,255,255,0.12); }
  .json-well {
    background: #080A0F; border: 1px solid rgba(255,255,255,0.07); border-radius: 6px;
    padding: 8px; overflow: auto; font-size: 11px; color: #7DD3FC; white-space: pre-wrap;
  }
</style>
</head>
<body>
<div class="app">
  <div class="topbar">
    <div class="brand">
      <span class="dot d-ok"></span>
      <span>ai-hil-harness Studio</span>
      <span id="boardName" class="mono" style="color:#94A3B8;font-size:11px;">AM62x-SK</span>
      <button id="copyMcpBtn" onclick="copyMcp()">127.0.0.1:7420/mcp · Copy JSON</button>
    </div>
    <div class="top-group">
      <button class="warm" onclick="callTool('reset_target',{mode:'warm'})">Warm (D2) <span style="color:#94A3B8">Alt+W</span></button>
      <button id="coldBtn" class="cold" onclick="confirmCold()">Cold (D3) <span style="color:#94A3B8">Alt+C</span></button>
      <button onclick="callTool('xds110_reset',{action:'toggle',delay_ms:100})">XDS110</button>
      <button id="yieldAllBtn" class="yield" onclick="yieldAll()" style="display:none;">Yield All (Alt+Y)</button>
      <button id="modeSplit" class="active" onclick="setStageMode('split')">Split Bench</button>
      <button id="modeUart" onclick="setStageMode('uart')">UART Focus</button>
      <button id="modeTwin" onclick="setStageMode('twin')">Twin Full</button>
      <div class="panes-menu-wrap">
        <button type="button" id="panesMenuBtn" aria-haspopup="true" aria-expanded="false" aria-controls="panesMenu" onclick="togglePanesMenu(event)" title="Show, minimize, or close panes">Panes ▾</button>
        <div id="panesMenu" class="panes-menu" role="menu" aria-label="Pane visibility" hidden></div>
      </div>
      <button type="button" onclick="resetDockLayout()" title="Restore all panes, sizes, and dock positions">Reset Layout</button>
    </div>
  </div>

  <div id="restoreBar" class="restore-bar" aria-label="Minimized and closed panes">
    <div id="restoreChips" class="restore-chips"></div>
    <button type="button" class="win-btn" onclick="restoreAllPanes()" title="Restore all minimized or closed panes">Restore All</button>
  </div>

  <div id="dockGrid" class="dock-grid">
    <div id="zone-left" class="dock-zone zone-left" data-zone="left"></div>
    <div id="splitV" class="split-v"></div>
    <div id="zone-center" class="dock-zone zone-center" data-zone="center"></div>
    <div id="splitH" class="split-h"></div>
    <div id="zone-bottom" class="dock-zone zone-bottom" data-zone="bottom"></div>
  </div>
</div>

<!-- Dockable Windows Pool -->
<div id="win-rails" class="win" draggable="true" data-win="rails">
  <div class="win-bar">
    <span>Hardware Rails &amp; Ports</span>
    <div class="win-actions" onmousedown="event.stopPropagation()">
      <button type="button" class="win-btn" onclick="toggleFloat('win-rails')" title="Float or dock pane" aria-label="Float or dock Hardware Rails &amp; Ports">Float</button>
      <button type="button" class="win-btn win-min-btn" data-min-btn="win-rails" onclick="toggleMinimize('win-rails')" title="Minimize pane" aria-label="Minimize Hardware Rails &amp; Ports" aria-pressed="false">─</button>
      <button type="button" class="win-btn win-close-btn" onclick="closePane('win-rails')" title="Close pane" aria-label="Close Hardware Rails &amp; Ports">✕</button>
    </div>
  </div>
  <div class="win-body">
    <div class="rail-row"><span><span id="dotD2" class="dot d-ok"></span> D2 -> J9.25 (Warm)</span><span class="mono" style="color:#94A3B8">Hi-Z</span></div>
    <div class="rail-row"><span><span id="dotD3" class="dot d-ok"></span> D3 -> J9.28 (Cold)</span><span class="mono" style="color:#94A3B8">Hi-Z</span></div>
    <div class="rail-row"><span><span class="dot d-idle"></span> XDS110</span><span class="mono" style="color:#94A3B8">S62A0198</span></div>
    <div class="rail-row"><span><span class="dot d-ok"></span> Firmata Pool</span><span class="mono" style="color:#94A3B8">COM6 · keep_open</span></div>
    <div style="margin-top:10px;font-size:10px;color:#94A3B8;text-transform:uppercase;">Detected Host Ports</div>
    <pre id="portsList" class="mono" style="font-size:10.5px;color:#CBD5E1;white-space:pre-wrap;margin:6px 0 0;">Scanning...</pre>
  </div>
</div>

<div id="win-stage" class="win" draggable="true" data-win="stage">
  <div class="win-bar">
    <span>Wokwi 2D Bench Twin &amp; Multi-UART Stage</span>
    <div class="win-actions" onmousedown="event.stopPropagation()">
      <button type="button" class="win-btn" onclick="toggleFloat('win-stage')" title="Float or dock pane" aria-label="Float or dock Wokwi 2D Bench Twin &amp; Multi-UART Stage">Float</button>
      <button type="button" class="win-btn win-min-btn" data-min-btn="win-stage" onclick="toggleMinimize('win-stage')" title="Minimize pane" aria-label="Minimize Wokwi 2D Bench Twin &amp; Multi-UART Stage" aria-pressed="false">─</button>
      <button type="button" class="win-btn win-close-btn" onclick="closePane('win-stage')" title="Close pane" aria-label="Close Wokwi 2D Bench Twin &amp; Multi-UART Stage">✕</button>
    </div>
  </div>
  <div class="win-body" style="padding:0;display:flex;flex-direction:column;">
    <div id="twinSection" class="esd-mat">
      <div id="bootPipelineBar" class="boot-bar">
        <div class="boot-bar-top">
          <button id="bootBtn" type="button" class="boot-btn" onclick="startBootPipeline()">Boot Hello World (UART)</button>
          <div id="bootSteps" class="boot-steps"></div>
          <span id="bootFileLabel" class="mono boot-file">Idle</span>
          <span id="bootPctLabel" class="mono boot-pct">0%</span>
        </div>
        <div class="boot-prog-wrap"><div id="bootProgFill" class="boot-prog-fill" style="width:0%"></div></div>
      </div>
      <svg viewBox="0 0 920 230" xmlns="http://www.w3.org/2000/svg" style="max-height:200px;width:100%;">
        <rect x="18" y="82" width="52" height="36" rx="4" fill="#1F2937" stroke="#4B5563" stroke-width="1.5"/>
        <rect x="70" y="89" width="16" height="22" fill="#94A3B8"/>
        <text x="23" y="104" fill="#E2E8F0" font-size="9" font-family="monospace">COM6</text>

        <rect x="86" y="28" width="240" height="170" rx="10" fill="#007C8C" stroke="#22D3EE" stroke-width="1.5"/>
        <text x="104" y="54" fill="#ECFEFF" font-size="13" font-weight="700">ARDUINO DUE</text>
        <text x="104" y="70" fill="#CFFAFE" font-size="9.5" font-family="monospace">StandardFirmata v2.5 · 3.3V</text>
        <rect x="155" y="88" width="64" height="64" rx="4" fill="#111827" stroke="#475569"/>
        <text x="163" y="124" fill="#94A3B8" font-size="8.5" font-family="monospace">SAM3X8E</text>

        <rect x="284" y="56" width="32" height="118" rx="4" fill="#0F172A" stroke="#334155"/>
        <g style="cursor:pointer" onclick="callTool('reset_target',{mode:'warm'})">
          <circle cx="300" cy="78" r="5" fill="#1E293B" stroke="#F59E0B" stroke-width="1.5"/>
          <text x="256" y="81" fill="#FCD34D" font-size="9.5" font-family="monospace" font-weight="700">D2</text>
        </g>
        <g style="cursor:pointer" onclick="confirmCold()">
          <circle cx="300" cy="112" r="5" fill="#1E293B" stroke="#EF4444" stroke-width="1.5"/>
          <text x="256" y="115" fill="#FCA5A5" font-size="9.5" font-family="monospace" font-weight="700">D3</text>
        </g>
        <circle cx="300" cy="146" r="5" fill="#1E293B" stroke="#64748B" stroke-width="1.5"/>
        <text x="250" y="149" fill="#CBD5E1" font-size="9.5" font-family="monospace" font-weight="700">GND</text>

        <path id="wireD2" d="M 305 78 L 385 78 Q 395 78 395 88 L 395 92 Q 395 102 405 102 L 516 102" fill="none" stroke="#F59E0B" stroke-width="3.5" stroke-linecap="round"/>
        <path id="wireD3" d="M 305 112 L 370 112 Q 380 112 380 122 L 380 126 Q 380 136 390 136 L 516 136" fill="none" stroke="#EF4444" stroke-width="3.5" stroke-linecap="round"/>
        <path id="wireGnd" d="M 305 146 L 365 146 Q 375 146 375 156 L 375 160 Q 375 170 385 170 L 516 170" fill="none" stroke="#64748B" stroke-width="3.5" stroke-linecap="round"/>

        <text x="398" y="72" fill="#FCD34D" font-size="9" font-family="monospace">CONN_MCU_RESETz (Warm)</text>
        <text x="398" y="129" fill="#FCA5A5" font-size="9" font-family="monospace">CONN_MCU_PORz (Cold)</text>

        <rect x="495" y="14" width="340" height="198" rx="10" fill="#0F5132" stroke="#34D399" stroke-width="1.5"/>
        <text x="514" y="38" fill="#ECFDF5" font-size="13" font-weight="700">SK-AM62 (PROC114E3)</text>
        <text x="514" y="54" fill="#A7F3D0" font-size="9.5" font-family="monospace">AM62x GP · Click D2/D3/XDS110 to act</text>
        <rect x="655" y="21" width="114" height="17" rx="3" fill="#064E3B" stroke="#34D399" stroke-width="1"/>
        <text x="661" y="33" fill="#6EE7B7" font-size="8.2" font-family="monospace" font-weight="700">SW1/SW2: UART BOOT</text>

        <rect x="510" y="82" width="54" height="106" rx="4" fill="#0F172A" stroke="#334155"/>
        <text x="514" y="74" fill="#A7F3D0" font-size="9" font-family="monospace" font-weight="700">J9 MCU HDR</text>
        <circle cx="522" cy="102" r="4.5" fill="#1E293B" stroke="#F59E0B" stroke-width="1.5"/><text x="532" y="105" fill="#FCD34D" font-size="8.5" font-family="monospace">P25</text>
        <circle cx="522" cy="136" r="4.5" fill="#1E293B" stroke="#EF4444" stroke-width="1.5"/><text x="532" y="139" fill="#FCA5A5" font-size="8.5" font-family="monospace">P28</text>
        <circle cx="522" cy="170" r="4.5" fill="#1E293B" stroke="#64748B" stroke-width="1.5"/><text x="532" y="173" fill="#CBD5E1" font-size="8.5" font-family="monospace">P27</text>

        <rect x="588" y="74" width="146" height="114" rx="6" fill="#111827" stroke="#475569" stroke-width="1.5"/>
        <text x="596" y="87" fill="#F8FAFC" font-size="9" font-family="monospace" font-weight="700">AM62x GP SoC</text>
        <g>
          <rect id="soc-rbl" class="soc-idle" x="596" y="94" width="61" height="38" rx="4" stroke-width="1.3"/>
          <text x="606" y="116" fill="#E2E8F0" font-size="9" font-family="monospace" font-weight="700">RBL</text>
        </g>
        <g>
          <rect id="soc-r5f" class="soc-idle" x="665" y="94" width="61" height="38" rx="4" stroke-width="1.3"/>
          <text x="671" y="116" fill="#E2E8F0" font-size="8.5" font-family="monospace" font-weight="700">R5F (DM)</text>
        </g>
        <g>
          <rect id="soc-m4f" class="soc-idle" x="596" y="140" width="61" height="38" rx="4" stroke-width="1.3"/>
          <text x="606" y="162" fill="#E2E8F0" font-size="9" font-family="monospace" font-weight="700">M4F</text>
        </g>
        <g>
          <rect id="soc-a53" class="soc-idle" x="665" y="140" width="61" height="38" rx="4" stroke-width="1.3"/>
          <text x="683" y="162" fill="#E2E8F0" font-size="9" font-family="monospace" font-weight="700">A53</text>
        </g>

        <path id="uartDataTrace" d="M 734 96 L 815 96" fill="none" stroke="#334155" stroke-width="2.5" stroke-linecap="round"/>

        <circle cx="745" cy="46" r="4" fill="#10B981"/><text x="754" y="49" fill="#ECFDF5" font-size="8.5" font-family="monospace">PWR</text>
        <circle id="rstStatLed" cx="745" cy="62" r="4" fill="#10B981"/><text x="754" y="65" fill="#ECFDF5" font-size="8.5" font-family="monospace">RESETSTATz</text>

        <g style="cursor:pointer" onclick="setStageMode('uart')">
          <rect x="815" y="66" width="94" height="60" rx="4" fill="#1E293B" stroke="#38BDF8" stroke-width="1.2"/>
          <text x="822" y="80" fill="#7DD3FC" font-size="8.5" font-family="monospace" font-weight="700">FT4232H</text>
          <circle id="ft-COM9" cx="825" cy="94" r="3" fill="#475569"/><text x="831" y="97" fill="#CBD5E1" font-size="7.5" font-family="monospace">COM9</text>
          <circle id="ft-COM10" cx="866" cy="94" r="3" fill="#475569"/><text x="872" y="97" fill="#CBD5E1" font-size="7.5" font-family="monospace">COM10</text>
          <circle id="ft-COM11" cx="825" cy="112" r="3" fill="#475569"/><text x="831" y="115" fill="#CBD5E1" font-size="7.5" font-family="monospace">COM11</text>
          <circle id="ft-COM12" cx="866" cy="112" r="3" fill="#475569"/><text x="872" y="115" fill="#CBD5E1" font-size="7.5" font-family="monospace">COM12</text>
        </g>
        <g style="cursor:pointer" onclick="callTool('xds110_reset',{action:'toggle',delay_ms:100})">
          <rect x="815" y="138" width="94" height="36" rx="4" fill="#1E293B" stroke="#64748B" stroke-width="1.2"/>
          <text x="823" y="154" fill="#E2E8F0" font-size="8.5" font-family="monospace" font-weight="700">XDS110</text>
          <text x="823" y="167" fill="#94A3B8" font-size="8" font-family="monospace">S62A0198</text>
        </g>
      </svg>
    </div>

    <div id="uartSection" style="flex:1;min-height:0;padding:8px;overflow:auto;">
      <div id="uartGrid" class="uart-grid"></div>
    </div>
  </div>
</div>

<div id="win-timeline" class="win" draggable="true" data-win="timeline">
  <div class="win-bar">
    <span>Session MCP Tool Timeline</span>
    <div class="win-actions" onmousedown="event.stopPropagation()">
      <button type="button" class="win-btn active" onclick="setFilter('all', this)">All</button>
      <button type="button" class="win-btn" onclick="setFilter('mcp-http', this)">AI</button>
      <button type="button" class="win-btn" onclick="setFilter('gui', this)">GUI</button>
      <button type="button" class="win-btn" onclick="toggleFloat('win-timeline')" title="Float or dock pane" aria-label="Float or dock Session MCP Tool Timeline">Float</button>
      <button type="button" class="win-btn win-min-btn" data-min-btn="win-timeline" onclick="toggleMinimize('win-timeline')" title="Minimize pane" aria-label="Minimize Session MCP Tool Timeline" aria-pressed="false">─</button>
      <button type="button" class="win-btn win-close-btn" onclick="closePane('win-timeline')" title="Close pane" aria-label="Close Session MCP Tool Timeline">✕</button>
    </div>
  </div>
  <div class="win-body">
    <div class="tl-split">
      <div id="tlList" class="tl-list"></div>
      <pre id="tlInspector" class="json-well mono">Select a tool call to inspect Params &amp; Result JSON.</pre>
    </div>
  </div>
</div>

<script>
const UARTS = [
  { port: 'COM9', label: 'Main UART0 (RBL/SBL)' },
  { port: 'COM10', label: 'WKUP UART0' },
  { port: 'COM11', label: 'MCU UART0' },
  { port: 'COM12', label: 'M4F / Main1' }
];
let focusedPort = null;
let tlFilter = 'all';
let selectedLogId = null;
let coldArmed = false;
let lastStatus = null;
let lastAnimatedResetId = null;
let pollTimer = null;

const PANE_META = [
  { id: 'win-rails', title: 'Hardware Rails & Ports' },
  { id: 'win-stage', title: 'Wokwi 2D Bench Twin & Multi-UART Stage' },
  { id: 'win-timeline', title: 'Session MCP Tool Timeline' }
];
const DEFAULT_DOCK = { 'win-rails': 'left', 'win-stage': 'center', 'win-timeline': 'bottom' };
const DEFAULT_LEFT_WIDTH = 240;
const DEFAULT_BOTTOM_HEIGHT = 210;
const VALID_ZONES = ['left', 'center', 'bottom'];

let dockState = {
  zones: { ...DEFAULT_DOCK },
  minimized: {},
  closed: {},
  leftWidth: DEFAULT_LEFT_WIDTH,
  bottomHeight: DEFAULT_BOTTOM_HEIGHT
};

function clampNum(v, min, max, fallback) {
  const n = Number(v);
  return Number.isFinite(n) ? Math.max(min, Math.min(max, n)) : fallback;
}

function readDockState() {
  const base = {
    zones: { ...DEFAULT_DOCK },
    minimized: {},
    closed: {},
    leftWidth: DEFAULT_LEFT_WIDTH,
    bottomHeight: DEFAULT_BOTTOM_HEIGHT
  };
  try {
    const raw = JSON.parse(localStorage.getItem('hil_dock_v1') || 'null');
    if (!raw || typeof raw !== 'object') return base;
    if (raw.zones && typeof raw.zones === 'object') {
      for (const p of PANE_META) {
        if (VALID_ZONES.includes(raw.zones[p.id])) base.zones[p.id] = raw.zones[p.id];
        if (raw.minimized && raw.minimized[p.id]) base.minimized[p.id] = true;
        if (raw.closed && raw.closed[p.id]) {
          base.closed[p.id] = true;
          delete base.minimized[p.id];
        }
      }
      base.leftWidth = clampNum(raw.leftWidth, 160, 420, DEFAULT_LEFT_WIDTH);
      base.bottomHeight = clampNum(raw.bottomHeight, 120, 420, DEFAULT_BOTTOM_HEIGHT);
      return base;
    }
    // Migrate legacy flat { winId: zone } format cleanly
    for (const p of PANE_META) {
      if (VALID_ZONES.includes(raw[p.id])) base.zones[p.id] = raw[p.id];
    }
    return base;
  } catch (_) {
    return base;
  }
}

function saveDockState() {
  localStorage.setItem('hil_dock_v1', JSON.stringify(dockState));
}

function applyPaneStates() {
  for (const p of PANE_META) {
    const w = document.getElementById(p.id);
    if (!w) continue;
    const isClosed = !!dockState.closed[p.id];
    const isMin = !isClosed && !!dockState.minimized[p.id];
    w.classList.toggle('closed', isClosed);
    w.classList.toggle('minimized', isMin);
    const minBtn = w.querySelector(`[data-min-btn="${p.id}"]`);
    if (minBtn) {
      minBtn.textContent = isMin ? '▢' : '─';
      minBtn.title = isMin ? 'Restore pane' : 'Minimize pane';
      minBtn.setAttribute('aria-label', (isMin ? 'Restore ' : 'Minimize ') + p.title);
      minBtn.setAttribute('aria-pressed', isMin ? 'true' : 'false');
      minBtn.classList.toggle('active', isMin);
    }
  }
}

function updateDockGrid() {
  const zLeft = document.getElementById('zone-left');
  const zCenter = document.getElementById('zone-center');
  const zBottom = document.getElementById('zone-bottom');
  const sV = document.getElementById('splitV');
  const sH = document.getElementById('splitH');
  const visibleIn = z => Array.from(z.querySelectorAll(':scope > .win:not(.closed):not(.floating)'));
  const leftPanes = visibleIn(zLeft);
  const centerPanes = visibleIn(zCenter);
  const bottomPanes = visibleIn(zBottom);
  const hasLeft = leftPanes.length > 0;
  const hasCenter = centerPanes.length > 0;
  const hasBottom = bottomPanes.length > 0;

  zLeft.style.display = hasLeft ? 'flex' : 'none';
  sV.style.display = (hasLeft && (hasCenter || hasBottom)) ? 'block' : 'none';
  zCenter.style.display = hasCenter ? 'flex' : 'none';
  zBottom.style.display = hasBottom ? 'flex' : 'none';
  sH.style.display = (hasCenter && hasBottom) ? 'block' : 'none';

  const leftMin = hasLeft && leftPanes.every(w => w.classList.contains('minimized'));
  const centerMin = hasCenter && centerPanes.every(w => w.classList.contains('minimized'));
  const bottomMin = hasBottom && bottomPanes.every(w => w.classList.contains('minimized'));

  grid.style.gridTemplateColumns = !hasLeft
    ? '0px 0px 1fr'
    : (leftMin ? 'auto 4px 1fr' : `${dockState.leftWidth}px 4px 1fr`);

  if (!hasCenter && !hasBottom) {
    grid.style.gridTemplateRows = '1fr 0px 0px';
  } else if (hasCenter && !hasBottom) {
    grid.style.gridTemplateRows = '1fr 0px 0px';
  } else if (!hasCenter && hasBottom) {
    grid.style.gridTemplateRows = '0px 0px 1fr';
  } else if (bottomMin && !centerMin) {
    grid.style.gridTemplateRows = '1fr 4px auto';
  } else if (centerMin && !bottomMin) {
    grid.style.gridTemplateRows = 'auto 4px 1fr';
  } else if (centerMin && bottomMin) {
    grid.style.gridTemplateRows = 'auto 4px auto';
  } else {
    grid.style.gridTemplateRows = `1fr 4px ${dockState.bottomHeight}px`;
  }
}

function renderPaneControls() {
  const bar = document.getElementById('restoreBar');
  const chips = document.getElementById('restoreChips');
  const menuBtn = document.getElementById('panesMenuBtn');
  const menu = document.getElementById('panesMenu');

  const inactive = PANE_META.filter(p => dockState.closed[p.id] || dockState.minimized[p.id]);
  bar.classList.toggle('visible', inactive.length > 0);
  chips.innerHTML = inactive.map(p => {
    const state = dockState.closed[p.id] ? 'Closed' : 'Minimized';
    return `<button type="button" class="restore-chip" onclick="restorePane('${p.id}')" title="Restore ${esc(p.title)}"><span class="chip-state">${state}</span><span>${esc(p.title)}</span><span>↺</span></button>`;
  }).join('');

  menuBtn.textContent = inactive.length ? `Panes (${inactive.length}) ▾` : 'Panes ▾';
  menu.innerHTML = PANE_META.map(p => {
    const w = document.getElementById(p.id);
    const isClosed = !!dockState.closed[p.id];
    const isMin = !isClosed && !!dockState.minimized[p.id];
    const isFloat = !isClosed && w && w.classList.contains('floating');
    const stateLabel = isClosed ? 'Closed' : isMin ? 'Minimized' : isFloat ? 'Floating' : 'Open';
    const pillCls = isClosed || isMin ? 'p-obs' : 'p-att';
    const actions = isClosed
      ? `<button type="button" class="win-btn" onclick="restorePane('${p.id}')">Reopen</button>`
      : isMin
        ? `<button type="button" class="win-btn" onclick="restorePane('${p.id}')">Restore</button><button type="button" class="win-btn win-close-btn" onclick="closePane('${p.id}')">Close</button>`
        : `<button type="button" class="win-btn" onclick="toggleMinimize('${p.id}')">Minimize</button><button type="button" class="win-btn win-close-btn" onclick="closePane('${p.id}')">Close</button>`;
    return `<div class="panes-menu-item" role="menuitem">
      <div class="panes-menu-meta"><span class="pill ${pillCls}">${stateLabel}</span><span class="panes-menu-title">${esc(p.title)}</span></div>
      <div class="panes-menu-actions">${actions}</div>
    </div>`;
  }).join('') + `<div class="panes-menu-sep"></div>
    <div class="panes-menu-item">
      <span style="color:#94A3B8">All Panes</span>
      <div class="panes-menu-actions">
        <button type="button" class="win-btn" onclick="restoreAllPanes(); closePanesMenu();">Restore All</button>
        <button type="button" class="win-btn" onclick="resetDockLayout(); closePanesMenu();">Reset Layout</button>
      </div>
    </div>`;
}

function togglePanesMenu(e) {
  e?.stopPropagation();
  const menu = document.getElementById('panesMenu');
  const btn = document.getElementById('panesMenuBtn');
  const open = menu.hasAttribute('hidden');
  if (open) {
    renderPaneControls();
    menu.removeAttribute('hidden');
    btn.setAttribute('aria-expanded', 'true');
  } else {
    closePanesMenu();
  }
}

function closePanesMenu() {
  const menu = document.getElementById('panesMenu');
  const btn = document.getElementById('panesMenuBtn');
  if (menu && !menu.hasAttribute('hidden')) {
    menu.setAttribute('hidden', '');
    btn?.setAttribute('aria-expanded', 'false');
  }
}

function dockToSavedZone(winId) {
  const win = document.getElementById(winId);
  const zone = VALID_ZONES.includes(dockState.zones[winId]) ? dockState.zones[winId] : DEFAULT_DOCK[winId];
  const z = document.getElementById('zone-' + zone);
  if (win && z && !win.classList.contains('floating')) z.appendChild(win);
}

function loadDock() {
  dockState = readDockState();
  for (const p of PANE_META) dockToSavedZone(p.id);
  applyPaneStates();
  updateDockGrid();
  renderPaneControls();
}

function resetDockLayout() {
  localStorage.removeItem('hil_dock_v1');
  document.querySelectorAll('.win.floating').forEach(w => {
    w.classList.remove('floating');
    w.style.left = ''; w.style.top = '';
  });
  loadDock();
}

function toggleMinimize(winId) {
  if (dockState.closed[winId]) {
    delete dockState.closed[winId];
    delete dockState.minimized[winId];
    dockToSavedZone(winId);
  } else if (dockState.minimized[winId]) {
    delete dockState.minimized[winId];
  } else {
    dockState.minimized[winId] = true;
  }
  saveDockState();
  applyPaneStates();
  updateDockGrid();
  renderPaneControls();
}

function closePane(winId) {
  const w = document.getElementById(winId);
  if (w && w.classList.contains('floating')) {
    w.classList.remove('floating');
    w.style.left = ''; w.style.top = '';
  }
  dockState.closed[winId] = true;
  delete dockState.minimized[winId];
  dockToSavedZone(winId);
  saveDockState();
  applyPaneStates();
  updateDockGrid();
  renderPaneControls();
}

function restorePane(winId) {
  delete dockState.closed[winId];
  delete dockState.minimized[winId];
  dockToSavedZone(winId);
  saveDockState();
  applyPaneStates();
  updateDockGrid();
  renderPaneControls();
}

function restoreAllPanes() {
  dockState.minimized = {};
  dockState.closed = {};
  for (const p of PANE_META) dockToSavedZone(p.id);
  saveDockState();
  applyPaneStates();
  updateDockGrid();
  renderPaneControls();
}

function toggleFloat(winId) {
  const w = document.getElementById(winId);
  if (!w) return;
  if (w.classList.contains('floating')) {
    w.classList.remove('floating');
    w.style.left = ''; w.style.top = '';
    dockToSavedZone(winId);
  } else {
    w.classList.add('floating');
    w.style.left = '120px'; w.style.top = '80px';
    document.body.appendChild(w);
  }
  updateDockGrid();
  renderPaneControls();
}

// Drag & drop docking between zones
document.querySelectorAll('.win').forEach(w => {
  w.addEventListener('dragstart', e => {
    e.dataTransfer.setData('text/plain', w.id);
    w.classList.add('dragging');
  });
  w.addEventListener('dragend', () => w.classList.remove('dragging'));
});
document.querySelectorAll('.dock-zone').forEach(z => {
  z.addEventListener('dragover', e => { e.preventDefault(); z.classList.add('drag-over'); });
  z.addEventListener('dragleave', () => z.classList.remove('drag-over'));
  z.addEventListener('drop', e => {
    e.preventDefault();
    z.classList.remove('drag-over');
    const winId = e.dataTransfer.getData('text/plain');
    const w = document.getElementById(winId);
    if (!w) return;
    w.classList.remove('floating');
    w.style.left = ''; w.style.top = '';
    z.appendChild(w);
    dockState.zones[winId] = z.dataset.zone;
    saveDockState();
    updateDockGrid();
    renderPaneControls();
  });
});

// Resizable splitters
const grid = document.getElementById('dockGrid');
let dragSplit = null;
document.getElementById('splitV').addEventListener('pointerdown', () => dragSplit = 'v');
document.getElementById('splitH').addEventListener('pointerdown', () => dragSplit = 'h');
window.addEventListener('pointerup', () => {
  if (dragSplit) { dragSplit = null; saveDockState(); }
});
window.addEventListener('pointermove', e => {
  if (!dragSplit) return;
  if (dragSplit === 'v') {
    dockState.leftWidth = clampNum(e.clientX, 160, 420, DEFAULT_LEFT_WIDTH);
  } else {
    dockState.bottomHeight = clampNum(window.innerHeight - e.clientY, 120, 420, DEFAULT_BOTTOM_HEIGHT);
  }
  updateDockGrid();
});

document.addEventListener('click', e => {
  if (!e.target.closest('.panes-menu-wrap')) closePanesMenu();
});

function setStageMode(mode) {
  ['modeSplit','modeUart','modeTwin'].forEach(id => document.getElementById(id).classList.remove('active'));
  document.getElementById(mode === 'split' ? 'modeSplit' : mode === 'uart' ? 'modeUart' : 'modeTwin').classList.add('active');
  document.getElementById('twinSection').style.display = mode === 'uart' ? 'none' : 'block';
  document.getElementById('uartSection').style.display = mode === 'twin' ? 'none' : 'block';
}

function copyMcp() {
  const json = JSON.stringify({ mcpServers: { "ai-hil": { url: "http://127.0.0.1:7420/mcp" } } });
  navigator.clipboard?.writeText(json);
  const b = document.getElementById('copyMcpBtn');
  b.textContent = 'Copied MCP JSON ✓';
  setTimeout(() => { b.textContent = '127.0.0.1:7420/mcp · Copy JSON'; }, 1500);
}

function confirmCold() {
  const btn = document.getElementById('coldBtn');
  if (!coldArmed) {
    coldArmed = true;
    btn.textContent = 'Confirm Cold Reset?';
    setTimeout(() => { coldArmed = false; btn.innerHTML = 'Cold (D3) <span style="color:#94A3B8">Alt+C</span>'; }, 3000);
  } else {
    coldArmed = false;
    btn.innerHTML = 'Cold (D3) <span style="color:#94A3B8">Alt+C</span>';
    callTool('reset_target', { mode: 'cold' });
  }
}

async function callTool(tool, arguments) {
  if (tool === 'reset_target') {
    const w = document.getElementById(arguments.mode === 'cold' ? 'wireD3' : 'wireD2');
    const dot = document.getElementById(arguments.mode === 'cold' ? 'dotD3' : 'dotD2');
    w?.classList.add('wire-glow'); dot?.classList.add('glow-amber');
    setTimeout(() => { w?.classList.remove('wire-glow'); dot?.classList.remove('glow-amber'); }, 450);
  }
  await fetch('/api/tool', { method: 'POST', body: JSON.stringify({ tool, arguments }) });
  await refresh();
}
async function attachPort(port) {
  await fetch('/api/uart/attach', { method: 'POST', body: JSON.stringify({ port, baud_rate: 115200 }) });
  await refresh();
}
async function yieldPort(port) {
  await fetch('/api/uart/yield', { method: 'POST', body: JSON.stringify({ port }) });
  await refresh();
}
async function yieldAll() {
  await fetch('/api/uart/yield-all', { method: 'POST' });
  await refresh();
}
async function sendTx(port) {
  const inp = document.getElementById('tx-' + port);
  if (!inp || !inp.value) return;
  const data = inp.value; inp.value = '';
  await callTool('write_uart', { port, data, append_newline: true, read_ms: 400 });
}

function setFilter(f, btn) {
  tlFilter = f;
  btn.parentElement.querySelectorAll('.win-btn').forEach(b => b.classList.remove('active'));
  btn.classList.add('active');
  if (lastStatus) renderTimeline(lastStatus);
}

function renderUarts(d) {
  const gridEl = document.getElementById('uartGrid');
  gridEl.className = focusedPort ? 'uart-grid focus-one' : 'uart-grid';
  const attachedMap = d.attached_uarts || {};
  const anyAttached = Object.keys(attachedMap).length > 0;
  document.getElementById('yieldAllBtn').style.display = anyAttached ? 'inline-block' : 'none';

  const events = d.uart_events || [];
  const logs = d.tool_logs || [];

  gridEl.innerHTML = UARTS.filter(u => !focusedPort || focusedPort === u.port).map(u => {
    const isAtt = !!attachedMap[u.port];
    const paneCls = isAtt ? 'uart-pane pane-att' : 'uart-pane pane-obs';
    const pill = isAtt ? '<span class="pill p-att">ATTACHED · LOCKED</span>' : '<span class="pill p-obs">OBSERVER · FREE</span>';
    const btn = isAtt
      ? `<button class="win-btn yield" onclick="yieldPort('${u.port}')">Yield</button>`
      : `<button class="win-btn" onclick="attachPort('${u.port}')">Attach</button>`;
    const focusBtn = `<button class="win-btn" onclick="focusedPort = focusedPort==='${u.port}'?null:'${u.port}'; renderUarts(lastStatus);">${focusedPort==='${u.port}'?'2x2':'1x'}</button>`;

    const lines = isAtt ? attachedMap[u.port] : events.filter(e => e.port === u.port).map(e => `${e.direction==='TX'?'>>':'<<'} ${e.text}`);
    const markers = logs.filter(l => l.tool === 'reset_target').slice(-2).map(l => `<div class="marker">── ${new Date(l.timestamp_ms).toLocaleTimeString()} · ${l.source} ${l.tool}(${l.params?.mode||''}) ${l.duration_ms}ms ──</div>`).join('');

    const body = lines.length
      ? markers + lines.map(l => `<div>${esc(l)}</div>`).join('')
      : markers + `<span style="color:#64748B;">(${isAtt ? 'listening...' : 'non-locking · external tools can own ' + u.port})</span>`;

    const foot = isAtt
      ? `<input id="tx-${u.port}" placeholder="Send TX to ${u.port}..." onkeydown="if(event.key==='Enter')sendTx('${u.port}')" style="flex:1"><button class="win-btn" onclick="sendTx('${u.port}')">Send</button>`
      : `<span style="color:#64748B;font-size:10.5px;">Attach to lock &amp; send TX</span>`;

    return `<div class="${paneCls}">
      <div class="uart-head"><span class="mono">${u.port} · ${u.label}</span><div style="display:flex;gap:4px;align-items:center;">${pill}${btn}${focusBtn}</div></div>
      <div class="uart-log mono">${body}</div>
      <div class="uart-foot">${foot}</div>
    </div>`;
  }).join('');
}

function renderTimeline(d) {
  const listEl = document.getElementById('tlList');
  const logs = [...(d.tool_logs || [])].reverse().filter(l => tlFilter === 'all' || l.source === tlFilter);
  if (!logs.length) { listEl.innerHTML = '<div style="color:#64748B;padding:6px;">No tool calls recorded yet.</div>'; return; }
  listEl.innerHTML = logs.map(l => `
    <div class="tl-row ${selectedLogId === l.id ? 'sel' : ''}" onclick="selectedLogId=${l.id}; renderTimeline(lastStatus);">
      <span class="mono" style="color:#94A3B8">${new Date(l.timestamp_ms).toLocaleTimeString()}</span>
      <span class="pill p-obs">${esc(l.source)}</span>
      <span class="mono">${esc(l.tool)}</span>
      <span class="mono" style="color:#94A3B8;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;">${esc(JSON.stringify(l.params))}</span>
      <span class="mono" style="color:${l.ok ? '#10B981' : '#EF4444'}">${l.duration_ms}ms</span>
    </div>
  `).join('');
  const sel = logs.find(l => l.id === selectedLogId) || logs[0];
  document.getElementById('tlInspector').textContent = JSON.stringify({ params: sel.params, result: sel.result }, null, 2);
}

function esc(s) { return String(s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;'); }

async function startBootPipeline() {
  const btn = document.getElementById('bootBtn');
  if (btn) btn.disabled = true;
  await fetch('/api/boot', { method: 'POST', body: '{}' });
  await refresh();
}

function pulseResetTwin(mode) {
  const isCold = mode === 'cold';
  const w = document.getElementById(isCold ? 'wireD3' : 'wireD2');
  const dot = document.getElementById(isCold ? 'dotD3' : 'dotD2');
  const led = document.getElementById('rstStatLed');
  w?.classList.add('wire-glow');
  dot?.classList.add('glow-amber');
  if (led) led.setAttribute('fill', isCold ? '#EF4444' : '#F59E0B');
  setTimeout(() => {
    w?.classList.remove('wire-glow');
    dot?.classList.remove('glow-amber');
    if (led) led.setAttribute('fill', '#10B981');
  }, 600);
}

function renderBootPipeline(d) {
  const bp = d.boot_pipeline;
  if (!bp) return;

  if (lastAnimatedResetId === null) {
    lastAnimatedResetId = bp.last_reset_id || 0;
  } else if ((bp.last_reset_id || 0) > lastAnimatedResetId) {
    lastAnimatedResetId = bp.last_reset_id;
    pulseResetTwin(bp.last_reset_mode || 'warm');
  }

  const btn = document.getElementById('bootBtn');
  if (btn) {
    btn.disabled = !!bp.active;
    btn.textContent = bp.active ? 'Booting UART...' : 'Boot Hello World (UART)';
  }

  const stepsEl = document.getElementById('bootSteps');
  if (stepsEl && Array.isArray(bp.steps)) {
    stepsEl.innerHTML = bp.steps.map(s => {
      const cls = s.status === 'done' ? 'bs-done' : s.status === 'active' ? 'bs-active' : s.status === 'error' ? 'bs-error' : '';
      return `<span class="boot-step ${cls}">${esc(s.label)}</span>`;
    }).join('');
  }

  const fileEl = document.getElementById('bootFileLabel');
  if (fileEl) {
    fileEl.textContent = bp.error ? `Error: ${bp.error}` : (bp.current_file || bp.stage || 'idle');
    fileEl.style.color = bp.error ? '#FCA5A5' : '#CBD5E1';
  }
  const pctEl = document.getElementById('bootPctLabel');
  if (pctEl) pctEl.textContent = `${bp.progress_pct || 0}%`;
  const fillEl = document.getElementById('bootProgFill');
  if (fillEl) fillEl.style.width = `${bp.progress_pct || 0}%`;

  const cores = bp.core_states || {};
  for (const [k, id] of [['rbl','soc-rbl'],['r5f','soc-r5f'],['m4f','soc-m4f'],['a53','soc-a53']]) {
    const el = document.getElementById(id);
    if (!el) continue;
    const st = cores[k] || 'idle';
    el.setAttribute('class', st === 'running' ? 'soc-running' : st === 'loading' ? 'soc-loading' : 'soc-idle');
  }

  const trace = document.getElementById('uartDataTrace');
  if (trace) {
    const transferring = bp.active && ['rbl_ready', 'sbl_uart', 'appimages'].includes(bp.stage);
    trace.classList.toggle('uart-trace-active', transferring);
  }

  const attached = d.attached_uarts || {};
  for (const p of ['COM9', 'COM10', 'COM11', 'COM12']) {
    const dot = document.getElementById('ft-' + p);
    if (!dot) continue;
    const activeTransfer = p === 'COM9' && bp.active && ['rbl_ready', 'sbl_uart', 'appimages'].includes(bp.stage);
    dot.setAttribute('fill', activeTransfer ? '#38BDF8' : attached[p] ? '#10B981' : '#475569');
  }
}

async function refresh() {
  const r = await fetch('/api/status');
  const d = await r.json();
  lastStatus = d;
  document.getElementById('boardName').textContent = `${d.board.display_name} (${d.board.soc})`;
  document.getElementById('portsList').textContent = d.ports.length ? d.ports.join('\n') : 'No COM ports';
  renderBootPipeline(d);
  renderUarts(d);
  renderTimeline(d);
}

async function pollLoop() {
  try {
    await refresh();
  } finally {
    const delay = lastStatus?.boot_pipeline?.active ? 350 : 2500;
    pollTimer = setTimeout(pollLoop, delay);
  }
}

window.addEventListener('keydown', e => {
  if (e.altKey && e.key.toLowerCase() === 'w') { e.preventDefault(); callTool('reset_target', { mode: 'warm' }); }
  if (e.altKey && e.key.toLowerCase() === 'c') { e.preventDefault(); confirmCold(); }
  if (e.altKey && e.key.toLowerCase() === 'y') { e.preventDefault(); yieldAll(); }
  if (e.altKey && ['1','2','3','4'].includes(e.key)) { e.preventDefault(); focusedPort = UARTS[Number(e.key)-1].port; renderUarts(lastStatus); }
  if (e.key === 'Escape') {
    const menu = document.getElementById('panesMenu');
    if (menu && !menu.hasAttribute('hidden')) { closePanesMenu(); return; }
    if (focusedPort) { focusedPort = null; renderUarts(lastStatus); }
  }
});

loadDock();
pollLoop();
</script>
</body>
</html>
"##;

#[cfg(test)]
mod tests {
    use super::{
        apply_parsed_boot_line, parse_boot_line, BootLineKind, BootPipelineState, INDEX_HTML,
    };

    #[test]
    fn studio_html_has_pane_minimize_close_and_restore_controls() {
        for win_id in ["win-rails", "win-stage", "win-timeline"] {
            assert!(
                INDEX_HTML.contains(&format!("toggleMinimize('{win_id}')")),
                "missing minimize control for {win_id}"
            );
            assert!(
                INDEX_HTML.contains(&format!("closePane('{win_id}')")),
                "missing close control for {win_id}"
            );
        }
        assert!(INDEX_HTML.contains("id=\"panesMenuBtn\""));
        assert!(INDEX_HTML.contains("id=\"panesMenu\""));
        assert!(INDEX_HTML.contains("id=\"restoreBar\""));
        assert!(INDEX_HTML.contains("restoreAllPanes()"));
        assert!(INDEX_HTML.contains("resetDockLayout()"));
        assert!(INDEX_HTML.contains("hil_dock_v1"));
    }

    #[test]
    fn studio_html_has_boot_pipeline_and_twin_elements() {
        for id in [
            "bootPipelineBar",
            "bootBtn",
            "bootSteps",
            "bootFileLabel",
            "bootPctLabel",
            "bootProgFill",
            "soc-rbl",
            "soc-r5f",
            "soc-m4f",
            "soc-a53",
            "uartDataTrace",
            "ft-COM9",
            "ft-COM10",
            "ft-COM11",
            "ft-COM12",
            "rstStatLed",
        ] {
            assert!(
                INDEX_HTML.contains(&format!("id=\"{id}\"")),
                "missing twin/pipeline element id={id}"
            );
        }
        assert!(INDEX_HTML.contains("SW1/SW2: UART BOOT"));
        assert!(INDEX_HTML.contains("Boot Hello World (UART)"));
        assert!(INDEX_HTML.contains("/api/boot"));
    }

    #[test]
    fn parse_boot_line_handles_sbl_appimages_and_tqdm() {
        let p1 = parse_boot_line("Executing command: python uart_bootloader.py -p COM9");
        assert_eq!(p1.kind, Some(BootLineKind::ExecutingCommand));
        assert_eq!(p1.progress_pct, None);

        let p2 = parse_boot_line(
            "Sending sbl_prebuilt/am62x-sk/sbl_uart.release.tiimage:  42%|████      | 120/285",
        );
        assert_eq!(p2.kind, Some(BootLineKind::SblTransfer));
        assert_eq!(p2.file.as_deref(), Some("sbl_uart.release.tiimage"));
        assert_eq!(p2.progress_pct, Some(42));

        let p3 = parse_boot_line(
            "Sending ../../examples/hello_world/am62x-sk/m4fss0-0_freertos/ti-arm-clang/hello_world.release.appimage: 100%|██████████| 500/500",
        );
        assert_eq!(p3.kind, Some(BootLineKind::M4fAppimage));
        assert_eq!(
            p3.file.as_deref(),
            Some("m4fss0-0/hello_world.release.appimage")
        );
        assert_eq!(p3.progress_pct, Some(100));

        let p4 = parse_boot_line(
            "Sending ../../examples/hello_world/am62x-sk/r5fss0-0_freertos/ti-arm-clang/hello_world.release.appimage:  75%|███████▌  |",
        );
        assert_eq!(p4.kind, Some(BootLineKind::R5fAppimage));
        assert_eq!(
            p4.file.as_deref(),
            Some("r5fss0-0/hello_world.release.appimage")
        );
        assert_eq!(p4.progress_pct, Some(75));

        let mut bp = BootPipelineState::default();
        apply_parsed_boot_line(&mut bp, &p2);
        assert_eq!(bp.stage, "sbl_uart");
        assert_eq!(bp.progress_pct, 42);
        assert_eq!(bp.core_states.rbl, "running");
        assert_eq!(bp.steps[1].status, "done");
        assert_eq!(bp.steps[2].status, "active");

        apply_parsed_boot_line(&mut bp, &p3);
        assert_eq!(bp.stage, "appimages");
        assert_eq!(bp.core_states.m4f, "loading");
        assert_eq!(bp.steps[2].status, "done");
        assert_eq!(bp.steps[3].status, "active");

        apply_parsed_boot_line(&mut bp, &p4);
        assert_eq!(bp.core_states.r5f, "loading");
        assert_eq!(bp.progress_pct, 75);
    }

    #[test]
    fn parse_boot_line_marks_error_on_xmodem_failure() {
        let e1 = parse_boot_line("send error: error_count reached 10, aborting.");
        assert_eq!(e1.kind, Some(BootLineKind::Error));
        assert_eq!(
            e1.error.as_deref(),
            Some("send error: error_count reached 10, aborting.")
        );

        let e2 = parse_boot_line("[ERROR] XMODEM send failed");
        assert_eq!(e2.kind, Some(BootLineKind::Error));
        assert_eq!(e2.error.as_deref(), Some("[ERROR] XMODEM send failed"));

        let mut bp = BootPipelineState {
            active: true,
            ..Default::default()
        };
        let sbl = parse_boot_line("Sending sbl_uart.release.tiimage: 10%|█         | 10/100");
        apply_parsed_boot_line(&mut bp, &sbl);
        assert_eq!(bp.steps[2].status, "active");

        apply_parsed_boot_line(&mut bp, &e1);
        assert_eq!(bp.stage, "error");
        assert!(!bp.active);
        assert_eq!(
            bp.error.as_deref(),
            Some("send error: error_count reached 10, aborting.")
        );
        assert_eq!(bp.steps[2].status, "error");

        // Subsequent error line preserves the first error message.
        apply_parsed_boot_line(&mut bp, &e2);
        assert_eq!(bp.stage, "error");
        assert!(!bp.active);
        assert_eq!(
            bp.error.as_deref(),
            Some("send error: error_count reached 10, aborting.")
        );

        // Subsequent non-error line does not clear error state.
        let app = parse_boot_line("Application load SUCCESS");
        assert_eq!(app.kind, Some(BootLineKind::AppLoadSuccess));
        apply_parsed_boot_line(&mut bp, &app);
        assert_eq!(bp.stage, "error");
        assert!(!bp.app_load_success);
    }
}
