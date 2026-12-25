use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use hil_core::usb_dfu::{self, DfuBootStatus};
use hil_core::{PluginRegistry, ResetOrchestrator};
use hil_mcp::{find_uart_busy_processes, force_kill_pid, BusyProcessInfo, McpServer};
use hil_plugins::reset::firmata;
use hil_proto::{BoardProfile, UartConfig};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;
use tokio::sync::Mutex;

const MAX_PANE_LINES: usize = 400;
const MAX_STREAM_CHUNKS: usize = 2000;
const MAX_STREAM_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, Serialize)]
struct StreamChunk {
    seq: u64,
    text: String,
}

#[derive(Default)]
struct UartStreamBuffer {
    next_seq: u64,
    rx_bytes: u64,
    total_bytes: usize,
    generation: u64,
    chunks: VecDeque<StreamChunk>,
}

impl UartStreamBuffer {
    fn push_text(&mut self, text: String) -> Option<StreamChunk> {
        if text.is_empty() {
            return None;
        }
        self.next_seq += 1;
        let seq = self.next_seq;
        self.total_bytes += text.len();
        let chunk = StreamChunk { seq, text };
        self.chunks.push_back(chunk.clone());
        while self.chunks.len() > MAX_STREAM_CHUNKS
            || (self.total_bytes > MAX_STREAM_BYTES && self.chunks.len() > 1)
        {
            if let Some(old) = self.chunks.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(old.text.len());
            }
        }
        Some(chunk)
    }

    fn clear(&mut self) {
        self.chunks.clear();
        self.total_bytes = 0;
        self.generation += 1;
    }

    fn snapshot(&self) -> UartStreamSnapshot {
        UartStreamSnapshot {
            seq: self.next_seq,
            generation: self.generation,
            rx_bytes: self.rx_bytes,
            chunks: self.chunks.iter().cloned().collect(),
        }
    }

    fn lines_snapshot(&self, max_lines: usize) -> Vec<String> {
        let mut combined = String::with_capacity(self.total_bytes);
        for c in &self.chunks {
            combined.push_str(&c.text);
        }
        let mut lines: Vec<String> = combined
            .split('\n')
            .map(|l| l.trim_end_matches('\r').to_string())
            .collect();
        if lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        if lines.len() > max_lines {
            lines.drain(..lines.len() - max_lines);
        }
        lines
    }
}

#[derive(Clone, Debug, Serialize)]
struct UartStreamSnapshot {
    seq: u64,
    generation: u64,
    rx_bytes: u64,
    chunks: Vec<StreamChunk>,
}

#[derive(Default)]
struct Utf8StreamDecoder {
    pending: Vec<u8>,
}

impl Utf8StreamDecoder {
    fn push_bytes(&mut self, bytes: &[u8]) -> String {
        self.pending.extend_from_slice(bytes);
        let mut out = String::new();
        loop {
            match std::str::from_utf8(&self.pending) {
                Ok(valid) => {
                    out.push_str(valid);
                    self.pending.clear();
                    break;
                }
                Err(err) => {
                    let valid_up_to = err.valid_up_to();
                    if valid_up_to > 0 {
                        if let Ok(valid) = std::str::from_utf8(&self.pending[..valid_up_to]) {
                            out.push_str(valid);
                        }
                    }
                    if let Some(error_len) = err.error_len() {
                        out.push('\u{FFFD}');
                        self.pending.drain(..valid_up_to + error_len);
                    } else {
                        if valid_up_to > 0 {
                            self.pending.drain(..valid_up_to);
                        }
                        break;
                    }
                }
            }
        }
        out
    }

    fn flush_lossy(&mut self) -> String {
        if self.pending.is_empty() {
            return String::new();
        }
        let s = String::from_utf8_lossy(&self.pending).into_owned();
        self.pending.clear();
        s
    }
}

fn normalize_tx_bytes(data: &str, eol: &str, raw: bool) -> Vec<u8> {
    if raw {
        return data.as_bytes().to_vec();
    }
    let target_eol = if eol.eq_ignore_ascii_case("lf") {
        "\n"
    } else {
        "\r\n"
    };
    let lf_norm = data.replace("\r\n", "\n").replace('\r', "\n");
    let mut normalized = if target_eol == "\r\n" {
        lf_norm.replace('\n', "\r\n")
    } else {
        lf_norm
    };
    if !normalized.ends_with(target_eol) {
        normalized.push_str(target_eol);
    }
    normalized.into_bytes()
}

#[derive(Clone, Debug)]
enum WsUartEvent {
    Rx(StreamChunk),
    Cleared(u64),
    Detached,
}

struct AttachedUart {
    running: Arc<AtomicBool>,
    stream: Arc<StdMutex<UartStreamBuffer>>,
    tx_sender: std::sync::mpsc::Sender<Vec<u8>>,
    broadcast_tx: tokio::sync::broadcast::Sender<WsUartEvent>,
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

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
struct ResolvedInterfaces {
    reset_port: Option<String>,
    uarts: Vec<UartConfig>,
}

fn default_am62x_uarts() -> Vec<UartConfig> {
    vec![
        UartConfig {
            port: "COM9".to_string(),
            label: "Main UART0 (RBL/SBL)".to_string(),
            role: Some("main".to_string()),
            baud_rate: default_baud(),
            auto_attach: false,
        },
        UartConfig {
            port: "COM10".to_string(),
            label: "WKUP UART0".to_string(),
            role: Some("wkup".to_string()),
            baud_rate: default_baud(),
            auto_attach: false,
        },
        UartConfig {
            port: "COM11".to_string(),
            label: "MCU UART0".to_string(),
            role: Some("mcu".to_string()),
            baud_rate: default_baud(),
            auto_attach: false,
        },
        UartConfig {
            port: "COM12".to_string(),
            label: "M4F / Main1".to_string(),
            role: Some("m4f".to_string()),
            baud_rate: default_baud(),
            auto_attach: false,
        },
    ]
}

fn resolve_uarts(profile: &BoardProfile) -> Vec<UartConfig> {
    if !profile.uarts.is_empty() {
        profile.uarts.clone()
    } else {
        default_am62x_uarts()
    }
}

fn resolve_reset_port(profile: &BoardProfile) -> Option<String> {
    profile
        .reset_chain
        .iter()
        .find(|s| s.plugin == "firmata" && s.enabled)
        .or_else(|| profile.reset_chain.iter().find(|s| s.plugin == "firmata"))
        .and_then(|s| s.config.get("port").and_then(Value::as_str))
        .map(str::to_string)
}

fn resolve_firmata_preconnect(profile: &BoardProfile) -> Option<(String, u32, Vec<u8>)> {
    let mut port: Option<String> = None;
    let mut baud = 57_600u32;
    let mut pins = vec![2u8, 3u8];
    for step in profile
        .reset_chain
        .iter()
        .filter(|s| s.plugin == "firmata" && s.enabled)
    {
        let keep_open = step
            .config
            .get("keep_open")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        if !keep_open {
            continue;
        }
        let step_port = step
            .config
            .get("port")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|p| !p.is_empty())?;
        if port.is_none() {
            port = Some(step_port.to_string());
            if let Some(b) = step.config.get("baud_rate").and_then(Value::as_u64) {
                baud = b as u32;
            }
        }
        if let Some(pin) = step.config.get("pin").and_then(Value::as_u64) {
            let p = pin as u8;
            if !pins.contains(&p) {
                pins.push(p);
            }
        }
    }
    port.map(|p| (p, baud, pins))
}

fn resolve_uart_by_role<'a>(uarts: &'a [UartConfig], role: &str) -> Option<&'a UartConfig> {
    uarts
        .iter()
        .find(|u| u.role.as_deref().is_some_and(|r| r.eq_ignore_ascii_case(role)))
}

fn resolve_main_uart(uarts: &[UartConfig]) -> Option<&UartConfig> {
    resolve_uart_by_role(uarts, "main").or_else(|| uarts.first())
}

fn resolve_boot_uart_port(uarts: &[UartConfig]) -> String {
    resolve_main_uart(uarts)
        .map(|u| u.port.clone())
        .unwrap_or_default()
}

fn resolve_verify_uarts(uarts: &[UartConfig]) -> Vec<&UartConfig> {
    uarts
        .iter()
        .filter(|u| {
            u.role.as_deref().is_some_and(|r| {
                r.eq_ignore_ascii_case("wkup") || r.eq_ignore_ascii_case("mcu")
            })
        })
        .collect()
}

fn resolve_baud_for_port(uarts: &[UartConfig], port: &str) -> u32 {
    uarts
        .iter()
        .find(|u| u.port.eq_ignore_ascii_case(port))
        .map(|u| u.baud_rate)
        .unwrap_or_else(default_baud)
}

fn resolve_interfaces(profile: &BoardProfile) -> ResolvedInterfaces {
    ResolvedInterfaces {
        reset_port: resolve_reset_port(profile),
        uarts: resolve_uarts(profile),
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
    verify_baselines: HashMap<String, usize>,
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
            steps: initial_boot_steps(None),
            verify_baselines: HashMap::new(),
            app_load_success: false,
        }
    }
}

