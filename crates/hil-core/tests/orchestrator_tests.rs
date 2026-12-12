use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, Result};
use async_trait::async_trait;
use hil_core::{
    ObserverPlugin, PluginContext, PluginRegistry, ProbePlugin, ResetOrchestrator, ResetPlugin,
    SitaraI2cEngine,
};
use hil_proto::{ObserverReport, ResetKind, ResetMode, ResetOutcome};

struct MockProbe {
    writes: Arc<Mutex<Vec<(u64, u32)>>>,
}

#[async_trait]
impl ProbePlugin for MockProbe {
    fn id(&self) -> &str {
        "mock_probe"
    }
    async fn connect(&mut self) -> Result<()> {
        Ok(())
    }
    async fn halt_all_cores(&mut self) -> Result<()> {
        Ok(())
    }
    async fn phys_read32(&mut self, _phys_addr: u64) -> Result<u32> {
        Ok(1 << 2) // ARDY
    }
    async fn phys_write32(&mut self, phys_addr: u64, val: u32) -> Result<()> {
        self.writes.lock().unwrap().push((phys_addr, val));
        Ok(())
    }
    async fn assert_pin_reset(&mut self, _hold_ms: u64) -> Result<()> {
        Ok(())
    }
    async fn release(&mut self) -> Result<()> {
        Ok(())
    }
}

struct FailingWarmReset;
#[async_trait]
impl ResetPlugin for FailingWarmReset {
    fn id(&self) -> &str {
        "fail_warm"
    }
    fn kind(&self) -> ResetKind {
        ResetKind::Warm
    }
    async fn execute(&self, _ctx: &PluginContext<'_>) -> Result<ResetOutcome> {
        Err(anyhow!("JTAG wedged"))
    }
}

struct MockColdReset {
    called: Arc<AtomicBool>,
}
#[async_trait]
impl ResetPlugin for MockColdReset {
    fn id(&self) -> &str {
        "mock_cold"
    }
    fn kind(&self) -> ResetKind {
        ResetKind::Cold
    }
    async fn execute(&self, _ctx: &PluginContext<'_>) -> Result<ResetOutcome> {
        self.called.store(true, Ordering::SeqCst);
        Ok(ResetOutcome {
            plugin_id: "mock_cold".to_string(),
            kind: ResetKind::Cold,
            applied: true,
            message: "cold pulse ok".to_string(),
        })
    }
}

struct MockObserver;
#[async_trait]
impl ObserverPlugin for MockObserver {
    fn id(&self) -> &str {
        "mock_obs"
    }
    async fn start(&mut self) -> Result<()> {
        Ok(())
    }
    async fn wait_for_boot(&self, _timeout: Duration) -> Result<ObserverReport> {
        Ok(ObserverReport {
            plugin_id: "mock_obs".to_string(),
            booted: true,
            matched_line: Some("SBL Booting".to_string()),
            tail: vec!["SBL Booting".to_string()],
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

#[tokio::test]
async fn auto_escalation_falls_back_from_warm_to_cold() {
    let cold_called = Arc::new(AtomicBool::new(false));
    let cold_called_clone = cold_called.clone();

    let mut reg = PluginRegistry::new();
    reg.register_reset("fail_warm", Arc::new(|_, _| Ok(Box::new(FailingWarmReset))));
    reg.register_reset(
        "mock_cold",
        Arc::new(move |_, _| {
            Ok(Box::new(MockColdReset {
                called: cold_called_clone.clone(),
            }))
        }),
    );
    reg.register_observer("mock_obs", Arc::new(|_| Ok(Box::new(MockObserver))));

    let yaml = r#"
id: "test_board"
display_name: "Test"
soc: "AM62X"
observers:
  - plugin: "mock_obs"
    enabled: true
    primary: true
reset_chain:
  - plugin: "fail_warm"
    kind: "warm"
    enabled: true
  - plugin: "mock_cold"
    kind: "cold"
    enabled: true
"#;
    let profile: hil_proto::BoardProfile = serde_yaml::from_str(yaml).unwrap();
    let orch = ResetOrchestrator::new(Arc::new(reg));
    let res = orch.reset_target(&profile, ResetMode::Auto, None).await.unwrap();

    assert!(cold_called.load(Ordering::SeqCst));
    assert_eq!(res.plugin_used, "mock_cold");
    assert_eq!(res.kind, ResetKind::Cold);
    assert!(res.observer.booted);
}

#[tokio::test]
async fn sitara_i2c_engine_writes_expected_mmr_sequence() {
    let writes = Arc::new(Mutex::new(Vec::new()));
    let mut probe = MockProbe {
        writes: writes.clone(),
    };
    let engine = SitaraI2cEngine::new(0x2B20_0000, 96_000_000, 100);
    engine.init(&mut probe).await.unwrap();
    engine.write_reg(&mut probe, 0x30, 0x10, 0x01).await.unwrap();

    let recorded = writes.lock().unwrap();
    assert!(recorded.contains(&(0x2B20_00AC, 0x30))); // I2C_SA
    assert!(recorded.contains(&(0x2B20_00A4, 0x8603))); // I2C_CON MST|TRX|STT|STP
}

#[test]
fn loads_am62x_sk_profile_yaml() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../profiles/boards/am62x_sk.yaml");
    let profile = ResetOrchestrator::load_board_profile(&path).unwrap();
    assert_eq!(profile.id, "am62x_sk");
    assert_eq!(profile.reset_chain.len(), 2);
}
