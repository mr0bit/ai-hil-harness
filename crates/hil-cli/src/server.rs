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

struct SharedUartStream {
    stream: Arc<StdMutex<UartStreamBuffer>>,
    broadcast_tx: tokio::sync::broadcast::Sender<WsUartEvent>,
}

struct AppState {
    mcp: Arc<McpServer>,
    bind_addr: String,
    busy: Mutex<()>,
    logic_busy: Mutex<()>,
    attached_uarts: StdMutex<HashMap<String, AttachedUart>>,
    uart_streams: StdMutex<HashMap<String, SharedUartStream>>,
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

    let reset_mode = match request.reset_mode.as_str() {
        "none" => None,
        "cold" => Some("cold"),
        "warm" => Some("warm"),
        _ => state.mcp.resolve_auto_dfu_reset_mode(),
    };

    state.mcp.update_dfu_boot_status(|status| {
        status.uart_port = uart_port.clone();
        status.image_directory = Some(request.image_directory.to_string_lossy().into_owned());
        status.prompt_verified = false;
        status.elapsed_ms = Some(0);
        status.reset_mode = Some(reset_mode.unwrap_or("none").to_string());
        status.source = Some("gui".to_string());
    });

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
    fn get_or_create_stream(
        &self,
        port_name: &str,
    ) -> (
        Arc<StdMutex<UartStreamBuffer>>,
        tokio::sync::broadcast::Sender<WsUartEvent>,
    ) {
        let mut map = self.uart_streams.lock().expect("uart_streams lock poisoned");
        let entry = map.entry(port_name.to_string()).or_insert_with(|| {
            let (broadcast_tx, _) = tokio::sync::broadcast::channel::<WsUartEvent>(1024);
            SharedUartStream {
                stream: Arc::new(StdMutex::new(UartStreamBuffer::default())),
                broadcast_tx,
            }
        });
        (entry.stream.clone(), entry.broadcast_tx.clone())
    }

    fn append_stream_bytes(&self, port_name: &str, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let text = String::from_utf8_lossy(bytes).into_owned();
        let (stream, broadcast_tx) = self.get_or_create_stream(port_name);
        let chunk_opt = stream.lock().ok().map(|mut guard| {
            guard.rx_bytes += bytes.len() as u64;
            guard.push_text(text)
        }).flatten();
        if let Some(chunk) = chunk_opt {
            let _ = broadcast_tx.send(WsUartEvent::Rx(chunk));
        }
    }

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

        let (stream, broadcast_tx) = self.get_or_create_stream(port_name);
        let running = Arc::new(AtomicBool::new(true));
        let (tx_sender, tx_rx) = std::sync::mpsc::channel::<Vec<u8>>();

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
        if let Ok(map) = self.uart_streams.lock() {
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
        if let Ok(map) = self.uart_streams.lock() {
            for (port, entry) in map.iter() {
                if let Ok(guard) = entry.stream.lock() {
                    out.insert(port.clone(), guard.snapshot());
                }
            }
        }
        out
    }
}

impl hil_mcp::UartBridge for AppState {
    fn is_attached(&self, port: &str) -> bool {
        self.attached_uarts
            .lock()
            .ok()
            .and_then(|map| map.get(port).map(|e| e.running.load(Ordering::SeqCst)))
            .unwrap_or(false)
    }

    fn current_seq(&self, port: &str) -> Option<u64> {
        self.uart_streams
            .lock()
            .ok()
            .and_then(|map| map.get(port)?.stream.lock().ok().map(|g| g.next_seq))
    }

    fn read_since(&self, port: &str, since_seq: u64) -> Vec<u8> {
        let mut out = Vec::new();
        if let Ok(map) = self.uart_streams.lock() {
            if let Some(entry) = map.get(port) {
                if let Ok(guard) = entry.stream.lock() {
                    for chunk in guard.chunks.iter().filter(|c| c.seq > since_seq) {
                        out.extend_from_slice(chunk.text.as_bytes());
                    }
                }
            }
        }
        out
    }

