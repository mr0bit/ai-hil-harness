use std::collections::VecDeque;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use async_trait::async_trait;
use hil_core::ObserverPlugin;
use hil_proto::ObserverReport;
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use tokio::time::sleep;

const MAX_RING_LINES: usize = 5000;

#[derive(Debug, Deserialize)]
pub struct UartBannerConfig {
    pub port: String,
    #[serde(default = "default_baud")]
    pub baud_rate: u32,
    #[serde(default = "default_banner_regex")]
    pub boot_banner_regex: String,
}

fn default_baud() -> u32 {
    115_200
}
fn default_banner_regex() -> String {
    "(SBL|SYSFW|U-Boot|Booting)".to_string()
}

pub struct UartBannerObserver {
    cfg: UartBannerConfig,
    regex: Regex,
    lines: Arc<Mutex<VecDeque<String>>>,
    running: Arc<AtomicBool>,
}

impl UartBannerObserver {
    pub fn from_value(value: &Value) -> Result<Self> {
        let cfg: UartBannerConfig = serde_json::from_value(value.clone())?;
        let regex = Regex::new(&cfg.boot_banner_regex)?;
        Ok(Self {
            cfg,
            regex,
            lines: Arc::new(Mutex::new(VecDeque::with_capacity(MAX_RING_LINES))),
            running: Arc::new(AtomicBool::new(false)),
        })
    }

    fn spawn_reader(&self) -> Result<()> {
        if self.running.swap(true, Ordering::SeqCst) {
            return Ok(());
        }

        let port_name = self.cfg.port.clone();
        let baud = self.cfg.baud_rate;
        let lines = self.lines.clone();
        let running = self.running.clone();

        let mut port = serialport::new(&port_name, baud)
            .timeout(Duration::from_millis(100))
            .open()
            .map_err(|e| {
                running.store(false, Ordering::SeqCst);
                anyhow!("Failed to open UART observer port '{}': {}", port_name, e)
            })?;

        std::thread::spawn(move || {
            let mut raw = [0u8; 256];
            let mut pending = String::new();
            while running.load(Ordering::SeqCst) {
                match port.read(&mut raw) {
                    Ok(0) => {
                        if !pending.is_empty() {
                            if let Ok(mut guard) = lines.lock() {
                                if guard.len() >= MAX_RING_LINES {
                                    guard.pop_front();
                                }
                                guard.push_back(std::mem::take(&mut pending));
                            }
                        }
                    }
                    Ok(n) => {
                        let text = String::from_utf8_lossy(&raw[..n]);
                        for ch in text.chars() {
                            if ch == '\n' {
                                let clean = pending.trim_end_matches('\r').to_string();
                                pending.clear();
                                if let Ok(mut guard) = lines.lock() {
                                    if guard.len() >= MAX_RING_LINES {
                                        guard.pop_front();
                                    }
                                    guard.push_back(clean);
                                }
                            } else if ch != '\r' {
                                pending.push(ch);
                            }
                        }
                        if !pending.is_empty() {
                            if let Ok(mut guard) = lines.lock() {
                                if guard.len() >= MAX_RING_LINES {
                                    guard.pop_front();
                                }
                                guard.push_back(std::mem::take(&mut pending));
                            }
                        }
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => {
                        if !pending.is_empty() {
                            if let Ok(mut guard) = lines.lock() {
                                if guard.len() >= MAX_RING_LINES {
                                    guard.pop_front();
                                }
                                guard.push_back(std::mem::take(&mut pending));
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            running.store(false, Ordering::SeqCst);
        });

        Ok(())
    }
}

#[async_trait]
impl ObserverPlugin for UartBannerObserver {
    fn id(&self) -> &str {
        "uart_banner"
    }

    async fn start(&mut self) -> Result<()> {
        self.spawn_reader()
    }

    async fn wait_for_boot(&self, timeout: Duration) -> Result<ObserverReport> {
        let start_idx = self.lines.lock().map(|g| g.len()).unwrap_or(0);
        let deadline = Instant::now() + timeout;

        while Instant::now() < deadline {
            if let Ok(guard) = self.lines.lock() {
                for line in guard.iter().skip(start_idx) {
                    if self.regex.is_match(line) {
                        let tail = guard.iter().rev().take(20).cloned().collect::<Vec<_>>();
                        return Ok(ObserverReport {
                            plugin_id: self.id().to_string(),
                            booted: true,
                            matched_line: Some(line.clone()),
                            tail: tail.into_iter().rev().collect(),
                        });
                    }
                }
            }
            sleep(Duration::from_millis(25)).await;
        }

        let tail = self.read_recent(20, None).await?;
        Ok(ObserverReport {
            plugin_id: self.id().to_string(),
            booted: false,
            matched_line: None,
            tail,
        })
    }

    async fn read_recent(&self, limit: usize, filter: Option<&str>) -> Result<Vec<String>> {
        let re = filter.map(Regex::new).transpose()?;
        let guard = self
            .lines
            .lock()
            .map_err(|_| anyhow!("UART ring buffer poisoned"))?;
        let filtered: Vec<String> = guard
            .iter()
            .filter(|line| re.as_ref().map_or(true, |r| r.is_match(line)))
            .cloned()
            .collect();
        let start = filtered.len().saturating_sub(limit);
        Ok(filtered[start..].to_vec())
    }

    async fn release(&mut self) -> Result<()> {
        self.running.store(false, Ordering::SeqCst);
        sleep(Duration::from_millis(50)).await;
        Ok(())
    }

    async fn acquire(&mut self) -> Result<()> {
        self.spawn_reader()
    }
}
