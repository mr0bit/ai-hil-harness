use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use hil_proto::{BoardProfile, ResetKind, ResetMode, ResetResult, TelemetryEvent};
use tokio::sync::{broadcast, Mutex};
use tracing::{info, warn};

use crate::registry::PluginRegistry;
use crate::traits::{ObserverPlugin, PluginContext, ProbePlugin};

pub struct ResetOrchestrator {
    registry: Arc<PluginRegistry>,
    board_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    telemetry_tx: broadcast::Sender<TelemetryEvent>,
}

impl ResetOrchestrator {
    pub fn new(registry: Arc<PluginRegistry>) -> Self {
        let (telemetry_tx, _) = broadcast::channel(256);
        Self {
            registry,
            board_locks: Mutex::new(HashMap::new()),
            telemetry_tx,
        }
    }

    pub fn subscribe_telemetry(&self) -> broadcast::Receiver<TelemetryEvent> {
        self.telemetry_tx.subscribe()
    }

    pub fn load_board_profile(path: &Path) -> Result<BoardProfile> {
        let raw = std::fs::read_to_string(path)?;
        let profile: BoardProfile = serde_yaml::from_str(&raw)?;
        Ok(profile)
    }

    async fn board_mutex(&self, board_id: &str) -> Arc<Mutex<()>> {
        let mut locks = self.board_locks.lock().await;
        locks
            .entry(board_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    pub async fn reset_target(
        &self,
        profile: &BoardProfile,
        mode: ResetMode,
        plugin_filter: Option<&str>,
    ) -> Result<ResetResult> {
        let lock = self.board_mutex(&profile.id).await;
        let _guard = lock.lock().await;
        let started = Instant::now();

        let probe: Option<Arc<Mutex<Box<dyn ProbePlugin>>>> = match &profile.probe {
            Some(binding) if binding.enabled => {
                let mut p = self.registry.create_probe(&binding.plugin, &binding.config)?;
                p.connect().await?;
                Some(Arc::new(Mutex::new(p)))
            }
            _ => None,
        };

        let mut observer: Option<Box<dyn ObserverPlugin>> = profile
            .observers
            .iter()
            .find(|o| o.enabled && o.primary)
            .or_else(|| profile.observers.iter().find(|o| o.enabled))
            .map(|binding| self.registry.create_observer(&binding.plugin, &binding.config))
            .transpose()?;

        if let Some(obs) = observer.as_mut() {
            obs.start().await?;
        }

        let steps: Vec<_> = profile
            .reset_chain
            .iter()
            .filter(|s| s.enabled)
            .filter(|s| match mode {
                ResetMode::Auto => true,
                ResetMode::Warm => s.kind == ResetKind::Warm,
                ResetMode::Cold => s.kind == ResetKind::Cold,
            })
            .filter(|s| plugin_filter.map_or(true, |id| s.plugin == id))
            .collect();

        if steps.is_empty() {
            return Err(anyhow!(
                "No enabled reset plugins matched mode={:?} filter={:?} on board '{}'",
                mode,
                plugin_filter,
                profile.id
            ));
        }

        let mut last_err: Option<anyhow::Error> = None;

        for step in steps {
            let _ = self.telemetry_tx.send(TelemetryEvent::PluginInvoked {
                board_id: profile.id.clone(),
                plugin_id: step.plugin.clone(),
                role: "reset".to_string(),
            });

            let reset_plugin = match self
                .registry
                .create_reset(&step.plugin, step.kind, &step.config)
            {
                Ok(p) => p,
                Err(e) => {
                    warn!(plugin = %step.plugin, error = %e, "Failed to instantiate reset plugin");
                    last_err = Some(e);
                    continue;
                }
            };

            let ctx = PluginContext {
                board_id: &profile.id,
                probe: probe.clone(),
            };

            match reset_plugin.execute(&ctx).await {
                Ok(outcome) => {
                    let _ = self.telemetry_tx.send(TelemetryEvent::ResetTriggered {
                        board_id: profile.id.clone(),
                        plugin_id: outcome.plugin_id.clone(),
                        kind: outcome.kind,
                        applied: outcome.applied,
                    });
                    if !outcome.applied {
                        info!(plugin = %step.plugin, reason = %outcome.message, "Reset plugin skipped; escalating");
                        continue;
                    }

                    let report = match observer.as_ref() {
                        Some(obs) => obs
                            .wait_for_boot(Duration::from_millis(step.boot_timeout_ms))
                            .await?,
                        None => hil_proto::ObserverReport {
                            plugin_id: "none".to_string(),
                            booted: true,
                            matched_line: None,
                            tail: vec![outcome.message.clone()],
                        },
                    };

                    let _ = self.telemetry_tx.send(TelemetryEvent::BootConfirmed {
                        board_id: profile.id.clone(),
                        plugin_id: report.plugin_id.clone(),
                        booted: report.booted,
                    });

                    if report.booted {
                        return Ok(ResetResult {
                            board_id: profile.id.clone(),
                            plugin_used: outcome.plugin_id,
                            kind: outcome.kind,
                            duration_ms: started.elapsed().as_millis() as u64,
                            observer: report,
                        });
                    }

                    warn!(plugin = %step.plugin, "Observer did not confirm boot; escalating");
                    last_err = Some(anyhow!(
                        "Reset '{}' applied, but observer '{}' timed out",
                        step.plugin,
                        report.plugin_id
                    ));
                }
                Err(e) => {
                    warn!(plugin = %step.plugin, error = %e, "Reset plugin failed; escalating");
                    last_err = Some(e);
                }
            }
        }

        Err(last_err.unwrap_or_else(|| anyhow!("All reset plugins failed for '{}'", profile.id)))
    }
}
