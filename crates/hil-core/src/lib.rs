pub mod i2c_engine;
pub mod orchestrator;
pub mod registry;
pub mod traits;

pub use i2c_engine::SitaraI2cEngine;
pub use orchestrator::ResetOrchestrator;
pub use registry::PluginRegistry;
pub use traits::{
    ObserverPlugin, ObserverPluginFactory, PluginContext, ProbePlugin, ProbePluginFactory,
    ResetPlugin, ResetPluginFactory,
};
