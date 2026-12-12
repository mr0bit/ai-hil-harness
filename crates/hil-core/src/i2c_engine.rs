use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use tokio::time::sleep;

use crate::traits::ProbePlugin;

const I2C_SYSC_OFFSET: u64 = 0x10;
const I2C_IRQSTATUS_OFFSET: u64 = 0x28;
const I2C_CNT_OFFSET: u64 = 0x98;
const I2C_DATA_OFFSET: u64 = 0x9C;
const I2C_CON_OFFSET: u64 = 0xA4;
const I2C_SA_OFFSET: u64 = 0xAC;
const I2C_PSC_OFFSET: u64 = 0xB0;
const I2C_SCLL_OFFSET: u64 = 0xB4;
const I2C_SCLH_OFFSET: u64 = 0xB8;

const IRQ_NACK: u32 = 1 << 1;
const IRQ_ARDY: u32 = 1 << 2;

/// Parameterized TI Sitara I2C controller over physical AXI-AP writes.
pub struct SitaraI2cEngine {
    pub base_addr: u64,
    pub func_clk_hz: u32,
    pub bus_khz: u32,
}

impl SitaraI2cEngine {
    pub fn new(base_addr: u64, func_clk_hz: u32, bus_khz: u32) -> Self {
        Self {
            base_addr,
            func_clk_hz,
            bus_khz,
        }
    }

    /// Computes (psc, scll, sclh) for standard 100 kHz / 400 kHz Sitara I2C timing.
    pub fn compute_prescalers(&self) -> (u32, u32, u32) {
        let internal_clk_hz = 12_000_000u32;
        let psc = (self.func_clk_hz / internal_clk_hz).saturating_sub(1);
        let period_ticks = (internal_clk_hz / (self.bus_khz.max(1) * 1000)).max(12);
        let scll = (period_ticks / 2).saturating_sub(7);
        let sclh = (period_ticks - (period_ticks / 2)).saturating_sub(5);
        (psc, scll, sclh)
    }

    pub async fn init(&self, probe: &mut dyn ProbePlugin) -> Result<()> {
        let (psc, scll, sclh) = self.compute_prescalers();
        probe.phys_write32(self.base_addr + I2C_SYSC_OFFSET, 0x02).await?;
        sleep(Duration::from_millis(2)).await;
        probe.phys_write32(self.base_addr + I2C_CON_OFFSET, 0x0000).await?;
        probe.phys_write32(self.base_addr + I2C_PSC_OFFSET, psc).await?;
        probe.phys_write32(self.base_addr + I2C_SCLL_OFFSET, scll).await?;
        probe.phys_write32(self.base_addr + I2C_SCLH_OFFSET, sclh).await?;
        probe.phys_write32(self.base_addr + I2C_CON_OFFSET, 0x8000).await?;
        Ok(())
    }

    pub async fn write_reg(&self, probe: &mut dyn ProbePlugin, slave_addr: u8, reg: u8, val: u8) -> Result<()> {
        probe
            .phys_write32(self.base_addr + I2C_IRQSTATUS_OFFSET, 0xFFFF)
            .await?;
        probe
            .phys_write32(self.base_addr + I2C_SA_OFFSET, slave_addr as u32)
            .await?;
        probe
            .phys_write32(self.base_addr + I2C_CNT_OFFSET, 2)
            .await?;
        probe
            .phys_write32(self.base_addr + I2C_DATA_OFFSET, reg as u32)
            .await?;
        probe
            .phys_write32(self.base_addr + I2C_DATA_OFFSET, val as u32)
            .await?;
        probe
            .phys_write32(self.base_addr + I2C_CON_OFFSET, 0x8603)
            .await?;

        let deadline = Instant::now() + Duration::from_millis(250);
        while Instant::now() < deadline {
            let status = probe.phys_read32(self.base_addr + I2C_IRQSTATUS_OFFSET).await?;
            if status & IRQ_NACK != 0 {
                return Err(anyhow!(
                    "TI I2C NACK from slave 0x{:02x} writing reg 0x{:02x}",
                    slave_addr,
                    reg
                ));
            }
            if status & IRQ_ARDY != 0 {
                return Ok(());
            }
            sleep(Duration::from_millis(2)).await;
        }

        Err(anyhow!(
            "TI I2C timeout waiting for ARDY on slave 0x{:02x} reg 0x{:02x}",
            slave_addr,
            reg
        ))
    }
}