    fn write_raw(&self, port: &str, bytes: &[u8]) -> Result<()> {
        let tx_sender = {
            let map = self
                .attached_uarts
                .lock()
                .map_err(|_| anyhow::anyhow!("UART map poisoned"))?;
            let entry = map
                .get(port)
                .filter(|e| e.running.load(Ordering::SeqCst))
                .ok_or_else(|| anyhow::anyhow!("Port {} is not attached", port))?;
            entry.tx_sender.clone()
        };
        tx_sender
            .send(bytes.to_vec())
            .map_err(|_| anyhow::anyhow!("Port {} TX channel closed", port))?;
        Ok(())
    }

    fn publish_traffic(&self, port: &str, _direction: &str, data: &[u8]) {
        self.append_stream_bytes(port, data);
    }
}

impl AppState {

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
        uart_streams: StdMutex::new(HashMap::new()),
        boot_pipeline: StdMutex::new(initial_bp),
        auto_burst: StdMutex::new(AutoBurstState::default()),
    });
    state.mcp.set_uart_bridge(state.clone());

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
        ("GET", "/assets/app.js") => ("200 OK", "application/javascript; charset=utf-8", APP_JS.to_string()),
        ("GET", "/assets/app.css") => ("200 OK", "text/css; charset=utf-8", APP_CSS.to_string()),
        ("GET", "/hil-harness-logo.svg") | ("GET", "/favicon.ico") => ("200 OK", "image/svg+xml; charset=utf-8", LOGO_SVG.to_string()),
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
            let t0 = Instant::now();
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
                Ok(()) => {
                    let resp = serde_json::json!({"ok":true,"port":port,"baud_rate":baud_rate});
                    state.mcp.record_tool_log(
                        "uart",
                        "uart_attach",
                        serde_json::json!({"port": port, "baud_rate": baud_rate}),
                        t0.elapsed().as_millis() as u64,
                        true,
                        resp.clone(),
                    );
                    ("200 OK", "application/json", r#"{"ok":true}"#.to_string())
                }
                Err(e) => {
                    let msg = e.to_string();
                    let resp = serde_json::json!({"ok":false,"error":msg});
                    state.mcp.record_tool_log(
                        "uart",
                        "uart_attach",
                        serde_json::json!({"port": port, "baud_rate": baud_rate}),
                        t0.elapsed().as_millis() as u64,
                        false,
                        resp.clone(),
                    );
                    let status = if is_port_busy_error(&msg) {
                        "409 Conflict"
                    } else {
                        "500 Internal Server Error"
                    };
                    (status, "application/json", resp.to_string())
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
            let t0 = Instant::now();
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
            let resp = serde_json::json!({"ok":true,"port":port});
            state.mcp.record_tool_log(
                "uart",
                "uart_yield",
                serde_json::json!({"port": port}),
                t0.elapsed().as_millis() as u64,
                true,
                resp,
            );
            ("200 OK", "application/json", r#"{"ok":true}"#.to_string())
        }
        ("POST", "/api/uart/yield-all") => {
            state.yield_all();
            ("200 OK", "application/json", r#"{"ok":true}"#.to_string())
        }
        ("POST", "/api/uart/tx") => {
            let t0 = Instant::now();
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
            let params = serde_json::json!({
                "port": req.port,
                "data": req.data,
                "eol": req.eol,
                "raw": req.raw,
            });
            match state.tx_uart(&req.port, &req.data, &req.eol, req.raw) {
                Ok(bytes) => {
                    let resp = serde_json::json!({"ok":true,"bytes":bytes});
                    state.mcp.record_tool_log(
                        "uart",
                        "uart_tx",
                        params,
                        t0.elapsed().as_millis() as u64,
                        true,
                        resp.clone(),
                    );
                    ("200 OK", "application/json", resp.to_string())
                }
                Err(e) => {
                    let resp = serde_json::json!({"ok":false,"error":e.to_string()});
                    state.mcp.record_tool_log(
                        "uart",
                        "uart_tx",
                        params,
                        t0.elapsed().as_millis() as u64,
                        false,
                        resp.clone(),
                    );
                    ("409 Conflict", "application/json", resp.to_string())
                }
            }
        }
        ("POST", "/api/uart/clear") => {
            let t0 = Instant::now();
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
            let resp = serde_json::json!({"ok":true,"port":req.port});
            state.mcp.record_tool_log(
                "uart",
                "uart_clear",
                serde_json::json!({"port": req.port}),
                t0.elapsed().as_millis() as u64,
                true,
                resp,
            );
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
        let (stream, broadcast_tx) = state.get_or_create_stream(&port);
        let rx = broadcast_tx.subscribe();
        let snap = stream.lock().ok().map(|guard| {
            let chunks: Vec<StreamChunk> = guard
                .chunks
                .iter()
                .filter(|c| c.seq > since)
                .cloned()
                .collect();
            (guard.generation, chunks)
        });
        snap.map(|(generation, chunks)| (rx, generation, chunks))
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
                    Ok(WsUartEvent::Detached) => {
                        let _ = ws_rfc6455::write_ws_frame(&mut ws_write, 0x1, br#"{"type":"detached"}"#).await;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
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

const INDEX_HTML: &str = include_str!("../../../studio-ui/dist/index.html");
const APP_JS: &str = include_str!("../../../studio-ui/dist/assets/app.js");
const APP_CSS: &str = include_str!("../../../studio-ui/dist/assets/app.css");
const LOGO_SVG: &str = include_str!("../../../studio-ui/dist/hil-harness-logo.svg");

#[cfg(test)]
mod tests {
    use super::{
        apply_parsed_boot_line, is_port_busy_error, normalize_tx_bytes, parse_boot_line,
        BootLineKind, BootPipelineState, UartStreamBuffer, Utf8StreamDecoder, APP_CSS, APP_JS,
        INDEX_HTML, LOGO_SVG, MAX_STREAM_BYTES,
    };
    use hil_mcp::{is_busy_uart_process, matches_port_command_line};

    #[test]
    fn studio_ui_embeds_logo_themes_and_shell_assets() {
        assert!(INDEX_HTML.contains("/assets/app.js"));
        assert!(INDEX_HTML.contains("/assets/app.css"));
        assert!(INDEX_HTML.contains("/hil-harness-logo.svg"));
        assert_eq!(LOGO_SVG.matches("<path ").count(), 5, "logo must be pure 5-path vector");
        assert!(!LOGO_SVG.contains("<image"), "logo must not contain raster images");
        for theme in ["flowos", "obsidian", "paper", "amber"] {
            assert!(
                APP_CSS.contains(&format!("data-theme={theme}"))
                    || APP_CSS.contains(&format!("data-theme=\"{theme}\"")),
                "missing theme token block for {theme}"
            );
        }
        assert!(
            APP_CSS.contains("data-compact=true")
                || APP_CSS.contains("data-compact=\"true\"")
        );
    }

    #[test]
    fn studio_ui_has_boot_pipeline_and_twin_controls() {
        assert!(APP_JS.contains("Bench Setup"));
        assert!(APP_JS.contains("Send U-Boot RAM Firmware"));
        assert!(APP_JS.contains("Boot Hello World"));
        assert!(APP_JS.contains("/api/boot/usb-dfu"));
        assert!(APP_JS.contains("/api/boot"));
        assert!(APP_JS.contains("/api/status"));
        assert!(APP_JS.contains("ai-hil:dock-tree"));
        assert!(APP_JS.contains("MCP Activity"));
        assert!(APP_JS.contains("Ctrl+K"));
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
        assert!(APP_JS.contains("/api/uart/attach"));
        assert!(APP_JS.contains("/api/uart/yield"));
        assert!(APP_JS.contains("/api/uart/tx"));
        assert!(APP_JS.contains("/api/uart/clear"));
        assert!(APP_JS.contains("uart_streams"));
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
        assert!(APP_JS.contains("/api/uart/force-kill"));
        assert!(APP_JS.contains("Force-release port"));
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
        assert!(APP_JS.contains("/ws/uart"));
        assert!(APP_JS.contains("replay"));
        assert!(APP_JS.contains("detached"));
    }

    #[test]
    fn studio_html_has_dockable_logic_analyzer_and_i2c_pane() {
        assert!(APP_JS.contains("/api/logic/status"));
        assert!(APP_JS.contains("/api/logic/capture"));
        assert!(APP_JS.contains("/api/logic/stop"));
        assert!(APP_JS.contains("/api/logic/burst"));
        assert!(APP_JS.contains("/api/logic/i2c"));
        assert!(APP_JS.contains("/api/logic/waveform"));
        assert!(APP_JS.contains("Auto-Burst"));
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
            uart_streams: std::sync::Mutex::new(HashMap::new()),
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
