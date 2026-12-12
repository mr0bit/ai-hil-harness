use anyhow::{anyhow, Result};
use async_trait::async_trait;
use hil_core::{PluginContext, ResetPlugin};
use hil_proto::{ResetKind, ResetOutcome};
use serde::Deserialize;
use serde_json::Value;

const LOCK_KICK0_MAGIC: u32 = 0x68EF_3490;
const LOCK_KICK1_MAGIC: u32 = 0xD172_BC5A;

#[derive(Debug, Deserialize)]
pub struct TiK3WarmConfig {
    #[serde(default = "default_kick0")]
    pub lock_kick0_addr: u64,
    #[serde(default = "default_kick1")]
    pub lock_kick1_addr: u64,
    #[serde(default = "default_rst_ctrl")]
    pub rst_ctrl_addr: u64,
    #[serde(default = "default_rst_val")]
    pub rst_ctrl_val: u32,
}

fn default_kick0() -> u64 {
    0x4301_9008
}
fn default_kick1() -> u64 {
    0x4301_900C
}
fn default_rst_ctrl() -> u64 {
    0x4301_8170
}
fn default_rst_val() -> u32 {
    0x0000_0006
}

pub struct TiK3WarmResetPlugin {
    kind: ResetKind,
    cfg: TiK3WarmConfig,
}

impl TiK3WarmResetPlugin {
    pub fn from_value(kind: ResetKind, value: &Value) -> Result<Self> {
        let cfg: TiK3WarmConfig = if value.is_null() {
            serde_json::from_str("{}")?
        } else {
            serde_json::from_value(value.clone())?
        };
        Ok(Self { kind, cfg })
    }
}

#[async_trait]
impl ResetPlugin for TiK3WarmResetPlugin {
    fn id(&self) -> &str {
        "ti_k3_jtag_warm"
    }

    fn kind(&self) -> ResetKind {
        self.kind
    }

    async fn execute(&self, ctx: &PluginContext<'_>) -> Result<ResetOutcome> {
        let probe_arc = ctx
            .probe
            .as_ref()
            .ok_or_else(|| anyhow!("ti_k3_jtag_warm requires an enabled ProbePlugin"))?;
        let mut probe = probe_arc.lock().await;
        probe.halt_all_cores().await?;
        probe
            .phys_write32(self.cfg.lock_kick0_addr, LOCK_KICK0_MAGIC)
            .await?;
        probe
            .phys_write32(self.cfg.lock_kick1_addr, LOCK_KICK1_MAGIC)
            .await?;
        probe
            .phys_write32(self.cfg.rst_ctrl_addr, self.cfg.rst_ctrl_val)
            .await?;

        Ok(ResetOutcome {
            plugin_id: self.id().to_string(),
            kind: self.kind,
            applied: true,
            message: format!(
                "Triggered TI K3 warm reset via 0x{:08x} = 0x{:08x}",
                self.cfg.rst_ctrl_addr, self.cfg.rst_ctrl_val
            ),
        })
    }
}
