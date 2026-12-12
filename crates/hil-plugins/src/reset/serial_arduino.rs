use std::io::{BufRead, BufReader, Write};
use std::time::Duration;

use anyhow::{anyhow, Result};
use async_trait::async_trait;
use hil_core::{PluginContext, ResetPlugin};
use hil_proto::{ResetKind, ResetOutcome};
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArduinoResetMode {
    OpenDrainReset,
    RelayCycle,
}

#[derive(Debug, Deserialize)]
pub struct SerialArduinoConfig {
    pub port: String,
    #[serde(default = "default_baud")]
    pub baud_rate: u32,
    #[serde(default = "default_mode")]
    pub mode: ArduinoResetMode,
    #[serde(default = "default_pulse_ms")]
    pub pulse_ms: u64,
    #[serde(default = "default_off_ms")]
    pub off_duration_ms: u64,
}

fn default_baud() -> u32 {
    115_200
}
fn default_mode() -> ArduinoResetMode {
    ArduinoResetMode::OpenDrainReset
}
fn default_pulse_ms() -> u64 {
    100
}
fn default_off_ms() -> u64 {
    4000
}

pub struct SerialArduinoResetPlugin {
    kind: ResetKind,
    cfg: SerialArduinoConfig,
}

impl SerialArduinoResetPlugin {
    pub fn from_value(kind: ResetKind, value: &Value) -> Result<Self> {
        let cfg: SerialArduinoConfig = serde_json::from_value(value.clone())?;
        Ok(Self { kind, cfg })
    }

    fn send_command_blocking(&self, cmd: &str) -> Result<String> {
        let mut port = serialport::new(&self.cfg.port, self.cfg.baud_rate)
            .timeout(Duration::from_millis(2000))
            .open()
            .map_err(|e| anyhow!("Failed to open Arduino port '{}': {}", self.cfg.port, e))?;

        port.write_all(cmd.as_bytes())?;
        port.write_all(b"\n")?;
        port.flush()?;

        let mut reader = BufReader::new(port);
        let mut line = String::new();
        let _ = reader.read_line(&mut line);
        Ok(line.trim().to_string())
    }
}

#[async_trait]
impl ResetPlugin for SerialArduinoResetPlugin {
    fn id(&self) -> &str {
        "serial_arduino"
    }

    fn kind(&self) -> ResetKind {
        self.kind
    }

    async fn execute(&self, _ctx: &PluginContext<'_>) -> Result<ResetOutcome> {
        let cmd = match self.cfg.mode {
            ArduinoResetMode::OpenDrainReset => format!("RESET {}", self.cfg.pulse_ms),
            ArduinoResetMode::RelayCycle => format!("CYCLE {}", self.cfg.off_duration_ms),
        };
        let port_name = self.cfg.port.clone();
        let baud = self.cfg.baud_rate;
        let mode_label = match self.cfg.mode {
            ArduinoResetMode::OpenDrainReset => "open_drain_reset",
            ArduinoResetMode::RelayCycle => "relay_cycle",
        };
        let pulse_ms = self.cfg.pulse_ms;
        let off_ms = self.cfg.off_duration_ms;

        let ack = tokio::task::spawn_blocking(move || {
            let helper = SerialArduinoResetPlugin {
                kind: ResetKind::Cold,
                cfg: SerialArduinoConfig {
                    port: port_name,
                    baud_rate: baud,
                    mode: if mode_label == "open_drain_reset" {
                        ArduinoResetMode::OpenDrainReset
                    } else {
                        ArduinoResetMode::RelayCycle
                    },
                    pulse_ms,
                    off_duration_ms: off_ms,
                },
            };
            helper.send_command_blocking(&cmd)
        })
        .await??;

        Ok(ResetOutcome {
            plugin_id: self.id().to_string(),
            kind: self.kind,
            applied: true,
            message: format!(
                "Sent '{}' to Arduino on {} (ack: '{}')",
                mode_label, self.cfg.port, ack
            ),
        })
    }
}
