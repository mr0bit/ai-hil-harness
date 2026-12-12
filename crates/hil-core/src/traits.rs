use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use async_trait::async_trait;
use hil_proto::{ObserverReport, ResetKind, ResetOutcome};
use serde_json::Value;
use tokio::sync::Mutex;

/// Low-level debug probe / memory-bus transport plugin.
#[async_trait]
pub trait ProbePlugin: Send + Sync {
    fn id(&self) -> &str;
    async fn connect(&mut self) -> Result<()>;
    async fn halt_all_cores(&mut self) -> Result<()>;
    async fn phys_read32(&mut self, phys_addr: u64) -> Result<u32>;
    async fn phys_write32(&mut self, phys_addr: u64, val: u32) -> Result<()>;
    async fn assert_pin_reset(&mut self, hold_ms: u64) -> Result<()>;
    async fn release(&mut self) -> Result<()>;
}

/// Boot / liveness verification plugin (UART, USB, JTAG, Ping, Delay, etc.).
#[async_trait]
pub trait ObserverPlugin: Send + Sync {
    fn id(&self) -> &str;
    async fn start(&mut self) -> Result<()>;
    async fn wait_for_boot(&self, timeout: Duration) -> Result<ObserverReport>;
    async fn read_recent(&self, limit: usize, filter: Option<&str>) -> Result<Vec<String>>;
    async fn release(&mut self) -> Result<()>;
    async fn acquire(&mut self) -> Result<()>;
}

/// Shared execution context passed to a ResetPlugin.
pub struct PluginContext<'a> {
    pub board_id: &'a str,
    pub probe: Option<Arc<Mutex<Box<dyn ProbePlugin>>>>,
}

/// Warm or Cold reset strategy plugin.
#[async_trait]
pub trait ResetPlugin: Send + Sync {
    fn id(&self) -> &str;
    fn kind(&self) -> ResetKind;
    async fn execute(&self, ctx: &PluginContext<'_>) -> Result<ResetOutcome>;
}

pub type ResetPluginFactory = Arc<dyn Fn(ResetKind, &Value) -> Result<Box<dyn ResetPlugin>> + Send + Sync>;
pub type ProbePluginFactory = Arc<dyn Fn(&Value) -> Result<Box<dyn ProbePlugin>> + Send + Sync>;
pub type ObserverPluginFactory = Arc<dyn Fn(&Value) -> Result<Box<dyn ObserverPlugin>> + Send + Sync>;
