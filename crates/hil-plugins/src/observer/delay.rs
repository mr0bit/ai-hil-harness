use std::time::Duration;

use anyhow::Result;
use async_trait::async_trait;
use hil_core::ObserverPlugin;
use hil_proto::ObserverReport;
use serde::Deserialize;
use serde_json::Value;
use tokio::time::sleep;

#[derive(Debug, Deserialize)]
pub struct DelayObserverConfig {
    #[serde(default = "default_settle_ms")]
    pub settle_ms: u64,
}

fn default_settle_ms() -> u64 {
    500
}

/// Non-UART fallback observer that waits a fixed settle period.
pub struct DelayObserver {
    cfg: DelayObserverConfig,
}

impl DelayObserver {
    pub fn from_value(value: &Value) -> Result<Self> {
        let cfg: DelayObserverConfig = if value.is_null() {
            serde_json::from_str("{}")?
        } else {
            serde_json::from_value(value.clone())?
        };
        Ok(Self { cfg })
    }
}

#[async_trait]
impl ObserverPlugin for DelayObserver {
    fn id(&self) -> &str {
        "delay"
    }

    async fn start(&mut self) -> Result<()> {
        Ok(())
    }

    async fn wait_for_boot(&self, timeout: Duration) -> Result<ObserverReport> {
        let wait = Duration::from_millis(self.cfg.settle_ms).min(timeout);
        sleep(wait).await;
        Ok(ObserverReport {
            plugin_id: self.id().to_string(),
            booted: true,
            matched_line: Some(format!("Settled for {} ms", wait.as_millis())),
            tail: vec![],
        })
    }

    async fn read_recent(&self, _limit: usize, _filter: Option<&str>) -> Result<Vec<String>> {
        Ok(vec![])
    }

    async fn release(&mut self) -> Result<()> {
        Ok(())
    }

    async fn acquire(&mut self) -> Result<()> {
        Ok(())
    }
}
