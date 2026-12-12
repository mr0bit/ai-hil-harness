use std::process::Stdio;

use anyhow::{anyhow, Result};
use async_trait::async_trait;
use hil_core::{PluginContext, ResetPlugin};
use hil_proto::{ResetKind, ResetOutcome};
use serde::Deserialize;
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

#[derive(Debug, Deserialize)]
pub struct ExecResetConfig {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub payload: Value,
}

/// External user/maintainer reset plugin speaking JSON on stdin/stdout.
pub struct ExecResetPlugin {
    kind: ResetKind,
    cfg: ExecResetConfig,
}

impl ExecResetPlugin {
    pub fn from_value(kind: ResetKind, value: &Value) -> Result<Self> {
        let cfg: ExecResetConfig = serde_json::from_value(value.clone())?;
        Ok(Self { kind, cfg })
    }
}

#[async_trait]
impl ResetPlugin for ExecResetPlugin {
    fn id(&self) -> &str {
        "exec"
    }

    fn kind(&self) -> ResetKind {
        self.kind
    }

    async fn execute(&self, ctx: &PluginContext<'_>) -> Result<ResetOutcome> {
        let mut child = Command::new(&self.cfg.command)
            .args(&self.cfg.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| anyhow!("Failed to spawn exec reset plugin '{}': {}", self.cfg.command, e))?;

        if let Some(mut stdin) = child.stdin.take() {
            let req = serde_json::json!({
                "action": "execute",
                "board_id": ctx.board_id,
                "kind": self.kind,
                "config": self.cfg.payload,
            });
            stdin.write_all(req.to_string().as_bytes()).await?;
            stdin.write_all(b"\n").await?;
        }

        let output = child.wait_with_output().await?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(anyhow!(
                "exec reset plugin '{}' failed ({}): {}",
                self.cfg.command,
                output.status,
                stderr.trim()
            ));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(ResetOutcome {
            plugin_id: self.id().to_string(),
            kind: self.kind,
            applied: true,
            message: stdout.trim().to_string(),
        })
    }
}