fn initial_boot_steps(main_port: Option<&str>) -> Vec<BootStepStatus> {
    let rbl_label = match main_port.filter(|p| !p.trim().is_empty()) {
        Some(port) => format!("RBL Ready ({})", port),
        None => "RBL Ready".to_string(),
    };
    vec![
        BootStepStatus {
            id: "reset".to_string(),
            label: "Reset (D2)".to_string(),
            status: "idle".to_string(),
            detail: None,
        },
        BootStepStatus {
            id: "rbl".to_string(),
            label: rbl_label,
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

const DEFAULT_AUTO_BURST_DURATION_S: f64 = 0.25;
const DEFAULT_AUTO_BURST_INTERVAL_MS: u64 = 25;

#[derive(Clone, Debug, Serialize)]
struct AutoBurstState {
    enabled: bool,
    interval_ms: u64,
    duration_s: f64,
    generation: u64,
    last_error: Option<String>,
}

impl Default for AutoBurstState {
    fn default() -> Self {
        Self {
            enabled: false,
            interval_ms: DEFAULT_AUTO_BURST_INTERVAL_MS,
            duration_s: DEFAULT_AUTO_BURST_DURATION_S,
            generation: 0,
            last_error: None,
        }
    }
}

struct AppState {
    mcp: Arc<McpServer>,
    bind_addr: String,
    busy: Mutex<()>,
    logic_busy: Mutex<()>,
    attached_uarts: StdMutex<HashMap<String, AttachedUart>>,
    boot_pipeline: StdMutex<BootPipelineState>,
    auto_burst: StdMutex<AutoBurstState>,
}

#[derive(Deserialize)]
struct DfuBootRequest {
    image_directory: PathBuf,
    #[serde(default = "default_dfu_reset_mode")]
    reset_mode: String,
    #[serde(default = "default_true")]
    verify_prompt: bool,
    #[serde(default = "default_dfu_prompt_timeout_s")]
    prompt_timeout_s: u64,
}

fn default_dfu_reset_mode() -> String {
    "auto".to_string()
}

fn default_true() -> bool {
    true
}

fn default_dfu_prompt_timeout_s() -> u64 {
    12
}

async fn run_dfu_boot(state: Arc<AppState>, request: DfuBootRequest) {
    let _hardware = state.busy.lock().await;
    let started = Instant::now();
    let uarts = resolve_uarts(&state.mcp.profile);
    let uart = resolve_main_uart(&uarts);
    let uart_port = uart.map(|u| u.port.clone());
    let baseline = uart.and_then(|uart| {
        state.attach_uart(&uart.port, uart.baud_rate).ok()?;
        state
            .attached_streams_snapshot()
            .get(&uart.port)
            .map(|snapshot| snapshot.seq)
    });

    state.mcp.update_dfu_boot_status(|status| {
        status.uart_port = uart_port.clone();
        status.image_directory = Some(request.image_directory.to_string_lossy().into_owned());
        status.prompt_verified = false;
        status.elapsed_ms = None;
    });

    let reset_mode = match request.reset_mode.as_str() {
        "none" => None,
        "cold" => Some("cold"),
        "warm" => Some("warm"),
        _ => state.mcp.resolve_auto_dfu_reset_mode(),
    };

    if let Some(mode) = reset_mode {
        state.mcp.update_dfu_boot_status(|status| {
            status.message = format!("Resetting target via Firmata ({mode})");
        });
        if let Err(error) = state
            .mcp
            .invoke_tool_logged("gui", "reset_target", &serde_json::json!({ "mode": mode }))
            .await
        {
            let elapsed = started.elapsed().as_millis() as u64;
            state.mcp.update_dfu_boot_status(|status| {
                status.active = false;
                status.failed = true;
                status.message = format!("Firmata {mode} reset failed: {error:#}");
                status.elapsed_ms = Some(elapsed);
            });
            return;
        }
        tokio::time::sleep(Duration::from_millis(600)).await;
    }

    let transfers = usb_dfu::boot(&request.image_directory, |stage, message| {
        let s1 = stage + 1;
        state.mcp.update_dfu_boot_status(|status| {
            status.stage = s1;
            status.stage_name = usb_dfu::stage_name_for(s1).to_string();
            status.message = message;
        });
    })
    .await;

    let mut prompt_verified = false;
    let result = match (transfers, request.verify_prompt, uart, baseline) {
        (Err(error), _, _, _) => Err(error),
        (Ok(()), false, _, _) => Ok("All three DFU transfers completed (prompt verification skipped)".to_string()),
        (Ok(()), true, Some(uart), Some(baseline)) => {
            state.mcp.update_dfu_boot_status(|status| {
                status.message = format!(
                    "Transfers complete. Waiting for the U-Boot prompt on {}",
                    uart.port
                );
            });
            let deadline = Instant::now() + Duration::from_secs(request.prompt_timeout_s.max(1));
            let mut interrupted = false;
            loop {
                let snapshots = state.attached_streams_snapshot();
                if let Some(snapshot) = snapshots.get(&uart.port) {
                    let fresh: String = snapshot
                        .chunks
                        .iter()
                        .filter(|chunk| chunk.seq > baseline)
                        .map(|chunk| chunk.text.as_str())
                        .collect();
                    if fresh.lines().any(|line| line.trim_start().starts_with("=>")) {
                        prompt_verified = true;
                        break Ok(format!("U-Boot prompt verified on {}", uart.port));
                    }
                    if !interrupted
                        && (fresh.contains("Hit any key") || fresh.contains("stop autoboot"))
                    {
                        interrupted = state.tx_uart(&uart.port, " ", "", true).is_ok();
                    }
                }
                if Instant::now() >= deadline {
                    break Err(anyhow::anyhow!(
                        "All three DFU transfers completed, but no U-Boot prompt appeared on {}. Check the main UART log and board boot output",
                        uart.port
                    ));
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
        (Ok(()), true, _, _) => Err(anyhow::anyhow!(
            "All three DFU transfers completed. Attach the main UART to verify the U-Boot prompt"
        )),
    };
    let elapsed = started.elapsed().as_millis() as u64;
    state.mcp.update_dfu_boot_status(|status| {
        status.active = false;
        status.failed = result.is_err();
        status.prompt_verified = prompt_verified;
        status.elapsed_ms = Some(elapsed);
        if result.is_ok() {
            status.stage = 3;
            status.stage_name = usb_dfu::stage_name_for(3).to_string();
        }
        status.message = result.unwrap_or_else(|error| format!("{error:#}"));
    });
}

#[derive(Deserialize)]
struct BootReq {
    #[serde(default)]
    port: Option<String>,
    #[serde(default = "default_boot_config")]
    config: String,
    #[serde(default = "default_boot_script")]
    script: String,
}

impl Default for BootReq {
    fn default() -> Self {
        Self {
            port: None,
            config: default_boot_config(),
            script: default_boot_script(),
        }
    }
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

#[derive(Deserialize, Default)]
struct PortReq {
    #[serde(default)]
    port: Option<String>,
    #[serde(default)]
    baud_rate: Option<u32>,
}

fn default_baud() -> u32 {
    115_200
}

#[derive(Deserialize)]
struct UartTxReq {
    port: String,
    data: String,
    #[serde(default = "default_eol")]
    eol: String,
    #[serde(default)]
    raw: bool,
}

fn default_eol() -> String {
    "crlf".to_string()
}

#[derive(Deserialize)]
struct UartClearReq {
    port: String,
}

#[derive(Deserialize)]
struct ForceKillReq {
    port: String,
    #[serde(default)]
    pid: Option<u32>,
    #[serde(default)]
    reattach: bool,
    #[serde(default)]
    baud_rate: Option<u32>,
}

fn is_port_busy_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("access is denied")
        || lower.contains("busy")
        || lower.contains("in use")
        || lower.contains("permission")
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

        let stream = Arc::new(StdMutex::new(UartStreamBuffer::default()));
        let running = Arc::new(AtomicBool::new(true));
        let (tx_sender, tx_rx) = std::sync::mpsc::channel::<Vec<u8>>();
        let (broadcast_tx, _) = tokio::sync::broadcast::channel::<WsUartEvent>(1024);

        let mut port = serialport::new(port_name, baud)
            .timeout(Duration::from_millis(25))
            .open()
            .map_err(|e| anyhow::anyhow!("Failed to attach {}: {}", port_name, e))?;
        let _ = port.write_data_terminal_ready(true);
        let _ = port.write_request_to_send(true);

        let stream_bg = stream.clone();
        let running_bg = running.clone();
        let bcast_bg = broadcast_tx.clone();
        std::thread::spawn(move || {
            let mut raw = [0u8; 512];
            let mut decoder = Utf8StreamDecoder::default();
            while running_bg.load(Ordering::SeqCst) {
                while let Ok(tx_bytes) = tx_rx.try_recv() {
                    let _ = port.write_all(&tx_bytes);
                    let _ = port.flush();
                }
                match port.read(&mut raw) {
                    Ok(0) => {}
                    Ok(n) => {
                        let text = decoder.push_bytes(&raw[..n]);
                        let chunk_opt = if let Ok(mut guard) = stream_bg.lock() {
                            guard.rx_bytes += n as u64;
                            guard.push_text(text)
                        } else {
                            None
                        };
                        if let Some(chunk) = chunk_opt {
                            let _ = bcast_bg.send(WsUartEvent::Rx(chunk));
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                    Err(_) => break,
                }
            }
            let tail = decoder.flush_lossy();
            if !tail.is_empty() {
                let chunk_opt = if let Ok(mut guard) = stream_bg.lock() {
                    guard.push_text(tail)
                } else {
                    None
                };
                if let Some(chunk) = chunk_opt {
                    let _ = bcast_bg.send(WsUartEvent::Rx(chunk));
                }
            }
            running_bg.store(false, Ordering::SeqCst);
            let _ = bcast_bg.send(WsUartEvent::Detached);
        });

        map.insert(
            port_name.to_string(),
            AttachedUart {
                running,
                stream,
                tx_sender,
                broadcast_tx,
            },
        );
        Ok(())
    }

    fn tx_uart(&self, port_name: &str, data: &str, eol: &str, raw: bool) -> Result<usize> {
        let tx_sender = {
            let map = self
                .attached_uarts
                .lock()
                .map_err(|_| anyhow::anyhow!("UART map poisoned"))?;
            let entry = map
                .get(port_name)
                .filter(|e| e.running.load(Ordering::SeqCst))
                .ok_or_else(|| anyhow::anyhow!("Port {} is not attached", port_name))?;
            entry.tx_sender.clone()
        };
        let bytes = normalize_tx_bytes(data, eol, raw);
        let len = bytes.len();
        tx_sender
            .send(bytes.clone())
            .map_err(|_| anyhow::anyhow!("Port {} TX channel closed", port_name))?;
        self.mcp.record_uart(port_name, "TX", &bytes);
        Ok(len)
    }

    fn clear_uart(&self, port_name: &str) {
        if let Ok(map) = self.attached_uarts.lock() {
            if let Some(entry) = map.get(port_name) {
                let gen_opt = entry.stream.lock().ok().map(|mut guard| {
                    guard.clear();
                    guard.generation
                });
                if let Some(generation) = gen_opt {
                    let _ = entry.broadcast_tx.send(WsUartEvent::Cleared(generation));
                }
            }
        }
    }

    fn yield_uart(&self, port_name: &str) {
        if let Ok(mut map) = self.attached_uarts.lock() {
            if let Some(entry) = map.remove(port_name) {
                entry.running.store(false, Ordering::SeqCst);
                let _ = entry.broadcast_tx.send(WsUartEvent::Detached);
            }
        }
        std::thread::sleep(Duration::from_millis(120));
    }

    fn yield_all(&self) {
        if let Ok(mut map) = self.attached_uarts.lock() {
            for (_, entry) in map.drain() {
                entry.running.store(false, Ordering::SeqCst);
                let _ = entry.broadcast_tx.send(WsUartEvent::Detached);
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
                        .stream
                        .lock()
                        .map(|g| g.lines_snapshot(MAX_PANE_LINES))
                        .unwrap_or_default();
                    out.insert(port.clone(), lines);
                }
            }
        }
        out
    }

    fn attached_streams_snapshot(&self) -> HashMap<String, UartStreamSnapshot> {
        let mut out = HashMap::new();
        if let Ok(map) = self.attached_uarts.lock() {
            for (port, entry) in map.iter() {
                if entry.running.load(Ordering::SeqCst) {
                    if let Ok(guard) = entry.stream.lock() {
                        out.insert(port.clone(), guard.snapshot());
                    }
                }
            }
        }
        out
    }

    fn sync_boot_pipeline_passive(&self) -> BootPipelineState {
        let tool_logs = self.mcp.tool_logs();
        let attached = self.attached_snapshot();
        let uarts = resolve_uarts(&self.mcp.profile);
        let verify_ports: Vec<String> = resolve_verify_uarts(&uarts)
            .into_iter()
            .map(|u| u.port.clone())
            .collect();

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
                bp.verify_baselines.clear();
                for port in &verify_ports {
                    let len = attached.get(port).map(|v| v.len()).unwrap_or(0);
                    bp.verify_baselines.insert(port.clone(), len);
                }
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

        let has_verified_line = |lines: &[String]| {
            lines.iter().any(|l| {
                l.contains("Hello World!")
                    || (l.contains("Sciserver") && l.contains("PASSED"))
                    || l.contains("AM62x HIL Command Shim")
                    || l.contains("m4f>")
                    || l.contains("r5f>")
            })
        };

        let mut verified = false;
        for port in &verify_ports {
            let lines = attached.get(port).map(Vec::as_slice).unwrap_or(&[]);
            let baseline = bp.verify_baselines.entry(port.clone()).or_insert(0);
            if lines.len() < *baseline {
                *baseline = 0;
            }
            if has_verified_line(&lines[*baseline..]) {
                verified = true;
            }
        }

        if verified {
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
    let uarts = resolve_uarts(&state.mcp.profile);
    let boot_port = req
        .port
        .filter(|p| !p.trim().is_empty())
        .unwrap_or_else(|| resolve_boot_uart_port(&uarts));
    let verify_uarts = resolve_verify_uarts(&uarts);

    state.yield_uart(&boot_port);
    for u in &verify_uarts {
        let _ = state.attach_uart(&u.port, u.baud_rate);
    }

    {
        let attached = state.attached_snapshot();
        if let Ok(mut bp) = state.boot_pipeline.lock() {
            bp.verify_baselines.clear();
            for u in &verify_uarts {
                let len = attached.get(&u.port).map(|v| v.len()).unwrap_or(0);
                bp.verify_baselines.insert(u.port.clone(), len);
            }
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
            &boot_port,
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

pub async fn run_server(
    profile_path: PathBuf,
    bind_addr: String,
    registry: Arc<PluginRegistry>,
) -> Result<()> {
    run_server_with_logic_url(profile_path, bind_addr, registry, None).await
}

pub async fn run_server_with_logic_url(
    profile_path: PathBuf,
    bind_addr: String,
    registry: Arc<PluginRegistry>,
    logic_url: Option<String>,
) -> Result<()> {
    let profile = ResetOrchestrator::load_board_profile(&profile_path)?;
    run_server_with_profile(profile, bind_addr, registry, logic_url).await
}

pub async fn run_server_with_profile(
    profile: BoardProfile,
    bind_addr: String,
    registry: Arc<PluginRegistry>,
    logic_url: Option<String>,
) -> Result<()> {
    let uarts = resolve_uarts(&profile);
    let main_port = resolve_main_uart(&uarts).map(|u| u.port.clone());
    let initial_bp = BootPipelineState {
        steps: initial_boot_steps(main_port.as_deref()),
        ..Default::default()
    };
    let mcp = Arc::new(McpServer::with_logic_url(profile, registry, logic_url));

    let state = Arc::new(AppState {
        mcp,
        bind_addr: bind_addr.clone(),
        busy: Mutex::new(()),
        logic_busy: Mutex::new(()),
        attached_uarts: StdMutex::new(HashMap::new()),
        boot_pipeline: StdMutex::new(initial_bp),
        auto_burst: StdMutex::new(AutoBurstState::default()),
    });

    let listener = TcpListener::bind(&bind_addr).await?;
    println!("ai-hil Studio + MCP server listening on http://{}", bind_addr);
    println!("MCP HTTP endpoint: http://{}/mcp", bind_addr);

    if let Some((port, baud, pins)) = resolve_firmata_preconnect(&state.mcp.profile) {
        let port_for_log = port.clone();
        tokio::task::spawn_blocking(move || {
            match firmata::ensure_connected(&port, baud, &pins) {
                Ok(()) => eprintln!(
                    "Firmata reset port {} connected (pins {:?} released to INPUT)",
                    port_for_log, pins
                ),
                Err(err) => eprintln!(
                    "Firmata preconnect on {} skipped: {}",
                    port_for_log, err
                ),
            }
        });
    }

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

    if method == "GET" && (path == "/ws/uart" || path.starts_with("/ws/uart?")) {
        let mut upgrade_ws = false;
        let mut ws_key: Option<String> = None;
        for line in req_head.lines().skip(1) {
            if let Some((k, v)) = line.split_once(':') {
                if k.eq_ignore_ascii_case("Upgrade") && v.trim().eq_ignore_ascii_case("websocket") {
                    upgrade_ws = true;
                } else if k.eq_ignore_ascii_case("Sec-WebSocket-Key") {
                    ws_key = Some(v.trim().to_string());
                }
            }
        }
        let (port, since) = parse_ws_uart_query(path);
        if !upgrade_ws || ws_key.is_none() || port.is_empty() {
            return write_http(
                &mut stream,
                "400 Bad Request",
                "text/plain",
                "Invalid WebSocket upgrade request",
            )
            .await;
        }
        return handle_uart_ws(stream, state, port, since, &ws_key.unwrap()).await;
    }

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
            let interfaces = resolve_interfaces(&state.mcp.profile);
            let json = serde_json::json!({
                "board": state.mcp.profile,
                "interfaces": interfaces,
                "mcp_endpoint": format!("http://{}/mcp", state.bind_addr),
                "ports": ports,
                "tools": tools.get("tools").cloned().unwrap_or(Value::Array(vec![])),
                "tool_logs": state.mcp.tool_logs(),
                "uart_events": state.mcp.uart_events(),
                "attached_uarts": state.attached_snapshot(),
                "uart_streams": state.attached_streams_snapshot(),
                "boot_pipeline": boot_pipeline,
                "dfu_boot": state.mcp.dfu_boot_status(),
            });
            ("200 OK", "application/json", json.to_string())
        }
        ("POST", "/api/boot/usb-dfu") => {
            let request: DfuBootRequest = match serde_json::from_str::<DfuBootRequest>(&body) {
                Ok(request) if request.image_directory.is_absolute() => request,
                _ => return write_http(
                    &mut stream, "400 Bad Request", "application/json",
                    r#"{"error":"Enter an absolute Windows path to the AM62x-LP GP DFU firmware folder"}"#,
                ).await,
            };
            let started = {
                let uart_boot = state.boot_pipeline.lock().unwrap();
                let dfu_active = state.mcp.dfu_boot_status().active;
                if uart_boot.active || dfu_active {
                    false
                } else {
                    state.mcp.set_dfu_boot_status(DfuBootStatus {
                        active: true,
                        message: "Checking firmware files".to_string(),
                        image_directory: Some(request.image_directory.to_string_lossy().into_owned()),
                        ..Default::default()
                    });
                    true
                }
            };
            if started {
                tokio::spawn(run_dfu_boot(state.clone(), request));
                ("202 Accepted", "application/json", r#"{"ok":true}"#.to_string())
            } else {
                ("409 Conflict", "application/json", r#"{"error":"A boot operation is already running"}"#.to_string())
            }
        }
        ("POST", "/api/boot") => {
            let req: BootReq = if body.trim().is_empty() {
                BootReq::default()
            } else {
                serde_json::from_str(&body).unwrap_or_default()
            };
            let uarts = resolve_uarts(&state.mcp.profile);
            let main_port = req
                .port
                .as_deref()
                .filter(|p| !p.trim().is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| resolve_boot_uart_port(&uarts));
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
                if bp.active || state.mcp.dfu_boot_status().active {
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
                        steps: initial_boot_steps(Some(main_port.as_str())),
                        verify_baselines: bp.verify_baselines.clone(),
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
            let req: PortReq = if body.trim().is_empty() {
                PortReq::default()
            } else {
                serde_json::from_str(&body).unwrap_or_default()
            };
            let uarts = resolve_uarts(&state.mcp.profile);
            let port = req
                .port
                .filter(|p| !p.trim().is_empty())
                .unwrap_or_else(|| resolve_boot_uart_port(&uarts));
            let baud_rate = req
                .baud_rate
                .unwrap_or_else(|| resolve_baud_for_port(&uarts, &port));
            match state.attach_uart(&port, baud_rate) {
                Ok(()) => ("200 OK", "application/json", r#"{"ok":true}"#.to_string()),
                Err(e) => {
                    let msg = e.to_string();
                    let status = if is_port_busy_error(&msg) {
                        "409 Conflict"
                    } else {
                        "500 Internal Server Error"
                    };
                    (
                        status,
                        "application/json",
                        serde_json::json!({"ok":false,"error":msg}).to_string(),
                    )
                }
            }
        }
        ("POST", "/api/uart/force-kill") => {
            let req: ForceKillReq = match serde_json::from_str(&body) {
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
            let t0 = Instant::now();
            if state.attached_snapshot().contains_key(&req.port) {
                state.yield_uart(&req.port);
            }
            let port_for_task = req.port.clone();
            let target_pid = req.pid;
            let kill_res = tokio::task::spawn_blocking(
                move || -> Result<(Vec<BusyProcessInfo>, Vec<String>)> {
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
                },
            )
            .await;

            let (killed, mut errors) = match kill_res {
                Ok(Ok(pair)) => pair,
                Ok(Err(e)) => (Vec::new(), vec![e.to_string()]),
                Err(e) => (Vec::new(), vec![e.to_string()]),
            };

            let mut attach_err: Option<String> = None;
            if req.reattach {
                tokio::time::sleep(Duration::from_millis(150)).await;
                let uarts = resolve_uarts(&state.mcp.profile);
                let baud_rate = req
                    .baud_rate
                    .unwrap_or_else(|| resolve_baud_for_port(&uarts, &req.port));
                if let Err(e) = state.attach_uart(&req.port, baud_rate) {
                    attach_err = Some(e.to_string());
                }
            }
            if let Some(ref ae) = attach_err {
                errors.push(ae.clone());
            }

            let error_opt = if errors.is_empty() {
                None
            } else {
                Some(errors.join("; "))
            };
            let ok = error_opt.is_none();

            let resp_val = if let Some(ref err_msg) = error_opt {
                serde_json::json!({
                    "ok": ok,
                    "port": req.port,
                    "killed": killed,
                    "error": err_msg,
                })
            } else {
                serde_json::json!({
                    "ok": ok,
                    "port": req.port,
                    "killed": killed,
                })
            };

            state.mcp.record_tool_log(
                "gui",
                "force_kill_uart_busy",
                serde_json::json!({
                    "port": req.port,
                    "pid": req.pid,
                    "reattach": req.reattach,
                }),
                t0.elapsed().as_millis() as u64,
                ok,
                resp_val.clone(),
            );

            let status = if ok {
                "200 OK"
            } else if attach_err.as_deref().map(is_port_busy_error).unwrap_or(false) {
                "409 Conflict"
            } else {
                "500 Internal Server Error"
            };
            (status, "application/json", resp_val.to_string())
        }
        ("POST", "/api/uart/yield") => {
            let req: PortReq = if body.trim().is_empty() {
                PortReq::default()
            } else {
                serde_json::from_str(&body).unwrap_or_default()
            };
            let uarts = resolve_uarts(&state.mcp.profile);
            let port = req
                .port
                .filter(|p| !p.trim().is_empty())
                .unwrap_or_else(|| resolve_boot_uart_port(&uarts));
            state.yield_uart(&port);
            ("200 OK", "application/json", r#"{"ok":true}"#.to_string())
        }
        ("POST", "/api/uart/yield-all") => {
            state.yield_all();
            ("200 OK", "application/json", r#"{"ok":true}"#.to_string())
        }
        ("POST", "/api/uart/tx") => {
            let req: UartTxReq = match serde_json::from_str(&body) {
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
            match state.tx_uart(&req.port, &req.data, &req.eol, req.raw) {
                Ok(bytes) => (
                    "200 OK",
                    "application/json",
                    serde_json::json!({"ok":true,"bytes":bytes}).to_string(),
                ),
                Err(e) => (
                    "409 Conflict",
                    "application/json",
                    serde_json::json!({"ok":false,"error":e.to_string()}).to_string(),
                ),
            }
        }
        ("POST", "/api/uart/clear") => {
            let req: UartClearReq = match serde_json::from_str(&body) {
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
            state.clear_uart(&req.port);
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
                let uarts = resolve_uarts(&state.mcp.profile);
                let baud = resolve_baud_for_port(&uarts, p);
                let _ = state.attach_uart(p, baud);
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
        ("GET", "/api/logic/status") => {
            let mut st = state.mcp.logic_status_json().await;
            let burst = state
                .auto_burst
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            if let Some(obj) = st.as_object_mut() {
                obj.insert("auto_burst".to_string(), serde_json::to_value(&burst).unwrap_or(Value::Null));
            }
            ("200 OK", "application/json", st.to_string())
        }
        ("POST", "/api/logic/capture") => {
            let args: Value = if body.trim().is_empty() {
                serde_json::json!({})
            } else {
                serde_json::from_str(&body).unwrap_or_else(|_| serde_json::json!({}))
            };
            let _logic_guard = state.logic_busy.lock().await;
            match state.mcp.logic_capture_run(&args).await {
                Ok(res) => (
                    "200 OK",
                    "application/json",
                    serde_json::json!({"ok":true,"capture":res}).to_string(),
                ),
                Err(e) => (
                    "500 Internal Server Error",
                    "application/json",
                    serde_json::json!({"ok":false,"error":e.to_string()}).to_string(),
                ),
            }
        }
        ("POST", "/api/logic/stop") => {
            if let Ok(mut b) = state.auto_burst.lock() {
                b.enabled = false;
                b.generation += 1;
            }
            let args: Value = if body.trim().is_empty() {
                serde_json::json!({})
            } else {
                serde_json::from_str(&body).unwrap_or_else(|_| serde_json::json!({}))
            };
            let has_active = state
                .mcp
                .logic_last_capture()
                .map(|c| c.active)
                .unwrap_or(false)
                || args.get("capture_id").is_some();
            if has_active {
                match state.mcp.logic_stop_and_export(&args).await {
                    Ok(res) => (
                        "200 OK",
                        "application/json",
                        serde_json::json!({"ok":true,"capture":res,"auto_burst":false}).to_string(),
                    ),
                    Err(e) => (
                        "500 Internal Server Error",
                        "application/json",
                        serde_json::json!({"ok":false,"error":e.to_string()}).to_string(),
                    ),
                }
            } else {
                (
                    "200 OK",
                    "application/json",
                    serde_json::json!({"ok":true,"auto_burst":false}).to_string(),
                )
            }
        }
        ("POST", "/api/logic/burst") => {
            let args: Value = if body.trim().is_empty() {
                serde_json::json!({})
            } else {
                serde_json::from_str(&body).unwrap_or_else(|_| serde_json::json!({}))
            };
            let enable = args
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let interval_ms = args
                .get("interval_ms")
                .and_then(Value::as_u64)
                .unwrap_or(DEFAULT_AUTO_BURST_INTERVAL_MS)
                .clamp(0, 10000);
            let duration_s = args
                .get("duration_s")
                .and_then(Value::as_f64)
                .filter(|d| d.is_finite() && *d >= 0.05 && *d <= 30.0)
                .unwrap_or(DEFAULT_AUTO_BURST_DURATION_S);
            let my_gen = {
                let mut b = state.auto_burst.lock().unwrap();
                b.enabled = enable;
                b.interval_ms = interval_ms;
                b.duration_s = duration_s;
                b.generation += 1;
                if enable {
                    b.last_error = None;
                }
                b.generation
            };
            if enable {
                let st_bg = state.clone();
                let mut cap_args = if args.is_object() {
                    args.clone()
                } else {
                    serde_json::json!({})
                };
                cap_args["duration_s"] = serde_json::json!(duration_s);
                tokio::spawn(async move {
                    loop {
                        let (still_on, gen_now, iv) = st_bg
                            .auto_burst
                            .lock()
                            .map(|b| (b.enabled, b.generation, b.interval_ms))
                            .unwrap_or((false, 0, DEFAULT_AUTO_BURST_INTERVAL_MS));
                        if !still_on || gen_now != my_gen {
                            break;
                        }
                        let cap_res = {
                            let _logic_guard = st_bg.logic_busy.lock().await;
                            let still_active = st_bg
                                .auto_burst
                                .lock()
                                .map(|b| b.enabled && b.generation == my_gen)
                                .unwrap_or(false);
                            if !still_active {
                                break;
                            }
                            st_bg.mcp.logic_capture_run(&cap_args).await
                        };
                        if let Err(e) = cap_res {
                            if let Ok(mut b) = st_bg.auto_burst.lock() {
                                if b.generation == my_gen {
                                    b.last_error = Some(e.to_string());
                                    b.enabled = false;
                                }
                            }
                            break;
                        }
                        if iv > 0 {
                            tokio::time::sleep(Duration::from_millis(iv)).await;
                        } else {
                            tokio::task::yield_now().await;
                        }
                    }
                });
            }
            let burst = state.auto_burst.lock().map(|g| g.clone()).unwrap_or_default();
            (
                "200 OK",
                "application/json",
                serde_json::json!({"ok":true,"auto_burst":burst}).to_string(),
            )
        }
        ("GET", "/api/logic/i2c") => {
            let defaults = hil_core::resolve_logic_defaults(
                Some(state.mcp.logic_client.url()),
                &state.mcp.profile,
            );
            let snap = state.mcp.logic_last_capture();
            let json = serde_json::json!({
                "ok": true,
                "capture_id": snap.as_ref().map(|s| s.capture_id.clone()),
                "scl_channel": defaults.scl_channel,
                "sda_channel": defaults.sda_channel,
                "transactions": snap.map(|s| s.i2c_transactions).unwrap_or_default(),
            });
            ("200 OK", "application/json", json.to_string())
        }
        ("POST", "/api/logic/i2c") => {
            let args: Value = if body.trim().is_empty() {
                serde_json::json!({})
            } else {
                serde_json::from_str(&body).unwrap_or_else(|_| serde_json::json!({}))
            };
            match state.mcp.logic_read_i2c_run(&args).await {
                Ok(res) => (
                    "200 OK",
                    "application/json",
                    serde_json::json!({"ok":true,"result":res}).to_string(),
                ),
                Err(e) => (
                    "500 Internal Server Error",
                    "application/json",
                    serde_json::json!({"ok":false,"error":e.to_string()}).to_string(),
                ),
            }
        }
        ("GET", "/api/logic/waveform") => {
            let snap = state.mcp.logic_last_capture();
            let json = match snap {
                Some(s) => serde_json::json!({
                    "ok": true,
                    "capture_id": s.capture_id,
                    "mode": s.mode,
                    "sample_rate_hz": s.sample_rate_hz,
                    "duration_s": s.duration_s,
                    "channels": s.channels,
                    "traces": s.traces,
                    "i2c_transactions": s.i2c_transactions,
                    "active": s.active,
                }),
                None => serde_json::json!({
                    "ok": true,
                    "capture_id": null,
                    "traces": [],
                    "i2c_transactions": [],
                    "active": false,
                }),
            };
            ("200 OK", "application/json", json.to_string())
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

mod ws_rfc6455 {
    use anyhow::Result;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
    const MAX_WS_PAYLOAD: usize = 4 * 1024 * 1024;

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct WsFrame {
        pub opcode: u8,
        pub payload: Vec<u8>,
    }

    fn sha1_digest(input: &[u8]) -> [u8; 20] {
        let mut msg = input.to_vec();
        let bit_len = (input.len() as u64).wrapping_mul(8);
        msg.push(0x80);
        while (msg.len() % 64) != 56 {
            msg.push(0);
        }
        msg.extend_from_slice(&bit_len.to_be_bytes());

        let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];

        for chunk in msg.chunks_exact(64) {
            let mut w = [0u32; 80];
            for (i, word) in w.iter_mut().take(16).enumerate() {
                let off = i * 4;
                *word = u32::from_be_bytes([
                    chunk[off],
                    chunk[off + 1],
                    chunk[off + 2],
                    chunk[off + 3],
                ]);
            }
            for i in 16..80 {
                w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
            }

            let [mut a, mut b, mut c, mut d, mut e] = h;
            for (i, &wi) in w.iter().enumerate() {
                let (f, k) = match i {
                    0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                    20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                    40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                    _ => (b ^ c ^ d, 0xCA62C1D6u32),
                };
                let temp = a
                    .rotate_left(5)
                    .wrapping_add(f)
                    .wrapping_add(e)
                    .wrapping_add(k)
                    .wrapping_add(wi);
                e = d;
                d = c;
                c = b.rotate_left(30);
                b = a;
                a = temp;
            }

            h[0] = h[0].wrapping_add(a);
            h[1] = h[1].wrapping_add(b);
            h[2] = h[2].wrapping_add(c);
            h[3] = h[3].wrapping_add(d);
            h[4] = h[4].wrapping_add(e);
        }

        let mut out = [0u8; 20];
        for (i, word) in h.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn base64_encode(bytes: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
            let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
            let triple = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
            out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((triple >> 6) & 0x3F) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(triple & 0x3F) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    pub fn ws_accept_key(sec_websocket_key: &str) -> String {
        let mut combined = String::with_capacity(sec_websocket_key.trim().len() + WS_GUID.len());
        combined.push_str(sec_websocket_key.trim());
        combined.push_str(WS_GUID);
        let digest = sha1_digest(combined.as_bytes());
        base64_encode(&digest)
    }

    pub async fn write_ws_frame<W: AsyncWriteExt + Unpin>(
        stream: &mut W,
        opcode: u8,
        payload: &[u8],
    ) -> Result<()> {
        let mut header = Vec::with_capacity(10);
        header.push(0x80 | (opcode & 0x0F));
        let len = payload.len();
        if len < 126 {
            header.push(len as u8);
        } else if len <= u16::MAX as usize {
            header.push(126);
            header.extend_from_slice(&(len as u16).to_be_bytes());
        } else {
            header.push(127);
            header.extend_from_slice(&(len as u64).to_be_bytes());
        }
        stream.write_all(&header).await?;
        if !payload.is_empty() {
            stream.write_all(payload).await?;
        }
        stream.flush().await?;
        Ok(())
    }

    async fn read_single_frame<R: AsyncReadExt + Unpin>(
        stream: &mut R,
    ) -> Result<Option<(bool, u8, Vec<u8>)>> {
        let mut hdr = [0u8; 2];
        match stream.read_exact(&mut hdr).await {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        let fin = (hdr[0] & 0x80) != 0;
        let opcode = hdr[0] & 0x0F;
        let masked = (hdr[1] & 0x80) != 0;
        let len_code = hdr[1] & 0x7F;

        let payload_len: usize = match len_code {
            0..=125 => len_code as usize,
            126 => {
                let mut ext = [0u8; 2];
                stream.read_exact(&mut ext).await?;
                u16::from_be_bytes(ext) as usize
            }
            _ => {
                let mut ext = [0u8; 8];
                stream.read_exact(&mut ext).await?;
                let len = u64::from_be_bytes(ext);
                if len > MAX_WS_PAYLOAD as u64 {
                    anyhow::bail!("WebSocket payload too large: {}", len);
                }
                len as usize
            }
        };

        let mask = if masked {
            let mut m = [0u8; 4];
            stream.read_exact(&mut m).await?;
            Some(m)
        } else {
            None
        };

        let mut payload = vec![0u8; payload_len];
        if payload_len > 0 {
            stream.read_exact(&mut payload).await?;
        }
        if let Some(m) = mask {
            for (i, b) in payload.iter_mut().enumerate() {
                *b ^= m[i % 4];
            }
        }
        Ok(Some((fin, opcode, payload)))
    }

    pub async fn read_ws_frame<R: AsyncReadExt + Unpin>(stream: &mut R) -> Result<Option<WsFrame>> {
        loop {
            let Some((fin, opcode, mut payload)) = read_single_frame(stream).await? else {
                return Ok(None);
            };
            if opcode == 0x8 || opcode == 0x9 || opcode == 0xA || fin {
                return Ok(Some(WsFrame { opcode, payload }));
            }
            // Fragmented data frame: accumulate continuation (0x0) frames until FIN.
            loop {
                let Some((cont_fin, cont_op, cont_payload)) = read_single_frame(stream).await? else {
                    return Ok(None);
                };
                if cont_op == 0x8 || cont_op == 0x9 || cont_op == 0xA {
                    // Return control frame immediately (caller handles Ping/Close/Pong).
                    // Note: in practice browsers don't interleave control frames mid-TX.
                    return Ok(Some(WsFrame {
                        opcode: cont_op,
                        payload: cont_payload,
                    }));
                }
                if payload.len() + cont_payload.len() > MAX_WS_PAYLOAD {
                    anyhow::bail!("WebSocket fragmented payload too large");
                }
                payload.extend_from_slice(&cont_payload);
                if cont_fin {
                    return Ok(Some(WsFrame { opcode, payload }));
                }
            }
        }
    }
}

fn percent_decode(s: &str) -> String {
    let mut bytes = Vec::with_capacity(s.len());
    let raw = s.as_bytes();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%' && i + 2 < raw.len() {
            if let Ok(hex) = std::str::from_utf8(&raw[i + 1..i + 3]) {
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    bytes.push(b);
                    i += 3;
                    continue;
                }
            }
        } else if raw[i] == b'+' {
            bytes.push(b' ');
            i += 1;
            continue;
        }
        bytes.push(raw[i]);
        i += 1;
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn parse_ws_uart_query(path: &str) -> (String, u64) {
    let mut port = String::new();
    let mut since = 0u64;
    if let Some((_, query)) = path.split_once('?') {
        for pair in query.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k == "port" {
                    port = percent_decode(v);
                } else if k == "since" {
                    since = v.parse::<u64>().unwrap_or(0);
                }
            }
        }
    }
    (port, since)
}

async fn handle_uart_ws(
    mut stream: TcpStream,
    state: Arc<AppState>,
    port: String,
    since: u64,
    ws_key: &str,
) -> Result<()> {
    let accept = ws_rfc6455::ws_accept_key(ws_key);
    let handshake = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
        accept
    );
    stream.write_all(handshake.as_bytes()).await?;
    stream.flush().await?;

    let attached_info = {
        let Ok(map) = state.attached_uarts.lock() else {
            let _ = ws_rfc6455::write_ws_frame(&mut stream, 0x1, br#"{"type":"detached"}"#).await;
            let _ = ws_rfc6455::write_ws_frame(&mut stream, 0x8, &[]).await;
            return Ok(());
        };
        if let Some(entry) = map.get(&port).filter(|e| e.running.load(Ordering::SeqCst)) {
            let rx = entry.broadcast_tx.subscribe();
            let snap = entry.stream.lock().ok().map(|guard| {
                let chunks: Vec<StreamChunk> = guard
                    .chunks
                    .iter()
                    .filter(|c| c.seq > since)
                    .cloned()
                    .collect();
                (guard.generation, chunks)
            });
            snap.map(|(generation, chunks)| (rx, generation, chunks))
        } else {
            None
        }
    };

    let Some((mut bcast_rx, generation, replay_chunks)) = attached_info else {
        let _ = ws_rfc6455::write_ws_frame(&mut stream, 0x1, br#"{"type":"detached"}"#).await;
        let _ = ws_rfc6455::write_ws_frame(&mut stream, 0x8, &[]).await;
        return Ok(());
    };

    let replay_msg = serde_json::json!({
        "type": "replay",
        "generation": generation,
        "chunks": replay_chunks,
    })
    .to_string();
    ws_rfc6455::write_ws_frame(&mut stream, 0x1, replay_msg.as_bytes()).await?;

    let (mut ws_read, mut ws_write) = stream.into_split();
    let (in_tx, mut in_rx) = tokio::sync::mpsc::channel::<ws_rfc6455::WsFrame>(64);
    let reader_task = tokio::spawn(async move {
        while let Ok(Some(frame)) = ws_rfc6455::read_ws_frame(&mut ws_read).await {
            if in_tx.send(frame).await.is_err() {
                break;
            }
        }
    });

    loop {
        tokio::select! {
            evt = bcast_rx.recv() => {
                match evt {
                    Ok(WsUartEvent::Rx(chunk)) => {
                        let msg = serde_json::json!({
                            "type": "rx",
                            "seq": chunk.seq,
                            "text": chunk.text,
                        }).to_string();
                        if ws_rfc6455::write_ws_frame(&mut ws_write, 0x1, msg.as_bytes()).await.is_err() {
                            break;
                        }
                    }
                    Ok(WsUartEvent::Cleared(gen_id)) => {
                        let msg = serde_json::json!({
                            "type": "clear",
                            "generation": gen_id,
                        }).to_string();
                        if ws_rfc6455::write_ws_frame(&mut ws_write, 0x1, msg.as_bytes()).await.is_err() {
                            break;
                        }
                    }
                    Ok(WsUartEvent::Detached) | Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        let _ = ws_rfc6455::write_ws_frame(&mut ws_write, 0x1, br#"{"type":"detached"}"#).await;
                        let _ = ws_rfc6455::write_ws_frame(&mut ws_write, 0x8, &[]).await;
                        break;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                }
            }
            frame_opt = in_rx.recv() => {
                let Some(frame) = frame_opt else {
                    break;
                };
                match frame.opcode {
                    0x8 => {
                        let _ = ws_rfc6455::write_ws_frame(&mut ws_write, 0x8, &[]).await;
                        break;
                    }
                    0x9 => {
                        if ws_rfc6455::write_ws_frame(&mut ws_write, 0xA, &frame.payload).await.is_err() {
                            break;
                        }
                    }
                    0xA => {}
                    0x1 => {
                        if let Ok(text) = std::str::from_utf8(&frame.payload) {
                            if let Ok(val) = serde_json::from_str::<Value>(text) {
                                if val.get("type").and_then(Value::as_str) == Some("tx") || val.get("data").is_some() {
                                    let data = val.get("data").and_then(Value::as_str).unwrap_or("");
                                    let eol = val.get("eol").and_then(Value::as_str).unwrap_or("crlf");
                                    let raw = val.get("raw").and_then(Value::as_bool).unwrap_or(false);
                                    let _ = state.tx_uart(&port, data, eol, raw);
                                }
                            } else {
                                let _ = state.tx_uart(&port, text, "crlf", false);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    reader_task.abort();
    Ok(())
}

const INDEX_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>ai-hil-harness Studio</title>
<link rel="stylesheet" href="https://cdn.jsdelivr.net/npm/@xterm/xterm@5.5.0/css/xterm.min.css">
<script src="https://cdn.jsdelivr.net/npm/@xterm/xterm@5.5.0/lib/xterm.min.js"></script>
<script src="https://cdn.jsdelivr.net/npm/@xterm/addon-fit@0.10.0/lib/addon-fit.min.js"></script>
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
  .win-btn.danger { border-color: rgba(239,68,68,0.45); color: #FCA5A5; }
  .win-btn.danger:hover { background: #7F1D1D; border-color: #EF4444; color: #FEE2E2; }
  .win-btn.highlight { background: #991B1B; border-color: #F87171; color: #FEF2F2; box-shadow: 0 0 8px rgba(239,68,68,0.45); }
  .uart-err-banner {
    display: none; align-items: center; justify-content: space-between; gap: 6px; flex-wrap: wrap;
    padding: 4px 8px; background: rgba(127,29,29,0.55); border-bottom: 1px solid rgba(239,68,68,0.45);
    color: #FECACA; font-size: 10.5px;
  }
  .uart-err-banner.info {
    background: rgba(6,78,59,0.45); border-bottom-color: rgba(16,185,129,0.45); color: #A7F3D0;
  }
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
  .uart-pane:focus-within { box-shadow: 0 0 0 1px #38BDF8; }
  .pane-obs { border: 1px dashed rgba(255,255,255,0.16); }
  .pane-att { border: 1px solid #10B981; }
  .uart-head {
    background: #111622; padding: 5px 8px; display: flex; justify-content: space-between; align-items: center;
    border-bottom: 1px solid rgba(255,255,255,0.07); font-size: 11px; gap: 6px; flex-wrap: wrap;
  }
  .pill { padding: 1px 6px; border-radius: 999px; font-size: 10px; font-weight: 600; white-space: nowrap; }
  .p-obs { background: #1E293B; color: #CBD5E1; border: 1px solid #475569; }
  .p-att { background: #064E3B; color: #6EE7B7; border: 1px solid #10B981; }
  .p-ws { background: #0C4A6E; color: #38BDF8; border: 1px solid #0284C7; }
  .uart-term-wrap {
    flex: 1; min-height: 0; overflow: hidden; position: relative; background: #080A0F; padding: 4px 6px;
  }
  .uart-term-wrap .xterm { height: 100%; }
  .fallback-term {
    width: 100%; height: 100%; overflow: auto; outline: none;
    font-family: "JetBrains Mono", "Cascadia Mono", "Consolas", "Segoe UI Emoji", ui-monospace, monospace;
    font-size: 11.5px; line-height: 1.45; color: #E2E8F0; white-space: pre-wrap; word-break: break-word;
    user-select: text; cursor: text;
  }
  .fallback-term:focus { outline: none; }
  .fallback-line { min-height: 1.45em; }
  .uart-eol-select {
    background: #080A0F; color: #CBD5E1; border: 1px solid rgba(255,255,255,0.14);
    border-radius: 4px; padding: 1px 4px; font-size: 10px; font-family: inherit;
  }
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

  /* Logic Analyzer & I2C Pane */
  .logic-body { display: flex; flex-direction: column; gap: 6px; height: 100%; min-height: 0; padding: 6px 8px; }
  .logic-toolbar {
    display: flex; flex-wrap: wrap; gap: 6px; align-items: center;
    background: #0B0E14; border: 1px solid rgba(255,255,255,0.08); border-radius: 6px; padding: 5px 8px;
  }
  .logic-ctrl { display: inline-flex; align-items: center; gap: 4px; font-size: 10.5px; color: #94A3B8; }
  .logic-ctrl select, .logic-ctrl input {
    background: #111622; color: #E2E8F0; border: 1px solid rgba(255,255,255,0.14);
    border-radius: 4px; padding: 2px 5px; font-size: 10.5px;
  }
  .logic-split { display: grid; grid-template-columns: 1.5fr 1fr; gap: 8px; flex: 1; min-height: 0; }
  .logic-wave-wrap {
    position: relative; background: #070A10; border: 1px solid rgba(255,255,255,0.08);
    border-radius: 6px; min-height: 120px; overflow: hidden; cursor: crosshair;
  }
  #logicWaveCanvas { width: 100%; height: 100%; display: block; }
  .logic-i2c-wrap {
    background: #080A0F; border: 1px solid rgba(255,255,255,0.08); border-radius: 6px;
    overflow: auto; min-height: 0;
  }
  .logic-i2c-table { width: 100%; border-collapse: collapse; font-size: 10.5px; }
  .logic-i2c-table th {
    position: sticky; top: 0; background: #161D2D; color: #94A3B8; text-align: left;
    padding: 4px 6px; border-bottom: 1px solid rgba(255,255,255,0.08); font-weight: 600;
  }
  .logic-i2c-table td {
    padding: 3px 6px; border-bottom: 1px solid rgba(255,255,255,0.04); color: #E2E8F0;
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  }
  .logic-i2c-table tr:hover td { background: #182032; cursor: pointer; }
  .logic-badge {
    font-size: 10px; padding: 1px 6px; border-radius: 999px; border: 1px solid rgba(255,255,255,0.14);
    background: #161D2D; color: #CBD5E1;
  }
  .logic-badge.live { background: rgba(16,185,129,0.18); border-color: #10B981; color: #6EE7B7; }
  .logic-badge.offline { background: rgba(245,158,11,0.15); border-color: #F59E0B; color: #FCD34D; }
  .win-btn.burst-on { background: #065F46; border-color: #10B981; color: #A7F3D0; }
</style>
</head>
<body>
<div class="app">
  <div class="topbar">
    <div class="brand">
      <span class="dot d-ok"></span>
      <span>ai-hil-harness Studio</span>
      <span id="boardName" class="mono" style="color:#94A3B8;font-size:11px;">AM62x-SK</span>
      <button id="copyMcpBtn" onclick="copyMcp()">/mcp · Copy JSON</button>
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
    <div class="rail-row"><span><span class="dot d-ok"></span> Firmata Pool</span><span id="firmataPoolPort" class="mono" style="color:#94A3B8">unconfigured</span></div>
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
        <details id="flashFirmware" open>
          <summary style="cursor:pointer;font-weight:600;font-size:12px;">Send U-Boot RAM Firmware (AM62x-LP GP · USB DFU · RAM only)</summary>
          <form id="dfuFirmwareForm" class="boot-bar-top" onsubmit="startUsbDfu(event)" style="margin-top:6px;">
            <label for="dfuImageDirectory" style="font-size:11px;white-space:nowrap;">DFU firmware folder</label>
            <input id="dfuImageDirectory" type="text" required spellcheck="false"
              placeholder="D:\p\ai-hil-harness\texas-instruments\boards\am62x-lp-evm\binaries" style="flex:1;min-width:0">
            <select id="dfuResetMode" aria-label="Firmata reset mode" style="font-size:11px;">
              <option value="auto" selected>Reset: Auto</option>
              <option value="cold">Reset: Cold (PORz)</option>
              <option value="warm">Reset: Warm (RESETz)</option>
              <option value="none">Reset: None</option>
            </select>
            <button id="dfuBootBtn" type="submit" class="boot-btn">Send U-Boot RAM Firmware</button>
          </form>
          <div style="display:flex;align-items:center;gap:8px;margin-top:6px;flex-wrap:wrap;font-size:11px;">
            <span id="dfuStage1" class="mono">1. tiboot3.bin</span>
            <span>→</span>
            <span id="dfuStage2" class="mono">2. tispl.bin</span>
            <span>→</span>
            <span id="dfuStage3" class="mono">3. u-boot.img</span>
            <span>→</span>
            <span id="dfuStagePrompt" class="mono">4. =&gt; prompt</span>
            <span id="dfuElapsed" class="mono" style="margin-left:auto;opacity:0.8;"></span>
          </div>
          <progress id="dfuProgress" max="3" value="0" aria-label="USB DFU stage" style="width:100%;margin-top:4px;"></progress>
          <output id="dfuBootStatus" role="status" style="display:block;font-size:11px;margin-top:2px;">Ready</output>
        </details>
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
        <text id="duePortLabel" x="23" y="104" fill="#E2E8F0" font-size="9" font-family="monospace">RESET</text>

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
          <rect id="ftBoxRect" x="815" y="66" width="94" height="60" rx="4" fill="#1E293B" stroke="#38BDF8" stroke-width="1.2"/>
          <text x="822" y="80" fill="#7DD3FC" font-size="8.5" font-family="monospace" font-weight="700">FT4232H</text>
          <g id="ftUartList"></g>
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

<div id="win-logic" class="win" draggable="true" data-win="logic">
  <div class="win-bar">
    <div style="display:flex;align-items:center;gap:8px">
      <span>Logic Analyzer &amp; I2C</span>
      <span id="logicConnBadge" class="logic-badge offline">Logic 2: Checking...</span>
      <span id="logicI2cCfg" class="logic-badge">I2C: SCL=CH0 SDA=CH1</span>
    </div>
    <div class="win-actions" onmousedown="event.stopPropagation()">
      <button type="button" class="win-btn" onclick="logicZoom(1.5)" title="Zoom In">+</button>
      <button type="button" class="win-btn" onclick="logicZoom(0.67)" title="Zoom Out">-</button>
      <button type="button" class="win-btn" onclick="logicFit()" title="Fit Waveform">Fit</button>
      <button type="button" class="win-btn" onclick="toggleFloat('win-logic')" title="Float or dock pane" aria-label="Float or dock Logic Analyzer &amp; I2C">Float</button>
      <button type="button" class="win-btn win-min-btn" data-min-btn="win-logic" onclick="toggleMinimize('win-logic')" title="Minimize pane" aria-label="Minimize Logic Analyzer &amp; I2C" aria-pressed="false">─</button>
      <button type="button" class="win-btn win-close-btn" onclick="closePane('win-logic')" title="Close pane" aria-label="Close Logic Analyzer &amp; I2C">✕</button>
    </div>
  </div>
  <div class="win-body logic-body">
    <div class="logic-toolbar">
      <label class="logic-ctrl">Mode
        <select id="logicMode">
          <option value="timed">Timed</option>
          <option value="digital_trigger">Digital Edge Trigger</option>
          <option value="manual">Manual</option>
        </select>
      </label>
      <label class="logic-ctrl">Rate
        <select id="logicRate">
          <option value="12000000" selected>12 MHz</option>
          <option value="24000000">24 MHz</option>
          <option value="6000000">6 MHz</option>
          <option value="1000000">1 MHz</option>
        </select>
      </label>
      <label class="logic-ctrl">Dur(s)
        <input id="logicDuration" type="number" step="0.05" min="0.05" max="30" value="2.0" list="logicDurPresets" style="width:54px">
        <datalist id="logicDurPresets">
          <option value="0.25"></option>
          <option value="0.5"></option>
          <option value="1.0"></option>
          <option value="2.0"></option>
          <option value="5.0"></option>
        </datalist>
        <select id="logicDurPreset" onchange="if(this.value){document.getElementById('logicDuration').value=this.value;}" title="Duration presets">
          <option value="">Preset</option>
          <option value="0.25">0.25s</option>
          <option value="0.5">0.5s</option>
          <option value="1.0">1s</option>
          <option value="2.0">2s</option>
          <option value="5.0">5s</option>
        </select>
      </label>
      <label class="logic-ctrl">Trig
        <select id="logicTrigCh">
          <option value="0">CH0</option><option value="1">CH1</option><option value="2">CH2</option><option value="3">CH3</option>
          <option value="4">CH4</option><option value="5">CH5</option><option value="6">CH6</option><option value="7">CH7</option>
        </select>
        <select id="logicTrigEdge">
          <option value="falling">Falling</option>
          <option value="rising">Rising</option>
        </select>
      </label>
      <button type="button" class="win-btn primary" id="logicCaptureBtn" onclick="startLogicCapture()">Capture</button>
      <button type="button" class="win-btn" id="logicStopBtn" onclick="stopLogicCapture()">Stop</button>
      <button type="button" class="win-btn" id="logicBurstBtn" onclick="toggleAutoBurst()">Auto-Burst: OFF</button>
      <button type="button" class="win-btn" onclick="readLogicI2c()">Read I2C</button>
      <span id="logicCursorInfo" class="mono" style="margin-left:auto;font-size:10px;color:#7DD3FC">Cursor: --</span>
    </div>
    <div class="logic-split">
      <div class="logic-wave-wrap" id="logicWaveWrap">
        <canvas id="logicWaveCanvas"></canvas>
      </div>
      <div class="logic-i2c-wrap">
        <table class="logic-i2c-table">
          <thead>
            <tr><th>Time (ms)</th><th>Addr</th><th>R/W</th><th>Payload</th><th>ACK</th></tr>
          </thead>
          <tbody id="logicI2cBody">
            <tr><td colspan="5" style="color:#64748B;text-align:center;padding:14px">No I2C frames captured yet.</td></tr>
          </tbody>
        </table>
      </div>
    </div>
  </div>
</div>

<script>
let UARTS = [];
let uartConfigKey = '';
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
  { id: 'win-timeline', title: 'Session MCP Tool Timeline' },
  { id: 'win-logic', title: 'Logic Analyzer & I2C' }
];
const DEFAULT_DOCK = { 'win-rails': 'left', 'win-stage': 'center', 'win-timeline': 'bottom', 'win-logic': 'bottom' };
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
  const mcpUrl = `${location.origin}/mcp`;
  const json = JSON.stringify({ mcpServers: { "ai-hil": { url: mcpUrl } } });
  navigator.clipboard?.writeText(json);
  const b = document.getElementById('copyMcpBtn');
  b.textContent = 'Copied MCP JSON ✓';
  setTimeout(() => { b.textContent = `${location.host}/mcp · Copy JSON`; }, 1500);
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
function setUartBanner(port, msg, { isInfo = false, showRetry = false } = {}) {
  const el = document.getElementById('err-' + port);
  if (!el) return;
  el.className = isInfo ? 'uart-err-banner info' : 'uart-err-banner';
  el.style.display = 'flex';
  el.innerHTML = '';
  const span = document.createElement('span');
  span.className = 'mono';
  span.textContent = msg;
  el.appendChild(span);
  if (showRetry) {
    const btn = document.createElement('button');
    btn.className = 'win-btn highlight';
    btn.textContent = 'Kill Busy & Retry';
    btn.onclick = () => forceKillPort(port, true);
    el.appendChild(btn);
  }
}
function clearUartBanner(port) {
  const el = document.getElementById('err-' + port);
  if (!el) return;
  el.style.display = 'none';
  el.innerHTML = '';
}
function getUartBaud(port) {
  const found = UARTS.find(u => u.port === port);
  return (found && Number(found.baud_rate) > 0) ? Number(found.baud_rate) : 115200;
}
function getMainUartPort() {
  const main = UARTS.find(u => (u.role || '').toLowerCase() === 'main');
  return main ? main.port : (UARTS[0] ? UARTS[0].port : null);
}
function syncInterfaces(d) {
  const next = Array.isArray(d?.interfaces?.uarts) ? d.interfaces.uarts : [];
  const nextKey = JSON.stringify(next.map(u => [u.port, u.label, u.role || '', Number(u.baud_rate) || 115200]));
  if (nextKey === uartConfigKey) return;
  for (const old of Object.keys(uartSockets)) closeUartSocket(old);
  for (const old of Object.keys(uartTerms)) {
    try { uartTerms[old]?.term?.dispose?.(); } catch (_) {}
    delete uartTerms[old];
  }
  UARTS = next.map(u => ({
    port: String(u.port || ''),
    label: String(u.label || u.port || ''),
    role: u.role || null,
    baud_rate: Number(u.baud_rate) || 115200,
    auto_attach: !!u.auto_attach
  })).filter(u => u.port);
  uartConfigKey = nextKey;
  uartPanesInitialized = false;
  if (focusedPort && !UARTS.some(u => u.port === focusedPort)) {
    focusedPort = null;
  }
}
async function attachPort(port) {
  clearUartBanner(port);
  try {
    const r = await fetch('/api/uart/attach', { method: 'POST', body: JSON.stringify({ port, baud_rate: getUartBaud(port) }) });
    let data = {};
    try { data = await r.json(); } catch (_) {}
    if (!r.ok || !data.ok) {
      setUartBanner(port, 'Attach failed: ' + (data.error || ('HTTP ' + r.status)), { showRetry: true });
    }
  } catch (e) {
    setUartBanner(port, 'Attach failed: ' + (e.message || e), { showRetry: true });
  }
  await refresh();
}
async function forceKillPort(port, reattach = true) {
  const btn = document.getElementById('killbtn-' + port);
  if (btn) btn.disabled = true;
  try {
    const r = await fetch('/api/uart/force-kill', {
      method: 'POST',
      body: JSON.stringify({ port, reattach, baud_rate: getUartBaud(port) })
    });
    let data = {};
    try { data = await r.json(); } catch (_) {}
    const killed = Array.isArray(data.killed) ? data.killed : [];
    const killedSummary = killed.length
      ? killed.map(p => `${p.name || 'proc'} #${p.pid}`).join(', ')
      : 'none found';
    if (r.ok && data.ok) {
      setUartBanner(port, `Freed ${port} (killed: ${killedSummary})`, { isInfo: true });
      setTimeout(() => clearUartBanner(port), 4500);
    } else {
      const errMsg = data.error || ('HTTP ' + r.status);
      setUartBanner(port, `Force-kill (${killedSummary}) failed: ${errMsg}`, { showRetry: true });
    }
  } catch (e) {
    setUartBanner(port, 'Force-kill failed: ' + (e.message || e), { showRetry: true });
  } finally {
    if (btn) btn.disabled = false;
  }
  await refresh();
}
async function yieldPort(port) {
  closeUartSocket(port);
  await fetch('/api/uart/yield', { method: 'POST', body: JSON.stringify({ port }) });
  await refresh();
}
async function yieldAll() {
  for (const u of UARTS) closeUartSocket(u.port);
  await fetch('/api/uart/yield-all', { method: 'POST' });
  await refresh();
}
const UART_EOL_STORAGE_KEY = 'hil_uart_eol_v1';
const uartTerms = {};
const uartSockets = {};
let uartPanesInitialized = false;

function updateWsIndicator(port) {
  const el = document.getElementById('ws-' + port);
  if (!el) return;
  const ws = uartSockets[port];
  const live = !!(ws && ws.readyState === WebSocket.OPEN);
  el.style.display = live ? 'inline-block' : 'none';
}

function closeUartSocket(port) {
  const ws = uartSockets[port];
  if (ws) {
    delete uartSockets[port];
    try { ws.close(); } catch (_) {}
  }
  updateWsIndicator(port);
}

function ensureUartSocket(port) {
  const existing = uartSockets[port];
  if (existing && (existing.readyState === WebSocket.OPEN || existing.readyState === WebSocket.CONNECTING)) {
    updateWsIndicator(port);
    return;
  }
  const st = uartTerms[port];
  const since = st ? (st.lastSeq || 0) : 0;
  const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
  const url = `${proto}//${location.host}/ws/uart?port=${encodeURIComponent(port)}&since=${since}`;
  const ws = new WebSocket(url);
  uartSockets[port] = ws;
  ws.onopen = () => {
    updateWsIndicator(port);
  };
  ws.onmessage = (ev) => {
    let msg;
    try { msg = JSON.parse(ev.data); } catch (_) { return; }
    const cur = uartTerms[port];
    if (!cur) return;
    if (msg.type === 'replay') {
      if (typeof msg.generation === 'number' && msg.generation !== cur.generation) {
        cur.term.clear();
        cur.generation = msg.generation;
        cur.lastSeq = 0;
      }
      for (const chunk of (msg.chunks || [])) {
        if (chunk.seq > cur.lastSeq) {
          cur.term.write(chunk.text);
          cur.lastSeq = chunk.seq;
        }
      }
    } else if (msg.type === 'rx') {
      if (msg.seq > cur.lastSeq) {
        cur.term.write(msg.text || '');
        cur.lastSeq = msg.seq;
      }
    } else if (msg.type === 'clear') {
      cur.term.clear();
      cur.generation = typeof msg.generation === 'number' ? msg.generation : (cur.generation + 1);
    } else if (msg.type === 'detached') {
      closeUartSocket(port);
    }
  };
  ws.onclose = () => {
    if (uartSockets[port] === ws) {
      delete uartSockets[port];
    }
    updateWsIndicator(port);
  };
  ws.onerror = () => {
    updateWsIndicator(port);
  };
}

function loadUartEols() {
  try {
    const raw = JSON.parse(localStorage.getItem(UART_EOL_STORAGE_KEY) || '{}');
    return (raw && typeof raw === 'object') ? raw : {};
  } catch (_) {
    return {};
  }
}

function getUartEol(port) {
  const map = loadUartEols();
  return map[port] === 'lf' ? 'lf' : 'crlf';
}

function setUartEol(port, eol) {
  const val = eol === 'lf' ? 'lf' : 'crlf';
  const map = loadUartEols();
  map[port] = val;
  localStorage.setItem(UART_EOL_STORAGE_KEY, JSON.stringify(map));
  if (uartTerms[port]) uartTerms[port].eol = val;
}

class FallbackPtyTerminal {
  constructor(container) {
    this.container = container;
    this.el = document.createElement('div');
    this.el.className = 'fallback-term';
    this.el.tabIndex = 0;
    this.container.appendChild(this.el);
    this.lines = [[]];
    this.row = 0;
    this.col = 0;
    this.fg = null;
    this.bold = false;
    this.escBuf = '';
    this.inEsc = false;
    this.maxScrollback = 2000;
    this._onData = [];
    this._renderPending = false;

    this.el.addEventListener('keydown', e => {
      if (e.altKey || e.metaKey) return;
      if (e.ctrlKey && e.key.toLowerCase() === 'c') {
        const sel = window.getSelection()?.toString();
        if (sel) return; // Allow copy when text is selected
        e.preventDefault();
        this._emit('\x03');
        return;
      }
      if (e.ctrlKey && e.key.length === 1) {
        const code = e.key.toUpperCase().charCodeAt(0) - 64;
        if (code >= 1 && code <= 26) {
          e.preventDefault();
          this._emit(String.fromCharCode(code));
          return;
        }
      }
      let seq = null;
      if (e.key === 'Enter') seq = '\r';
      else if (e.key === 'Backspace') seq = '\x7f';
      else if (e.key === 'Tab') seq = '\t';
      else if (e.key === 'Escape') seq = '\x1b';
      else if (e.key === 'ArrowUp') seq = '\x1b[A';
      else if (e.key === 'ArrowDown') seq = '\x1b[B';
      else if (e.key === 'ArrowRight') seq = '\x1b[C';
      else if (e.key === 'ArrowLeft') seq = '\x1b[D';
      else if (e.key === 'Home') seq = '\x1b[H';
      else if (e.key === 'End') seq = '\x1b[F';
      else if (e.key === 'Delete') seq = '\x1b[3~';
      else if (e.key.length === 1 && !e.ctrlKey) seq = e.key;
      if (seq !== null) {
        e.preventDefault();
        this._emit(seq);
      }
    });

    this.el.addEventListener('paste', e => {
      const txt = e.clipboardData?.getData('text');
      if (txt) {
        e.preventDefault();
        this._emit(txt);
      }
    });
  }

  onData(cb) {
    this._onData.push(cb);
  }

  _emit(data) {
    for (const cb of this._onData) cb(data);
  }

  focus() {
    this.el.focus();
  }

  clear() {
    this.lines = [[]];
    this.row = 0;
    this.col = 0;
    this.escBuf = '';
    this.inEsc = false;
    this._scheduleRender();
  }

  dispose() {
    this.el.remove();
  }

  _applySgr(params) {
    const codes = params === '' ? [0] : params.split(';').map(n => parseInt(n, 10) || 0);
    const palette = {
      30: '#475569', 31: '#F87171', 32: '#34D399', 33: '#FBBF24',
      34: '#60A5FA', 35: '#C084FC', 36: '#22D3EE', 37: '#E2E8F0',
      90: '#64748B', 91: '#FCA5A5', 92: '#6EE7B7', 93: '#FDE68A',
      94: '#93C5FD', 95: '#D8B4FE', 96: '#67E8F9', 97: '#F8FAFC'
    };
    for (const c of codes) {
      if (c === 0) { this.fg = null; this.bold = false; }
      else if (c === 1) { this.bold = true; }
      else if (c === 22) { this.bold = false; }
      else if (c === 39) { this.fg = null; }
      else if (palette[c]) { this.fg = palette[c]; }
    }
  }

  write(text) {
    if (!text) return;
    for (const ch of text) {
      if (this.inEsc) {
        this.escBuf += ch;
        if (this.escBuf.startsWith('[')) {
          const code = ch.charCodeAt(0);
          if (code >= 0x40 && code <= 0x7E && this.escBuf.length > 1) {
            const body = this.escBuf.slice(1, -1);
            if (ch === 'm') this._applySgr(body);
            else if (ch === 'K') { this.lines[this.row].length = this.col; }
            else if (ch === 'J' && body === '2') { this.lines = [[]]; this.row = 0; this.col = 0; }
            this.inEsc = false;
            this.escBuf = '';
          } else if (this.escBuf.length > 32) {
            this.inEsc = false;
            this.escBuf = '';
          }
        } else if (this.escBuf.length >= 1) {
          if (ch !== '[' && ch !== ']') {
            this.inEsc = false;
            this.escBuf = '';
          } else if (this.escBuf.length > 64) {
            this.inEsc = false;
            this.escBuf = '';
          }
        }
        continue;
      }

      if (ch === '\x1b') {
        this.inEsc = true;
        this.escBuf = '';
      } else if (ch === '\r') {
        this.col = 0;
      } else if (ch === '\n') {
        this.row += 1;
        this.col = 0;
        if (!this.lines[this.row]) this.lines[this.row] = [];
        if (this.lines.length > this.maxScrollback) {
          const drop = this.lines.length - this.maxScrollback;
          this.lines.splice(0, drop);
          this.row = Math.max(0, this.row - drop);
        }
      } else if (ch === '\b' || ch === '\x7f') {
        if (this.col > 0) this.col -= 1;
      } else if (ch === '\t') {
        const nextTab = (Math.floor(this.col / 4) + 1) * 4;
        while (this.col < nextTab) {
          this.lines[this.row][this.col] = { ch: ' ', fg: null, bold: false };
          this.col += 1;
        }
      } else {
        this.lines[this.row][this.col] = { ch, fg: this.fg, bold: this.bold };
        this.col += 1;
      }
    }
    this._scheduleRender();
  }

  _scheduleRender() {
    if (this._renderPending) return;
    this._renderPending = true;
    requestAnimationFrame(() => {
      this._renderPending = false;
      const nearBottom = (this.el.scrollHeight - this.el.scrollTop - this.el.clientHeight) < 36;
      const frag = document.createDocumentFragment();
      for (const cells of this.lines) {
        const lineDiv = document.createElement('div');
        lineDiv.className = 'fallback-line';
        if (!cells.length) {
          lineDiv.textContent = '';
        } else {
          let runText = '';
          let runFg = cells[0]?.fg || null;
          let runBold = !!cells[0]?.bold;
          const flushRun = () => {
            if (!runText) return;
            if (!runFg && !runBold) {
              lineDiv.appendChild(document.createTextNode(runText));
            } else {
              const span = document.createElement('span');
              if (runFg) span.style.color = runFg;
              if (runBold) span.style.fontWeight = '700';
              span.textContent = runText;
              lineDiv.appendChild(span);
            }
            runText = '';
          };
          for (const cell of cells) {
            const c = cell || { ch: ' ', fg: null, bold: false };
            if (c.fg !== runFg || !!c.bold !== runBold) {
              flushRun();
              runFg = c.fg;
              runBold = !!c.bold;
            }
            runText += c.ch;
          }
          flushRun();
        }
        frag.appendChild(lineDiv);
      }
      this.el.replaceChildren(frag);
      if (nearBottom) this.el.scrollTop = this.el.scrollHeight;
    });
  }
}

function queueUartTx(port, payload) {
  const st = uartTerms[port];
  if (!st) return Promise.resolve();
  const ws = uartSockets[port];
  if (ws && ws.readyState === WebSocket.OPEN) {
    try {
      ws.send(JSON.stringify({
        type: 'tx',
        data: payload.data,
        eol: payload.eol,
        raw: !!payload.raw
      }));
      return Promise.resolve();
    } catch (_) {}
  }
  st.txChain = (st.txChain || Promise.resolve()).then(async () => {
    try {
      await fetch('/api/uart/tx', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(payload)
      });
    } catch (_) {}
  });
  return st.txChain;
}

async function clearUart(port) {
  const st = uartTerms[port];
  if (st) {
    st.term.clear();
    st.lastObsCount = 0;
  }
  await fetch('/api/uart/clear', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ port })
  });
  await refresh();
}

function createTerminalInstance(wrapEl) {
  if (typeof window.Terminal === 'function') {
    const term = new window.Terminal({
      cursorBlink: true,
      fontSize: 11.5,
      fontFamily: '"JetBrains Mono", "Cascadia Mono", "Consolas", "Segoe UI Emoji", ui-monospace, monospace',
      scrollback: 2000,
      convertEol: true,
      theme: {
        background: '#080A0F',
        foreground: '#E2E8F0',
        cursor: '#38BDF8',
        selectionBackground: 'rgba(56, 189, 248, 0.3)'
      }
    });
    let fitAddon = null;
    if (window.FitAddon && typeof window.FitAddon.FitAddon === 'function') {
      fitAddon = new window.FitAddon.FitAddon();
      term.loadAddon(fitAddon);
    }
    term.open(wrapEl);
    try { fitAddon?.fit(); } catch (_) {}
    return { term, fitAddon };
  }
  return { term: new FallbackPtyTerminal(wrapEl), fitAddon: null };
}

function initUartPanes() {
  if (uartPanesInitialized) return;
  const gridEl = document.getElementById('uartGrid');
  if (!gridEl) return;
  uartPanesInitialized = true;
  gridEl.innerHTML = '';

  for (const u of UARTS) {
    const eol = getUartEol(u.port);
    const pane = document.createElement('div');
    pane.id = 'uart-pane-' + u.port;
    pane.className = 'uart-pane pane-obs';
    pane.innerHTML = `
      <div class="uart-head">
        <span class="mono">${esc(u.port)} · ${esc(u.label)}</span>
        <div style="display:flex;gap:4px;align-items:center;flex-wrap:wrap;">
          <span id="pill-${esc(u.port)}" class="pill p-obs">OBSERVER · FREE</span>
          <span id="ws-${esc(u.port)}" class="pill p-ws" style="display:none;">WS LIVE</span>
          <select id="eol-${esc(u.port)}" class="uart-eol-select" title="Line ending">
            <option value="crlf" ${eol==='crlf'?'selected':''}>\\r\\n (CRLF)</option>
            <option value="lf" ${eol==='lf'?'selected':''}>\\n (LF)</option>
          </select>
          <button id="clrbtn-${esc(u.port)}" class="win-btn" title="Clear terminal">Clear</button>
          <button id="attbtn-${esc(u.port)}" class="win-btn">Attach</button>
          <button id="killbtn-${esc(u.port)}" class="win-btn danger" title="Force-kill busy process holding ${esc(u.port)} &amp; attach">Kill Busy</button>
          <button id="focbtn-${esc(u.port)}" class="win-btn">1x</button>
        </div>
      </div>
      <div id="err-${esc(u.port)}" class="uart-err-banner"></div>
      <div id="termwrap-${esc(u.port)}" class="uart-term-wrap" title="Click to focus PTY terminal (TeraTerm mode)"></div>`;
    gridEl.appendChild(pane);

    document.getElementById('eol-' + u.port)?.addEventListener('change', e => setUartEol(u.port, e.target.value));
    document.getElementById('clrbtn-' + u.port)?.addEventListener('click', () => clearUart(u.port));
    document.getElementById('attbtn-' + u.port)?.addEventListener('click', () => attachPort(u.port));
    document.getElementById('killbtn-' + u.port)?.addEventListener('click', () => forceKillPort(u.port, true));
    document.getElementById('focbtn-' + u.port)?.addEventListener('click', () => toggleFocusPort(u.port));

    const wrapEl = document.getElementById('termwrap-' + u.port);
    const { term, fitAddon } = createTerminalInstance(wrapEl);
    const st = {
      term,
      fitAddon,
      attached: false,
      lastSeq: 0,
      generation: 0,
      lastObsCount: 0,
      eol,
      txChain: Promise.resolve()
    };
    uartTerms[u.port] = st;
    wrapEl.addEventListener('click', () => st.term.focus());

    term.onData(data => {
      if (!st.attached) return;
      const targetEol = st.eol === 'lf' ? '\n' : '\r\n';
      const normalized = data.replace(/\r\n|\r|\n/g, targetEol);
      queueUartTx(u.port, { port: u.port, data: normalized, eol: st.eol, raw: true });
    });

    if (typeof ResizeObserver === 'function') {
      new ResizeObserver(() => {
        try { fitAddon?.fit(); } catch (_) {}
      }).observe(wrapEl);
    }
  }
}

function toggleFocusPort(port) {
  focusedPort = focusedPort === port ? null : port;
  if (lastStatus) renderUarts(lastStatus);
  for (const u of UARTS) {
    try { uartTerms[u.port]?.fitAddon?.fit(); } catch (_) {}
  }
}

function setFilter(f, btn) {
  tlFilter = f;
  btn.parentElement.querySelectorAll('.win-btn').forEach(b => b.classList.remove('active'));
  btn.classList.add('active');
  if (lastStatus) renderTimeline(lastStatus);
}

function renderUarts(d) {
  syncInterfaces(d);
  initUartPanes();
  const gridEl = document.getElementById('uartGrid');
  gridEl.className = focusedPort ? 'uart-grid focus-one' : 'uart-grid';
  const attachedMap = d.attached_uarts || {};
  const streamsMap = d.uart_streams || {};
  const anyAttached = Object.keys(attachedMap).length > 0;
  document.getElementById('yieldAllBtn').style.display = anyAttached ? 'inline-block' : 'none';

  const events = d.uart_events || [];

  for (const u of UARTS) {
    const pane = document.getElementById('uart-pane-' + u.port);
    const st = uartTerms[u.port];
    if (!pane || !st) continue;

    const visible = !focusedPort || focusedPort === u.port;
    pane.style.display = visible ? 'flex' : 'none';

    const isAtt = !!attachedMap[u.port];
    const focBtn = document.getElementById('focbtn-' + u.port);
    if (focBtn) focBtn.textContent = focusedPort === u.port ? '2x2' : '1x';

    if (st.attached !== isAtt) {
      st.attached = isAtt;
      pane.className = isAtt ? 'uart-pane pane-att' : 'uart-pane pane-obs';
      const pill = document.getElementById('pill-' + u.port);
      if (pill) {
        pill.className = isAtt ? 'pill p-att' : 'pill p-obs';
        pill.textContent = isAtt ? 'ATTACHED · LOCKED' : 'OBSERVER · FREE';
      }
      const attBtn = document.getElementById('attbtn-' + u.port);
      if (attBtn) {
        attBtn.className = isAtt ? 'win-btn yield' : 'win-btn';
        attBtn.textContent = isAtt ? 'Yield' : 'Attach';
        attBtn.onclick = () => isAtt ? yieldPort(u.port) : attachPort(u.port);
      }
      if (isAtt) {
        clearUartBanner(u.port);
        st.lastSeq = 0;
        st.generation = -1;
        st.term.focus();
      } else {
        closeUartSocket(u.port);
      }
    }

    if (isAtt) {
      ensureUartSocket(u.port);
    } else {
      closeUartSocket(u.port);
    }

    const stream = streamsMap[u.port];
    if (isAtt && stream) {
      if (stream.generation !== st.generation) {
        st.term.clear();
        st.generation = stream.generation;
        st.lastSeq = 0;
      }
      for (const chunk of (stream.chunks || [])) {
        if (chunk.seq > st.lastSeq) {
          st.term.write(chunk.text);
          st.lastSeq = chunk.seq;
        }
      }
      if (stream.seq > st.lastSeq) {
        st.lastSeq = stream.seq;
      }
    } else if (!isAtt) {
      const portEvents = events.filter(e => e.port === u.port);
      if (portEvents.length < st.lastObsCount) {
        st.lastObsCount = 0;
      }
      for (let i = st.lastObsCount; i < portEvents.length; i++) {
        const ev = portEvents[i];
        st.term.write(`${ev.direction === 'TX' ? '>>' : '<<'} ${ev.text}\r\n`);
      }
      st.lastObsCount = portEvents.length;
    }

    if (visible) {
      try { st.fitAddon?.fit(); } catch (_) {}
    }
  }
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

let dfuRequestPending = false;
let dfuRequestError = '';

async function startUsbDfu(event) {
  event.preventDefault();
  dfuRequestPending = true;
  dfuRequestError = '';
  document.getElementById('dfuBootBtn').disabled = true;
  try {
    const image_directory = document.getElementById('dfuImageDirectory').value.trim();
    const reset_mode = document.getElementById('dfuResetMode')?.value || 'auto';
    const response = await fetch('/api/boot/usb-dfu', {
      method: 'POST', body: JSON.stringify({ image_directory, reset_mode })
    });
    if (!response.ok) dfuRequestError = (await response.json()).error || 'USB DFU request failed';
  } catch (error) {
    dfuRequestError = String(error);
  } finally {
    dfuRequestPending = false;
    await refresh();
  }
}

function renderUsbDfu(data) {
  const status = data.dfu_boot || {};
  document.getElementById('dfuBootBtn').disabled = dfuRequestPending || !!status.active || !!data.boot_pipeline?.active;
  document.getElementById('bootBtn').disabled = !!status.active || !!data.boot_pipeline?.active;
  const stage = status.stage || 0;
  document.getElementById('dfuProgress').value = status.active ? Math.max(0, stage - 1) : (status.failed ? Math.max(0, stage - 1) : stage);
  const text = stage ? `Stage ${stage}/3${status.stage_name ? ' (' + status.stage_name + ')' : ''} · ${status.message}` : status.message;
  const output = document.getElementById('dfuBootStatus');
  output.textContent = dfuRequestError || text || 'Ready';
  output.style.color = (dfuRequestError || status.failed) ? '#f87171' : (status.prompt_verified ? '#34d399' : '');
  const elapsedEl = document.getElementById('dfuElapsed');
  if (elapsedEl) elapsedEl.textContent = status.elapsed_ms != null ? `${(status.elapsed_ms / 1000).toFixed(1)}s` : '';
  const stages = [
    ['dfuStage1', 1],
    ['dfuStage2', 2],
    ['dfuStage3', 3],
  ];
  for (const [id, n] of stages) {
    const el = document.getElementById(id);
    if (!el) continue;
    if (status.failed && stage === n) el.style.color = '#f87171';
    else if (stage > n || (!status.active && !status.failed && stage >= n)) el.style.color = '#34d399';
    else if (status.active && stage === n) el.style.color = '#38bdf8';
    else el.style.color = '';
  }
  const promptEl = document.getElementById('dfuStagePrompt');
  if (promptEl) {
    if (status.prompt_verified) promptEl.style.color = '#34d399';
    else if (status.failed && stage === 3) promptEl.style.color = '#f87171';
    else promptEl.style.color = '';
  }
}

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

function renderBenchTwin(d) {
  const resetPort = d?.interfaces?.reset_port || null;
  const dueLabel = document.getElementById('duePortLabel');
  if (dueLabel) dueLabel.textContent = resetPort || 'N/A';
  const poolEl = document.getElementById('firmataPoolPort');
  if (poolEl) poolEl.textContent = resetPort ? `${resetPort} · keep_open` : 'unconfigured';

  const listEl = document.getElementById('ftUartList');
  const boxRect = document.getElementById('ftBoxRect');
  if (!listEl) return;

  const attached = d.attached_uarts || {};
  const bp = d.boot_pipeline || {};
  const mainPort = getMainUartPort();
  const rows = Math.max(2, Math.ceil(UARTS.length / 2));
  if (boxRect) boxRect.setAttribute('height', String(24 + rows * 18));

  const svgNs = 'http://www.w3.org/2000/svg';
  listEl.replaceChildren();
  UARTS.forEach((u, idx) => {
    const col = idx % 2;
    const row = Math.floor(idx / 2);
    const cx = col === 0 ? 825 : 866;
    const cy = 94 + row * 18;
    const activeTransfer = u.port === mainPort && bp.active && ['rbl_ready', 'sbl_uart', 'appimages'].includes(bp.stage);

    const circle = document.createElementNS(svgNs, 'circle');
    circle.setAttribute('id', 'ft-' + u.port);
    circle.setAttribute('cx', String(cx));
    circle.setAttribute('cy', String(cy));
    circle.setAttribute('r', '3');
    circle.setAttribute('fill', activeTransfer ? '#38BDF8' : attached[u.port] ? '#10B981' : '#475569');
    listEl.appendChild(circle);

    const text = document.createElementNS(svgNs, 'text');
    text.setAttribute('x', String(cx + 6));
    text.setAttribute('y', String(cy + 3));
    text.setAttribute('fill', '#CBD5E1');
    text.setAttribute('font-size', '7.5');
    text.setAttribute('font-family', 'monospace');
    text.textContent = u.port;
    listEl.appendChild(text);
  });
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
}

async function refresh() {
  const r = await fetch('/api/status');
  const d = await r.json();
  lastStatus = d;
  document.getElementById('boardName').textContent = `${d.board.display_name} (${d.board.soc})`;
  document.getElementById('portsList').textContent = d.ports.length ? d.ports.join('\n') : 'No COM ports';
  syncInterfaces(d);
  renderBootPipeline(d);
  renderUsbDfu(d);
  renderBenchTwin(d);
  renderUarts(d);
  renderTimeline(d);
  refreshLogicStatus().catch(() => {});
}

// --- Logic Analyzer & I2C Interactive Viewer ---
let logicState = {
  connected: false,
  autoBurst: false,
  traces: [],
  i2c: [],
  tMin: 0,
  tMax: 0.01,
  viewStart: 0,
  viewEnd: 0.01,
  cursorT: null,
  cursorT2: null,
  dragging: false,
  dragX: 0,
  dragStart: 0,
  dragEnd: 0,
  lastCaptureId: null,
  lastCaptureTs: null
};

async function refreshLogicStatus() {
  const r = await fetch('/api/logic/status');
  const d = await r.json();
  logicState.connected = !!d.connected;
  logicState.autoBurst = !!(d.auto_burst && d.auto_burst.enabled);
  const badge = document.getElementById('logicConnBadge');
  if (badge) {
    badge.className = 'logic-badge ' + (d.connected ? 'live' : 'offline');
    const devCount = Array.isArray(d.devices) ? d.devices.length : 0;
    badge.textContent = d.connected
      ? `Logic 2: Live (${devCount} dev)`
      : `Logic 2: Offline (${d.mcp_url || '127.0.0.1:10530'})`;
  }
  const cfgBadge = document.getElementById('logicI2cCfg');
  if (cfgBadge && d.defaults) {
    cfgBadge.textContent = `I2C: SCL=CH${d.defaults.scl_channel} SDA=CH${d.defaults.sda_channel}`;
  }
  const burstBtn = document.getElementById('logicBurstBtn');
  if (burstBtn) {
    const durLabel = (d.auto_burst && d.auto_burst.duration_s) ? `${d.auto_burst.duration_s}s` : '0.25s';
    burstBtn.textContent = logicState.autoBurst ? `Auto-Burst: ON (${durLabel})` : 'Auto-Burst: OFF';
    burstBtn.classList.toggle('burst-on', logicState.autoBurst);
  }
  const cap = d.last_capture;
  if (cap && (cap.capture_id !== logicState.lastCaptureId || cap.timestamp_ms !== logicState.lastCaptureTs)) {
    applyLogicCapture(cap);
  }
}

function applyLogicCapture(cap) {
  if (!cap) return;
  logicState.lastCaptureId = cap.capture_id || null;
  logicState.lastCaptureTs = cap.timestamp_ms || null;
  logicState.traces = Array.isArray(cap.traces) ? cap.traces : [];
  logicState.i2c = Array.isArray(cap.i2c_transactions) ? cap.i2c_transactions : [];
  let tMin = Infinity, tMax = -Infinity;
  for (const tr of logicState.traces) {
    for (const pt of (tr.transitions || [])) {
      if (pt.time_s < tMin) tMin = pt.time_s;
      if (pt.time_s > tMax) tMax = pt.time_s;
    }
  }
  for (const tx of logicState.i2c) {
    if (tx.timestamp_s < tMin) tMin = tx.timestamp_s;
    const endT = tx.timestamp_s + (tx.duration_s || 0.0001);
    if (endT > tMax) tMax = endT;
  }
  if (!Number.isFinite(tMin) || !Number.isFinite(tMax) || tMax <= tMin) {
    tMin = 0; tMax = Number(cap.duration_s) || 0.01;
  }
  logicState.tMin = tMin;
  logicState.tMax = tMax;
  logicState.viewStart = tMin;
  logicState.viewEnd = tMax;
  renderLogicI2cTable();
  renderLogicWaveform();
}

function logicCapturePayload() {
  return {
    mode: document.getElementById('logicMode')?.value || 'timed',
    sample_rate_hz: Number(document.getElementById('logicRate')?.value || 12000000),
    duration_s: Number(document.getElementById('logicDuration')?.value || 2.0),
    trigger_channel: Number(document.getElementById('logicTrigCh')?.value || 0),
    trigger_edge: document.getElementById('logicTrigEdge')?.value || 'falling',
    decode_i2c: true,
    export_raw: true
  };
}

async function startLogicCapture() {
  const btn = document.getElementById('logicCaptureBtn');
  if (btn) btn.disabled = true;
  try {
    const r = await fetch('/api/logic/capture', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(logicCapturePayload())
    });
    const d = await r.json();
    if (d.ok && d.capture) applyLogicCapture(d.capture);
    await refreshLogicStatus();
  } finally {
    if (btn) btn.disabled = false;
  }
}

async function stopLogicCapture() {
  const r = await fetch('/api/logic/stop', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: '{}'
  });
  const d = await r.json();
  if (d.ok && d.capture) applyLogicCapture(d.capture);
  await refreshLogicStatus();
}

async function toggleAutoBurst() {
  const next = !logicState.autoBurst;
  const payload = { ...logicCapturePayload(), duration_s: 0.25, enabled: next, interval_ms: 25 };
  await fetch('/api/logic/burst', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(payload)
  });
  await refreshLogicStatus();
}

async function readLogicI2c() {
  const r = await fetch('/api/logic/i2c', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ ...logicCapturePayload(), include_traces: true })
  });
  const d = await r.json();
  if (d.ok && d.result) {
    logicState.i2c = d.result.transactions || [];
    if (Array.isArray(d.result.traces) && d.result.traces.length) {
      logicState.traces = d.result.traces;
    }
    renderLogicI2cTable();
    renderLogicWaveform();
  }
}

function logicZoom(factor) {
  const span = logicState.viewEnd - logicState.viewStart;
  if (span <= 0) return;
  const mid = logicState.cursorT != null && logicState.cursorT >= logicState.viewStart && logicState.cursorT <= logicState.viewEnd
    ? logicState.cursorT
    : (logicState.viewStart + logicState.viewEnd) / 2;
  const newSpan = Math.max(1e-7, Math.min(logicState.tMax - logicState.tMin, span / factor));
  const ratio = (mid - logicState.viewStart) / span;
  logicState.viewStart = Math.max(logicState.tMin, mid - ratio * newSpan);
  logicState.viewEnd = Math.min(logicState.tMax, logicState.viewStart + newSpan);
  renderLogicWaveform();
}

function logicFit() {
  logicState.viewStart = logicState.tMin;
  logicState.viewEnd = logicState.tMax;
  renderLogicWaveform();
}

function focusI2cTransaction(idx) {
  const tx = logicState.i2c[idx];
  if (!tx) return;
  const dur = Math.max(tx.duration_s || 0.0002, 0.0001);
  const pad = dur * 2.5;
  logicState.viewStart = Math.max(logicState.tMin, tx.timestamp_s - pad);
  logicState.viewEnd = Math.min(logicState.tMax, tx.timestamp_s + dur + pad);
  logicState.cursorT = tx.timestamp_s;
  updateLogicCursorReadout();
  renderLogicWaveform();
}

function updateLogicCursorReadout() {
  const el = document.getElementById('logicCursorInfo');
  if (!el) return;
  if (logicState.cursorT == null) {
    el.textContent = 'Cursor: --';
    return;
  }
  const tMs = (logicState.cursorT * 1000).toFixed(4);
  if (logicState.cursorT2 != null) {
    const dtMs = ((logicState.cursorT2 - logicState.cursorT) * 1000).toFixed(4);
    el.textContent = `T1=${tMs}ms Δ=${dtMs}ms`;
  } else {
    el.textContent = `T=${tMs}ms`;
  }
}

function renderLogicI2cTable() {
  const tbody = document.getElementById('logicI2cBody');
  if (!tbody) return;
  if (!logicState.i2c.length) {
    tbody.innerHTML = '<tr><td colspan="5" style="color:#64748B;text-align:center;padding:14px">No I2C frames captured yet.</td></tr>';
    return;
  }
  tbody.innerHTML = logicState.i2c.map((tx, idx) => {
    const tMs = (Number(tx.timestamp_s || 0) * 1000).toFixed(3);
    const bytes = (tx.data_hex || []).join(' ') || '--';
    const ackHtml = tx.ack
      ? '<span style="color:#34D399">ACK</span>'
      : '<span style="color:#F87171">NACK</span>';
    return `<tr onclick="focusI2cTransaction(${idx})">
      <td>${tMs}</td>
      <td>${esc(tx.address || '--')}</td>
      <td>${esc(tx.direction || 'W')}</td>
      <td>${esc(bytes)}</td>
      <td>${ackHtml}</td>
    </tr>`;
  }).join('');
}

function renderLogicWaveform() {
  const canvas = document.getElementById('logicWaveCanvas');
  const wrap = document.getElementById('logicWaveWrap');
  if (!canvas || !wrap) return;
  const rect = wrap.getBoundingClientRect();
  const w = Math.max(240, Math.floor(rect.width));
  const h = Math.max(120, Math.floor(rect.height));
  const dpr = window.devicePixelRatio || 1;
  canvas.width = w * dpr;
  canvas.height = h * dpr;
  const ctx = canvas.getContext('2d');
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

  ctx.fillStyle = '#070A10';
  ctx.fillRect(0, 0, w, h);

  const gutter = 108;
  const plotW = Math.max(60, w - gutter - 8);
  const t0 = logicState.viewStart;
  const t1 = logicState.viewEnd > t0 ? logicState.viewEnd : t0 + 0.001;
  const toX = t => gutter + ((t - t0) / (t1 - t0)) * plotW;

  // Grid & time ruler
  ctx.strokeStyle = 'rgba(255,255,255,0.06)';
  ctx.fillStyle = '#64748B';
  ctx.font = '10px ui-monospace, monospace';
  for (let i = 0; i <= 4; i++) {
    const x = gutter + (plotW * i) / 4;
    ctx.beginPath();
    ctx.moveTo(x, 16);
    ctx.lineTo(x, h);
    ctx.stroke();
    const tv = t0 + ((t1 - t0) * i) / 4;
    ctx.fillText(`${(tv * 1000).toFixed(2)}ms`, x + 2, 11);
  }

  ctx.strokeStyle = 'rgba(255,255,255,0.12)';
  ctx.beginPath();
  ctx.moveTo(gutter, 0);
  ctx.lineTo(gutter, h);
  ctx.stroke();

  const traces = logicState.traces;
  if (!traces.length) {
    ctx.fillStyle = '#64748B';
    ctx.font = '11px system-ui, sans-serif';
    ctx.fillText('No digital waveform loaded. Click Capture or Read I2C.', gutter + 14, h / 2);
    return;
  }

  const topPad = 24;
  const rowH = Math.max(22, Math.min(44, Math.floor((h - topPad - 6) / traces.length)));
  const colors = ['#38BDF8', '#34D399', '#FBBF24', '#F87171', '#A78BFA', '#FB923C', '#2DD4BF', '#E879F9'];

  traces.forEach((tr, idx) => {
    const yTop = topPad + idx * rowH;
    const yHi = yTop + 6;
    const yLo = yTop + rowH - 6;
    ctx.fillStyle = '#CBD5E1';
    ctx.font = '10px ui-monospace, monospace';
    ctx.fillText(`CH${tr.channel} ${tr.label}`.slice(0, 14), 6, yTop + rowH / 2 + 3);

    ctx.strokeStyle = 'rgba(255,255,255,0.04)';
    ctx.beginPath();
    ctx.moveTo(gutter, yTop + rowH);
    ctx.lineTo(w, yTop + rowH);
    ctx.stroke();

    const pts = tr.transitions || [];
    if (!pts.length) return;
    ctx.strokeStyle = colors[tr.channel % colors.length];
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    let prevY = pts[0].value ? yHi : yLo;
    ctx.moveTo(gutter, prevY);
    for (const pt of pts) {
      const x = Math.max(gutter, Math.min(w, toX(pt.time_s)));
      const y = pt.value ? yHi : yLo;
      ctx.lineTo(x, prevY);
      ctx.lineTo(x, y);
      prevY = y;
    }
    ctx.lineTo(w, prevY);
    ctx.stroke();
  });

  // Decoded I2C protocol bubble overlay
  for (const tx of logicState.i2c) {
    const x1 = toX(tx.timestamp_s);
    const x2 = toX(tx.timestamp_s + (tx.duration_s || (t1 - t0) * 0.04));
    if (x2 < gutter || x1 > w) continue;
    const bx = Math.max(gutter, x1);
    const bw = Math.max(36, Math.min(w - bx, x2 - bx));
    ctx.fillStyle = tx.ack ? 'rgba(16,185,129,0.22)' : 'rgba(239,68,68,0.25)';
    ctx.strokeStyle = tx.ack ? '#10B981' : '#EF4444';
    ctx.lineWidth = 1;
    ctx.fillRect(bx, 16, bw, 14);
    ctx.strokeRect(bx, 16, bw, 14);
    ctx.fillStyle = '#F8FAFC';
    ctx.font = '9.5px ui-monospace, monospace';
    const label = `${tx.address} ${tx.direction} ${(tx.data_hex || []).slice(0, 2).join(' ')}`;
    ctx.fillText(label.slice(0, Math.max(4, Math.floor(bw / 6))), bx + 3, 26);
  }

  // Cursors
  if (logicState.cursorT != null) {
    const cx = toX(logicState.cursorT);
    if (cx >= gutter && cx <= w) {
      ctx.strokeStyle = '#FACC15';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(cx, 14);
      ctx.lineTo(cx, h);
      ctx.stroke();
    }
  }
  if (logicState.cursorT2 != null) {
    const cx2 = toX(logicState.cursorT2);
    if (cx2 >= gutter && cx2 <= w) {
      ctx.strokeStyle = '#38BDF8';
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(cx2, 14);
      ctx.lineTo(cx2, h);
      ctx.stroke();
    }
  }
}

(function initLogicCanvasEvents() {
  const wrap = document.getElementById('logicWaveWrap');
  if (!wrap) return;
  const gutter = 108;
  const xToTime = clientX => {
    const rect = wrap.getBoundingClientRect();
    const plotW = Math.max(60, rect.width - gutter - 8);
    const rel = Math.max(0, Math.min(1, (clientX - rect.left - gutter) / plotW));
    return logicState.viewStart + rel * (logicState.viewEnd - logicState.viewStart);
  };
  wrap.addEventListener('wheel', e => {
    e.preventDefault();
    logicState.cursorT = xToTime(e.clientX);
    logicZoom(e.deltaY < 0 ? 1.25 : 0.8);
    updateLogicCursorReadout();
  }, { passive: false });
  wrap.addEventListener('mousedown', e => {
    logicState.dragging = true;
    logicState.dragX = e.clientX;
    logicState.dragStart = logicState.viewStart;
    logicState.dragEnd = logicState.viewEnd;
    if (e.shiftKey) logicState.cursorT2 = xToTime(e.clientX);
    else logicState.cursorT = xToTime(e.clientX);
    updateLogicCursorReadout();
    renderLogicWaveform();
  });
  window.addEventListener('mousemove', e => {
    if (!logicState.dragging) return;
    const rect = wrap.getBoundingClientRect();
    const plotW = Math.max(60, rect.width - gutter - 8);
    const dx = e.clientX - logicState.dragX;
    const span = logicState.dragEnd - logicState.dragStart;
    const dt = -(dx / plotW) * span;
    let ns = logicState.dragStart + dt;
    let ne = logicState.dragEnd + dt;
    if (ns < logicState.tMin) { ne += logicState.tMin - ns; ns = logicState.tMin; }
    if (ne > logicState.tMax) { ns -= ne - logicState.tMax; ne = logicState.tMax; }
    logicState.viewStart = Math.max(logicState.tMin, ns);
    logicState.viewEnd = Math.min(logicState.tMax, ne);
    renderLogicWaveform();
  });
  window.addEventListener('mouseup', () => { logicState.dragging = false; });
  window.addEventListener('resize', () => renderLogicWaveform());
})();

async function pollLoop() {
  try {
    await refresh();
  } finally {
    const delay = (lastStatus?.boot_pipeline?.active || logicState.autoBurst) ? 250 : 2500;
    pollTimer = setTimeout(pollLoop, delay);
  }
}

window.addEventListener('keydown', e => {
  if (e.altKey && e.key.toLowerCase() === 'w') { e.preventDefault(); callTool('reset_target', { mode: 'warm' }); }
  if (e.altKey && e.key.toLowerCase() === 'c') { e.preventDefault(); confirmCold(); }
  if (e.altKey && e.key.toLowerCase() === 'y') { e.preventDefault(); yieldAll(); }
  if (e.altKey && ['1','2','3','4'].includes(e.key)) {
    const idx = Number(e.key) - 1;
    if (idx < UARTS.length) {
      e.preventDefault();
      focusedPort = UARTS[idx].port;
      if (lastStatus) renderUarts(lastStatus);
    }
  }
  if (e.key === 'Escape') {
    const menu = document.getElementById('panesMenu');
    if (menu && !menu.hasAttribute('hidden')) { closePanesMenu(); return; }
    if (focusedPort && !document.activeElement?.closest('.uart-term-wrap')) { focusedPort = null; if (lastStatus) renderUarts(lastStatus); }
  }
});

loadDock();
{
  const b = document.getElementById('copyMcpBtn');
  if (b) b.textContent = `${location.host}/mcp · Copy JSON`;
}
pollLoop();
</script>
</body>
</html>
"##;

#[cfg(test)]
mod tests {
    use super::{
        apply_parsed_boot_line, is_port_busy_error, normalize_tx_bytes, parse_boot_line,
        BootLineKind, BootPipelineState, UartStreamBuffer, Utf8StreamDecoder, INDEX_HTML,
        MAX_STREAM_BYTES,
    };
    use hil_mcp::{is_busy_uart_process, matches_port_command_line};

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
            "ftBoxRect",
            "ftUartList",
            "duePortLabel",
            "firmataPoolPort",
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
        assert!(INDEX_HTML.contains("syncInterfaces"));
        assert!(INDEX_HTML.contains("renderBenchTwin"));
        assert!(INDEX_HTML.contains("d?.interfaces?.uarts"));
        for hardcoded in ["COM6", "COM9", "COM10", "COM11", "COM12"] {
            assert!(
                !INDEX_HTML.contains(hardcoded),
                "INDEX_HTML should not hardcode {hardcoded}"
            );
        }
    }

    #[test]
    fn resolve_interfaces_falls_back_and_respects_profile_roles() {
        let empty = hil_proto::BoardProfile {
            id: "am62x_sk".to_string(),
            display_name: "Fallback".to_string(),
            soc: "AM62X".to_string(),
            probe: None,
            observers: vec![],
            reset_chain: vec![],
            uarts: vec![],
            logic: None,
        };
        let fallback = super::resolve_interfaces(&empty);
        assert_eq!(fallback.reset_port, None);
        assert_eq!(fallback.uarts.len(), 4);
        assert_eq!(super::resolve_boot_uart_port(&fallback.uarts), "COM9");
        assert_eq!(
            super::resolve_verify_uarts(&fallback.uarts)
                .into_iter()
                .map(|u| u.port.as_str())
                .collect::<Vec<_>>(),
            vec!["COM10", "COM11"]
        );

        let custom = hil_proto::BoardProfile {
            id: "am62x_sk".to_string(),
            display_name: "Custom".to_string(),
            soc: "AM62X".to_string(),
            probe: None,
            observers: vec![],
            reset_chain: vec![hil_proto::ResetStepConfig {
                plugin: "firmata".to_string(),
                kind: hil_proto::ResetKind::Warm,
                enabled: true,
                boot_timeout_ms: 4000,
                config: serde_json::json!({ "port": "COM18" }),
            }],
            uarts: vec![
                hil_proto::UartConfig {
                    port: "COM20".to_string(),
                    label: "Main Custom".to_string(),
                    role: Some("main".to_string()),
                    baud_rate: 921_600,
                    auto_attach: false,
                },
                hil_proto::UartConfig {
                    port: "COM21".to_string(),
                    label: "WKUP Custom".to_string(),
                    role: Some("wkup".to_string()),
                    baud_rate: 115_200,
                    auto_attach: false,
                },
            ],
            logic: None,
        };
        let resolved = super::resolve_interfaces(&custom);
        assert_eq!(resolved.reset_port.as_deref(), Some("COM18"));
        assert_eq!(resolved.uarts.len(), 2);
        assert_eq!(super::resolve_boot_uart_port(&resolved.uarts), "COM20");
        assert_eq!(super::resolve_baud_for_port(&resolved.uarts, "COM20"), 921_600);
        assert_eq!(super::resolve_baud_for_port(&resolved.uarts, "COM99"), 115_200);
        assert_eq!(
            super::resolve_verify_uarts(&resolved.uarts)
                .into_iter()
                .map(|u| u.port.as_str())
                .collect::<Vec<_>>(),
            vec!["COM21"]
        );
        let steps = super::initial_boot_steps(Some("COM20"));
        assert_eq!(steps[1].label, "RBL Ready (COM20)");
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

    #[test]
    fn utf8_stream_decoder_handles_split_multibyte_chars() {
        let mut dec = Utf8StreamDecoder::default();
        // Split 4-byte '🚀' (F0 9F 9A 80) across two chunks
        let out1 = dec.push_bytes(&[b'h', b'i', b' ', 0xF0, 0x9F]);
        assert_eq!(out1, "hi ");
        let out2 = dec.push_bytes(&[0x9A, 0x80, b'\r', b'\n']);
        assert_eq!(out2, "🚀\r\n");

        // Split 3-byte '✓' (E2 9C 93) across three chunks with ANSI color
        let out3 = dec.push_bytes(b"\x1b[32m\xE2");
        assert_eq!(out3, "\x1b[32m");
        let out4 = dec.push_bytes(&[0x9C]);
        assert_eq!(out4, "");
        let out5 = dec.push_bytes(&[0x93, b'\x1b', b'[', b'0', b'm']);
        assert_eq!(out5, "✓\x1b[0m");

        // Invalid byte emits replacement char and recovers for following ASCII
        let out6 = dec.push_bytes(&[0xFF, b'o', b'k']);
        assert_eq!(out6, "\u{FFFD}ok");
    }

    #[test]
    fn normalize_tx_bytes_respects_eol_and_raw() {
        assert_eq!(normalize_tx_bytes("help", "crlf", false), b"help\r\n");
        assert_eq!(normalize_tx_bytes("help\n", "crlf", false), b"help\r\n");
        assert_eq!(normalize_tx_bytes("help\r\n", "crlf", false), b"help\r\n");
        assert_eq!(normalize_tx_bytes("a\nb", "crlf", false), b"a\r\nb\r\n");

        assert_eq!(normalize_tx_bytes("help", "lf", false), b"help\n");
        assert_eq!(normalize_tx_bytes("help\r\n", "lf", false), b"help\n");
        assert_eq!(normalize_tx_bytes("a\r\nb\r", "lf", false), b"a\nb\n");

        // Raw mode sends UTF-8 and control characters verbatim
        assert_eq!(normalize_tx_bytes("\x03", "crlf", true), b"\x03");
        assert_eq!(normalize_tx_bytes("ls\r", "lf", true), b"ls\r");
        assert_eq!(normalize_tx_bytes("🚀", "crlf", true), "🚀".as_bytes());
    }

    #[test]
    fn uart_stream_buffer_caps_and_clears() {
        let mut buf = UartStreamBuffer::default();
        let big = "x".repeat(4096);
        for _ in 0..32 {
            buf.push_text(big.clone());
        }
        assert!(buf.total_bytes <= MAX_STREAM_BYTES);
        assert_eq!(buf.generation, 0);
        buf.clear();
        assert_eq!(buf.total_bytes, 0);
        assert!(buf.chunks.is_empty());
        assert_eq!(buf.generation, 1);
    }

    #[test]
    fn studio_html_has_pty_terminal_and_eol_controls() {
        assert!(INDEX_HTML.contains("@xterm/xterm@5.5.0"));
        assert!(INDEX_HTML.contains("FallbackPtyTerminal"));
        assert!(INDEX_HTML.contains("hil_uart_eol_v1"));
        assert!(INDEX_HTML.contains("/api/uart/tx"));
        assert!(INDEX_HTML.contains("/api/uart/clear"));
        assert!(INDEX_HTML.contains("uart_streams"));
    }

    #[test]
    fn matches_port_command_line_checks_case_insensitive_tokens() {
        assert!(matches_port_command_line("... -p COM9 ...", "COM9"));
        assert!(matches_port_command_line(
            "python uart_bootloader.py -p com9 --cfg=foo",
            "COM9"
        ));
        assert!(matches_port_command_line(
            r"putty.exe -serial \\.\COM9",
            "COM9"
        ));
        assert!(!matches_port_command_line("... -p COM19 ...", "COM9"));
        assert!(!matches_port_command_line("... -p COM90 ...", "COM9"));
        assert!(!matches_port_command_line("", "COM9"));
    }

    #[test]
    fn is_busy_uart_process_excludes_self_pid_and_matches_port_or_ai_hil() {
        let self_pid = 4242;
        assert!(!is_busy_uart_process(
            self_pid,
            "ai-hil.exe",
            "ai-hil.exe serve -p COM9",
            "COM9",
            self_pid
        ));
        assert!(!is_busy_uart_process(
            0,
            "System Idle Process",
            "",
            "COM9",
            self_pid
        ));
        assert!(is_busy_uart_process(
            9001,
            "ai-hil.exe",
            "ai-hil.exe mcp",
            "COM9",
            self_pid
        ));
        assert!(is_busy_uart_process(
            9002,
            "python.exe",
            "python uart_bootloader.py -p com9",
            "COM9",
            self_pid
        ));
        assert!(!is_busy_uart_process(
            9003,
            "python.exe",
            "python uart_bootloader.py -p COM19",
            "COM9",
            self_pid
        ));
    }

    #[test]
    fn is_port_busy_error_detects_access_denied_and_busy() {
        assert!(is_port_busy_error("Failed to attach COM9: Access is denied."));
        assert!(is_port_busy_error("Port COM9 is busy"));
        assert!(!is_port_busy_error("Invalid baud rate"));
    }

    #[test]
    fn studio_html_has_force_kill_controls() {
        assert!(INDEX_HTML.contains("forceKillPort"));
        assert!(INDEX_HTML.contains("/api/uart/force-kill"));
        assert!(INDEX_HTML.contains("Kill Busy"));
        assert!(INDEX_HTML.contains("Kill Busy & Retry"));
    }

    #[test]
    fn ws_accept_key_matches_rfc6455_vector() {
        assert_eq!(
            super::ws_rfc6455::ws_accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[tokio::test]
    async fn ws_frame_roundtrip_masked_and_unmasked() {
        use tokio::io::AsyncWriteExt;

        // Server -> client unmasked frame (small and >125 bytes)
        let small = b"hello uart";
        let mut buf = Vec::new();
        super::ws_rfc6455::write_ws_frame(&mut buf, 0x1, small)
            .await
            .unwrap();
        let mut cursor = std::io::Cursor::new(&buf);
        let decoded = super::ws_rfc6455::read_ws_frame(&mut cursor)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(decoded.opcode, 0x1);
        assert_eq!(decoded.payload, small);

        // 16-bit extended length (>125 bytes)
        let medium = vec![b'A'; 300];
        let mut buf_med = Vec::new();
        super::ws_rfc6455::write_ws_frame(&mut buf_med, 0x1, &medium)
            .await
            .unwrap();
        let mut cursor_med = std::io::Cursor::new(&buf_med);
        let decoded_med = super::ws_rfc6455::read_ws_frame(&mut cursor_med)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(decoded_med.opcode, 0x1);
        assert_eq!(decoded_med.payload, medium);

        // Client -> server masked frame
        let client_payload = br#"{"type":"tx","data":"help","eol":"crlf","raw":false}"#;
        let mask = [0x37u8, 0xfa, 0x21, 0x3d];
        let mut client_wire = Vec::new();
        client_wire.write_all(&[0x81, 0x80 | (client_payload.len() as u8)]).await.unwrap();
        client_wire.write_all(&mask).await.unwrap();
        for (i, b) in client_payload.iter().enumerate() {
            client_wire.push(b ^ mask[i % 4]);
        }
        let mut cursor_cli = std::io::Cursor::new(&client_wire);
        let decoded_cli = super::ws_rfc6455::read_ws_frame(&mut cursor_cli)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(decoded_cli.opcode, 0x1);
        assert_eq!(decoded_cli.payload, client_payload);
    }

    #[test]
    fn studio_html_has_websocket_uart_client() {
        assert!(INDEX_HTML.contains("/ws/uart"));
        assert!(INDEX_HTML.contains("uartSockets"));
        assert!(INDEX_HTML.contains("WS LIVE"));
    }

    #[test]
    fn studio_html_has_dockable_logic_analyzer_and_i2c_pane() {
        assert!(INDEX_HTML.contains("id=\"win-logic\""));
        assert!(INDEX_HTML.contains("toggleMinimize('win-logic')"));
        assert!(INDEX_HTML.contains("closePane('win-logic')"));
        assert!(INDEX_HTML.contains("toggleFloat('win-logic')"));
        assert!(INDEX_HTML.contains("/api/logic/status"));
        assert!(INDEX_HTML.contains("/api/logic/capture"));
        assert!(INDEX_HTML.contains("/api/logic/stop"));
        assert!(INDEX_HTML.contains("/api/logic/burst"));
        assert!(INDEX_HTML.contains("/api/logic/i2c"));
        assert!(INDEX_HTML.contains("id=\"logicWaveCanvas\""));
        assert!(INDEX_HTML.contains("id=\"logicI2cBody\""));
        assert!(INDEX_HTML.contains("Auto-Burst"));
    }

    #[tokio::test]
    async fn studio_api_logic_endpoints_work_with_mock_logic2() {
        use std::collections::HashMap;
        use std::sync::Arc;
        use hil_core::PluginRegistry;
        use hil_mcp::McpServer;
        use serde_json::Value;
        use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
        use tokio::net::TcpListener;

        // Spawn mock Saleae Logic 2 Streamable HTTP MCP server
        let logic_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let logic_addr = logic_listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = logic_listener.accept().await else {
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
                        let _ = sock.write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                        return;
                    }

                    let rpc_resp = match method {
                        "initialize" => serde_json::json!({
                            "jsonrpc": "2.0", "id": id,
                            "result": { "protocolVersion": "2024-11-05", "capabilities": { "tools": {} } }
                        }),
                        "tools/call" => {
                            let tool_name = req["params"]["name"].as_str().unwrap_or("");
                            let args = &req["params"]["arguments"];
                            let payload = match tool_name {
                                "get_devices" => serde_json::json!({
                                    "devices": [{ "device_id": "STUDIO-MOCK-8CH", "device_type": "Logic 8" }]
                                }),
                                "start_capture" => serde_json::json!({
                                    "capture_id": "cap_studio_1",
                                    "capture_mode": args["capture_mode"]
                                }),
                                "wait_capture" | "stop_capture" | "close_capture" | "remove_analyzer" => serde_json::json!({ "ok": true }),
                                "add_analyzer" => serde_json::json!({ "analyzer_id": "ana_studio_i2c" }),
                                "export_data_table_csv" => {
                                    let fp = args["filepath"].as_str().unwrap();
                                    std::fs::write(
                                        fp,
                                        "name,type,start_time,duration,ack,address,read,data\nI2C,start,0.002,0.00001,,,,\nI2C,address,0.00201,0.00002,true,0x50,true,\nI2C,data,0.00203,0.00002,true,,,0x3C\nI2C,stop,0.00205,0.00001,,,,\n",
                                    ).unwrap();
                                    serde_json::json!({ "exported": true })
                                }
                                "export_raw_data_csv" => {
                                    let dir = args["directory"].as_str().unwrap();
                                    std::fs::create_dir_all(dir).unwrap();
                                    std::fs::write(
                                        std::path::Path::new(dir).join("digital.csv"),
                                        "Time [s],Channel 0,Channel 1\n0.000,1,1\n0.001,0,1\n0.002,1,0\n",
                                    ).unwrap();
                                    serde_json::json!({ "exported": true })
                                }
                                _ => serde_json::json!({}),
                            };
                            serde_json::json!({
                                "jsonrpc": "2.0", "id": id,
                                "result": { "content": [{ "type": "text", "text": payload.to_string() }] }
                            })
                        }
                        _ => serde_json::json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Method not found" } }),
                    };
                    let body = rpc_resp.to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(), body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        // Spawn Studio HTTP server wired to mock Logic 2
        let profile = hil_proto::BoardProfile {
            id: "am62x_sk".to_string(),
            display_name: "Test AM62x-SK".to_string(),
            soc: "AM62X".to_string(),
            probe: None,
            observers: vec![],
            reset_chain: vec![hil_proto::ResetStepConfig {
                plugin: "firmata".to_string(),
                kind: hil_proto::ResetKind::Warm,
                enabled: true,
                boot_timeout_ms: 4000,
                config: serde_json::json!({ "port": "COM18" }),
            }],
            uarts: vec![hil_proto::UartConfig {
                port: "COM20".to_string(),
                label: "Main UART0".to_string(),
                role: Some("main".to_string()),
                baud_rate: 115_200,
                auto_attach: false,
            }],
            logic: None,
        };
        let mcp = Arc::new(McpServer::with_logic_url(
            profile,
            Arc::new(PluginRegistry::new()),
            Some(format!("http://{}", logic_addr)),
        ));
        let state = Arc::new(super::AppState {
            mcp,
            bind_addr: "127.0.0.1:0".to_string(),
            busy: tokio::sync::Mutex::new(()),
            logic_busy: tokio::sync::Mutex::new(()),
            attached_uarts: std::sync::Mutex::new(HashMap::new()),
            boot_pipeline: std::sync::Mutex::new(BootPipelineState::default()),
            auto_burst: std::sync::Mutex::new(super::AutoBurstState::default()),
        });
        let studio_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let studio_addr = studio_listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((s, _)) = studio_listener.accept().await else { break; };
                let st = state.clone();
                tokio::spawn(async move {
                    let _ = super::handle_conn(s, st).await;
                });
            }
        });

        async fn http_call(addr: std::net::SocketAddr, method: &str, path: &str, body: &str) -> Value {
            let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
            let req = format!(
                "{} {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                method, path, addr, body.len(), body
            );
            s.write_all(req.as_bytes()).await.unwrap();
            let mut raw = Vec::new();
            s.read_to_end(&mut raw).await.unwrap();
            let text = String::from_utf8_lossy(&raw);
            let body_part = text.split("\r\n\r\n").nth(1).unwrap_or("");
            serde_json::from_str(body_part).unwrap()
        }

        let status = http_call(studio_addr, "GET", "/api/status", "").await;
        assert_eq!(status["interfaces"]["reset_port"], "COM18");
        assert_eq!(status["interfaces"]["uarts"][0]["port"], "COM20");
        assert_eq!(status["interfaces"]["uarts"][0]["role"], "main");

        let st = http_call(studio_addr, "GET", "/api/logic/status", "").await;
        assert_eq!(st["connected"], true);
        assert_eq!(st["devices"][0]["device_id"], "STUDIO-MOCK-8CH");

        let cap = http_call(
            studio_addr,
            "POST",
            "/api/logic/capture",
            r#"{"mode":"digital_trigger","trigger_channel":0,"trigger_edge":"falling"}"#,
        ).await;
        assert_eq!(cap["ok"], true);
        assert_eq!(cap["capture"]["capture_id"], "cap_studio_1");
        assert_eq!(cap["capture"]["mode"], "digital_trigger");

        let i2c = http_call(studio_addr, "GET", "/api/logic/i2c", "").await;
        assert_eq!(i2c["ok"], true);
        assert_eq!(i2c["transactions"][0]["address"], "0x50");
        assert_eq!(i2c["transactions"][0]["direction"], "R");

        let wave = http_call(studio_addr, "GET", "/api/logic/waveform", "").await;
        assert_eq!(wave["ok"], true);
        assert_eq!(wave["traces"].as_array().unwrap().len(), 2);

        let burst_on = http_call(studio_addr, "POST", "/api/logic/burst", r#"{"enabled":true}"#).await;
        assert_eq!(burst_on["ok"], true);
        assert_eq!(burst_on["auto_burst"]["enabled"], true);
        assert_eq!(burst_on["auto_burst"]["duration_s"], 0.25);
        assert_eq!(burst_on["auto_burst"]["interval_ms"], 25);

        tokio::time::sleep(std::time::Duration::from_millis(60)).await;

        let stop = http_call(studio_addr, "POST", "/api/logic/stop", "{}").await;
        assert_eq!(stop["ok"], true);
        assert_eq!(stop["auto_burst"], false);
    }
}
