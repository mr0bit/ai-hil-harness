use std::time::Duration;

use anyhow::{anyhow, Result};
use async_trait::async_trait;
use hil_core::{PluginContext, ResetPlugin, SitaraI2cEngine};
use hil_proto::{ResetKind, ResetOutcome};
use serde::Deserialize;
use serde_json::Value;
use tokio::time::sleep;

#[derive(Debug, Deserialize)]
pub struct PmicWriteStep {
    pub reg: u8,
    pub val: u8,
    #[serde(default)]
    pub delay_ms: u64,
}

#[derive(Debug, Deserialize)]
pub struct TiPmicColdConfig {
    #[serde(default = "default_i2c_base")]
    pub i2c_base_addr: u64,
    #[serde(default = "default_func_clk")]
    pub i2c_func_clk_hz: u32,
    #[serde(default = "default_bus_khz")]
    pub i2c_bus_khz: u32,
    pub pmic_i2c_addr: u8,
    #[serde(default)]
    pub sequence: Vec<PmicWriteStep>,
}

fn default_i2c_base() -> u64 {
    0x2B20_0000
}
fn default_func_clk() -> u32 {
    96_000_000
}
fn default_bus_khz() -> u32 {
    100
}

pub struct TiPmicColdResetPlugin {
    kind: ResetKind,
    cfg: TiPmicColdConfig,
}

impl TiPmicColdResetPlugin {
    pub fn from_value(kind: ResetKind, value: &Value) -> Result<Self> {
        let cfg: TiPmicColdConfig = serde_json::from_value(value.clone())?;
        Ok(Self { kind, cfg })
    }
}

#[async_trait]
impl ResetPlugin for TiPmicColdResetPlugin {
    fn id(&self) -> &str {
        "ti_sitara_pmic_i2c"
    }

    fn kind(&self) -> ResetKind {
        self.kind
    }

    async fn execute(&self, ctx: &PluginContext<'_>) -> Result<ResetOutcome> {
        if self.cfg.sequence.is_empty() {
            return Ok(ResetOutcome {
                plugin_id: self.id().to_string(),
                kind: self.kind,
                applied: false,
                message: "PMIC I2C sequence is empty; skipping".to_string(),
            });
        }

        let probe_arc = ctx
            .probe
            .as_ref()
            .ok_or_else(|| anyhow!("ti_sitara_pmic_i2c requires an enabled ProbePlugin"))?;
        let mut probe = probe_arc.lock().await;
        probe.halt_all_cores().await?;

        let engine = SitaraI2cEngine::new(
            self.cfg.i2c_base_addr,
            self.cfg.i2c_func_clk_hz,
            self.cfg.i2c_bus_khz,
        );
        engine.init(&mut **probe).await?;

        for step in &self.cfg.sequence {
            engine
                .write_reg(&mut **probe, self.cfg.pmic_i2c_addr, step.reg, step.val)
                .await?;
            if step.delay_ms > 0 {
                sleep(Duration::from_millis(step.delay_ms)).await;
            }
        }

        Ok(ResetOutcome {
            plugin_id: self.id().to_string(),
            kind: self.kind,
            applied: true,
            message: format!(
                "Executed {} PMIC I2C writes on 0x{:08x} (slave 0x{:02x})",
                self.cfg.sequence.len(),
                self.cfg.i2c_base_addr,
                self.cfg.pmic_i2c_addr
            ),
        })
    }
}
