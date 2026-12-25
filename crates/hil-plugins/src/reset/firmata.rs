use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use async_trait::async_trait;
use hil_core::{PluginContext, ResetPlugin};
use hil_proto::{ResetKind, ResetOutcome};
use serde::Deserialize;
use serde_json::Value;

const SET_PIN_MODE: u8 = 0xF4;
const SET_DIGITAL_PIN_VALUE: u8 = 0xF5;
const PIN_MODE_INPUT: u8 = 0x00;
const PIN_MODE_OUTPUT: u8 = 0x01;
const HANDSHAKE_TIMEOUT_MS: u64 = 4000;
const POST_HANDSHAKE_SETTLE_MS: u64 = 400;
const POST_RELEASE_SETTLE_MS: u64 = 200;
const DEFAULT_RELEASE_PINS: [u8; 2] = [2, 3];

static FIRMATA_POOL: LazyLock<Mutex<HashMap<String, Box<dyn serialport::SerialPort>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[derive(Debug, Deserialize)]
pub struct FirmataResetConfig {
    pub port: String,
    #[serde(default = "default_baud")]
    pub baud_rate: u32,
    pub pin: u8,
    #[serde(default = "default_true")]
    pub active_low: bool,
    #[serde(default = "default_true")]
    pub open_drain: bool,
    #[serde(default = "default_pulse_ms")]
    pub pulse_ms: u64,
    #[serde(default = "default_true")]
    pub keep_open: bool,
}

fn default_baud() -> u32 {
    57_600
}
fn default_true() -> bool {
    true
}
fn default_pulse_ms() -> u64 {
    100
}

pub fn encode_open_drain_pulse(pin: u8, active_low: bool, open_drain: bool) -> ([u8; 6], [u8; 3]) {
    let assert_val = if active_low { 0x00 } else { 0x01 };
    let assert_seq = [
        SET_PIN_MODE,
        pin,
        PIN_MODE_OUTPUT,
        SET_DIGITAL_PIN_VALUE,
        pin,
        assert_val,
    ];
    let release_seq = if open_drain {
        [SET_PIN_MODE, pin, PIN_MODE_INPUT]
    } else {
        let idle_val = if active_low { 0x01 } else { 0x00 };
        [SET_DIGITAL_PIN_VALUE, pin, idle_val]
    };
    (assert_seq, release_seq)
}

pub fn encode_input_release(pins: &[u8]) -> Vec<u8> {
    let mut seq = Vec::with_capacity(pins.len() * 3);
    for &pin in pins {
        seq.extend_from_slice(&[SET_PIN_MODE, pin, PIN_MODE_INPUT]);
    }
    seq
}

fn default_release_pins(active_pin: u8) -> Vec<u8> {
    let mut pins = DEFAULT_RELEASE_PINS.to_vec();
    if !pins.contains(&active_pin) {
        pins.push(active_pin);
    }
    pins
}

fn open_and_handshake(
    port_name: &str,
    baud: u32,
    release_pins: &[u8],
) -> Result<Box<dyn serialport::SerialPort>> {
    let mut port = serialport::new(port_name, baud)
        .timeout(Duration::from_millis(200))
        .open()
        .map_err(|e| anyhow!("Failed to open Firmata port '{}': {}", port_name, e))?;

    let _ = port.write_data_terminal_ready(true);
    let _ = port.write_request_to_send(true);

    let deadline = Instant::now() + Duration::from_millis(HANDSHAKE_TIMEOUT_MS);
    let mut buf = [0u8; 64];
    let mut saw_firmata = false;
    while Instant::now() < deadline {
        if let Ok(n) = port.read(&mut buf) {
            if n > 0 && buf[..n].contains(&0xF9) {
                saw_firmata = true;
                break;
            }
        }
    }
    if saw_firmata {
        // Wait for StandardFirmata.ino setup() and firmware sysex string to finish
        // before releasing reset lines to Hi-Z INPUT.
        std::thread::sleep(Duration::from_millis(POST_HANDSHAKE_SETTLE_MS));
    }
    let release_seq = encode_input_release(release_pins);
    if !release_seq.is_empty() {
        port.write_all(&release_seq)?;
        port.flush()?;
        std::thread::sleep(Duration::from_millis(POST_RELEASE_SETTLE_MS));
    }
    Ok(port)
}

