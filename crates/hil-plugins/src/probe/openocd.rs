use anyhow::{anyhow, Result};
use async_trait::async_trait;
use hil_core::ProbePlugin;
use serde::Deserialize;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

#[derive(Debug, Deserialize)]
pub struct OpenOcdConfig {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub tcl_port: u16,
    #[serde(default)]
    pub halt_cmd: Option<String>,
    #[serde(default = "default_mem_ap")]
    pub mem_ap_num: u32,
}

fn default_host() -> String {
    "127.0.0.1".to_string()
}
fn default_port() -> u16 {
    6666
}
fn default_mem_ap() -> u32 {
    0
}

pub struct OpenOcdProbePlugin {
    cfg: OpenOcdConfig,
    stream: Option<TcpStream>,
}

impl OpenOcdProbePlugin {
    pub fn from_value(value: &Value) -> Result<Self> {
        let cfg: OpenOcdConfig = if value.is_null() {
            serde_json::from_str("{}")?
        } else {
            serde_json::from_value(value.clone())?
        };
        Ok(Self { cfg, stream: None })
    }

    async fn tcl_eval(&mut self, cmd: &str) -> Result<String> {
        let stream = self
            .stream
            .as_mut()
            .ok_or_else(|| anyhow!("OpenOCD probe is not connected"))?;
        let mut payload = cmd.as_bytes().to_vec();
        payload.push(0x1A);
        stream.write_all(&payload).await?;

        let mut reader = BufReader::new(stream);
        let mut buf = Vec::new();
        reader.read_until(0x1A, &mut buf).await?;
        if buf.last() == Some(&0x1A) {
            buf.pop();
        }
        Ok(String::from_utf8_lossy(&buf).trim().to_string())
    }
}

#[async_trait]
impl ProbePlugin for OpenOcdProbePlugin {
    fn id(&self) -> &str {
        "openocd"
    }

    async fn connect(&mut self) -> Result<()> {
        let addr = format!("{}:{}", self.cfg.host, self.cfg.tcl_port);
        let stream = TcpStream::connect(&addr)
            .await
            .map_err(|e| anyhow!("Failed to connect to OpenOCD Tcl RPC at {}: {}", addr, e))?;
        self.stream = Some(stream);
        Ok(())
    }

    async fn halt_all_cores(&mut self) -> Result<()> {
        let cmd = self
            .cfg
            .halt_cmd
            .clone()
            .unwrap_or_else(|| "halt".to_string());
        let _ = self.tcl_eval(&cmd).await?;
        Ok(())
    }

    async fn phys_read32(&mut self, phys_addr: u64) -> Result<u32> {
        let cmd = format!("capture \"mdw phys 0x{:08x}\"", phys_addr);
        let out = self.tcl_eval(&cmd).await?;
        let hex_val = out
            .split(':')
            .nth(1)
            .and_then(|s| s.split_whitespace().next())
            .ok_or_else(|| anyhow!("Unexpected OpenOCD mdw output: '{}'", out))?;
        let val = u32::from_str_radix(hex_val.trim_start_matches("0x"), 16)?;
        Ok(val)
    }

    async fn phys_write32(&mut self, phys_addr: u64, val: u32) -> Result<()> {
        let cmd = format!("mww phys 0x{:08x} 0x{:08x}", phys_addr, val);
        let _ = self.tcl_eval(&cmd).await?;
        Ok(())
    }

    async fn assert_pin_reset(&mut self, hold_ms: u64) -> Result<()> {
        let _ = self.tcl_eval("reset halt").await?;
        tokio::time::sleep(std::time::Duration::from_millis(hold_ms)).await;
        Ok(())
    }

    async fn release(&mut self) -> Result<()> {
        self.stream = None;
        Ok(())
    }
}
