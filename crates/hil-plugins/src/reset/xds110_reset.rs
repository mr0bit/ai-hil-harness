use anyhow::{anyhow, Result};
use async_trait::async_trait;
use hil_core::{PluginContext, ResetPlugin};
use hil_proto::{ResetKind, ResetOutcome};
use serde::Deserialize;
use serde_json::Value;
use tokio::process::Command;

#[derive(Debug, Deserialize)]
pub struct Xds110ResetConfig {
    #[serde(default = "default_exe_path")]
    pub exe_path: String,
    #[serde(default = "default_action")]
    pub action: String,
    #[serde(default = "default_delay_ms")]
    pub delay_ms: u64,
    #[serde(default)]
    pub serial: Option<String>,
}

fn default_exe_path() -> String {
    r"C:\ti\ccs2031\ccs\ccs_base\common\uscif\xds110\xds110reset.exe".to_string()
}
fn default_action() -> String {
    "toggle".to_string()
}
fn default_delay_ms() -> u64 {
    100
}

pub struct Xds110ResetPlugin {
    kind: ResetKind,
    cfg: Xds110ResetConfig,
}

impl Xds110ResetPlugin {
    pub fn from_value(kind: ResetKind, value: &Value) -> Result<Self> {
        let cfg: Xds110ResetConfig = if value.is_null() {
            serde_json::from_str("{}")?
        } else {
            serde_json::from_value(value.clone())?
        };
        Ok(Self { kind, cfg })
    }
}

#[async_trait]
impl ResetPlugin for Xds110ResetPlugin {
    fn id(&self) -> &str {
        "xds110_reset"
    }

    fn kind(&self) -> ResetKind {
        self.kind
    }

    async fn execute(&self, _ctx: &PluginContext<'_>) -> Result<ResetOutcome> {
        let mut cmd = Command::new(&self.cfg.exe_path);
        cmd.arg("-a")
            .arg(&self.cfg.action)
            .arg("-d")
            .arg(self.cfg.delay_ms.to_string());
        if let Some(serial) = &self.cfg.serial {
            cmd.arg("-s").arg(serial);
        }

        let output = cmd
            .output()
            .await
            .map_err(|e| anyhow!("Failed to run '{}': {}", self.cfg.exe_path, e))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow!(
                "xds110reset failed ({}): {}",
                output.status,
                stderr.trim()
            ));
        }

        Ok(ResetOutcome {
            plugin_id: self.id().to_string(),
            kind: self.kind,
            applied: true,
            message: format!(
                "xds110reset -a {} -d {} succeeded",
                self.cfg.action, self.cfg.delay_ms
            ),
        })
    }
}