/// Ensures the Firmata serial handle is open in the process-wide pool,
/// has completed its `0xF9` handshake once, and has released `release_pins`
/// to `INPUT` (Hi-Z) mode so subsequent resets never reboot the Arduino Due.
pub fn ensure_connected(port_name: &str, baud: u32, release_pins: &[u8]) -> Result<()> {
    let mut pool = FIRMATA_POOL
        .lock()
        .map_err(|_| anyhow!("Firmata port pool poisoned"))?;
    if !pool.contains_key(port_name) {
        let port = open_and_handshake(port_name, baud, release_pins)?;
        pool.insert(port_name.to_string(), port);
    }
    Ok(())
}

fn pulse_on_port(
    port: &mut dyn serialport::SerialPort,
    pin: u8,
    active_low: bool,
    open_drain: bool,
    pulse_ms: u64,
) -> Result<()> {
    let (assert_seq, release_seq) = encode_open_drain_pulse(pin, active_low, open_drain);
    let port_idx = (pin / 8) & 0x0F;
    let bit_mask = 1u8 << (pin % 8);
    let port_assert = if active_low {
        [0x90 | port_idx, 0x00, 0x00]
    } else {
        [0x90 | port_idx, bit_mask & 0x7F, (bit_mask >> 7) & 0x01]
    };

    port.write_all(&assert_seq)?;
    port.write_all(&port_assert)?;
    port.flush()?;
    std::thread::sleep(Duration::from_millis(pulse_ms));
    port.write_all(&release_seq)?;
    port.flush()?;
    Ok(())
}

pub struct FirmataResetPlugin {
    kind: ResetKind,
    cfg: FirmataResetConfig,
}

impl FirmataResetPlugin {
    pub fn from_value(kind: ResetKind, value: &Value) -> Result<Self> {
        let cfg: FirmataResetConfig = serde_json::from_value(value.clone())?;
        Ok(Self { kind, cfg })
    }
}

#[async_trait]
impl ResetPlugin for FirmataResetPlugin {
    fn id(&self) -> &str {
        "firmata"
    }

    fn kind(&self) -> ResetKind {
        self.kind
    }

    async fn execute(&self, _ctx: &PluginContext<'_>) -> Result<ResetOutcome> {
        let port_name = self.cfg.port.clone();
        let baud = self.cfg.baud_rate;
        let pin = self.cfg.pin;
        let active_low = self.cfg.active_low;
        let open_drain = self.cfg.open_drain;
        let pulse_ms = self.cfg.pulse_ms;
        let keep_open = self.cfg.keep_open;

        tokio::task::spawn_blocking(move || -> Result<()> {
            let release_pins = default_release_pins(pin);
            if keep_open {
                let mut pool = FIRMATA_POOL
                    .lock()
                    .map_err(|_| anyhow!("Firmata port pool poisoned"))?;
                if !pool.contains_key(&port_name) {
                    let port = open_and_handshake(&port_name, baud, &release_pins)?;
                    pool.insert(port_name.clone(), port);
                }
                let port = pool.get_mut(&port_name).unwrap();
                if pulse_on_port(port.as_mut(), pin, active_low, open_drain, pulse_ms).is_err() {
                    // Reopen once if USB cable was replugged
                    pool.remove(&port_name);
                    let mut fresh = open_and_handshake(&port_name, baud, &release_pins)?;
                    pulse_on_port(fresh.as_mut(), pin, active_low, open_drain, pulse_ms)?;
                    pool.insert(port_name, fresh);
                }
            } else {
                let mut port = open_and_handshake(&port_name, baud, &release_pins)?;
                pulse_on_port(port.as_mut(), pin, active_low, open_drain, pulse_ms)?;
            }
            Ok(())
        })
        .await??;

        Ok(ResetOutcome {
            plugin_id: self.id().to_string(),
            kind: self.kind,
            applied: true,
            message: format!(
                "Pulsed Firmata pin D{} ({} ms, open_drain={}, keep_open={}) on {}",
                self.cfg.pin,
                self.cfg.pulse_ms,
                self.cfg.open_drain,
                self.cfg.keep_open,
                self.cfg.port
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_open_drain_active_low_pulse() {
        let (assert_seq, release_seq) = encode_open_drain_pulse(2, true, true);
        assert_eq!(assert_seq, [0xF4, 2, 0x01, 0xF5, 2, 0x00]);
        assert_eq!(release_seq, [0xF4, 2, 0x00]);
    }

    #[test]
    fn encodes_input_release_for_d2_and_d3() {
        assert_eq!(encode_input_release(&[2, 3]), vec![0xF4, 2, 0x00, 0xF4, 3, 0x00]);
        assert_eq!(default_release_pins(2), vec![2, 3]);
        assert_eq!(default_release_pins(3), vec![2, 3]);
        assert_eq!(default_release_pins(4), vec![2, 3, 4]);
    }
}
