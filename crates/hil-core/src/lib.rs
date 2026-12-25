pub mod i2c_engine;
pub mod logic2;
pub mod logic2_grpc;
pub mod orchestrator;
pub mod registry;
pub mod traits;
pub mod usb_dfu;

pub use i2c_engine::SitaraI2cEngine;
pub use logic2::{
    DigitalChannelTrace, DigitalTransition, DigitalTriggerEdge, I2cTransaction, Logic2Backend,
    Logic2Client, Logic2McpClient, LogicCaptureMode, ResolvedLogicDefaults, resolve_logic_defaults,
    resolve_logic_mcp_url, DEFAULT_LOGIC_GRPC_URL, DEFAULT_LOGIC_MCP_URL,
};
pub use logic2_grpc::Logic2GrpcClient;
pub use orchestrator::ResetOrchestrator;
pub use registry::PluginRegistry;
pub use traits::{
    ObserverPlugin, ObserverPluginFactory, PluginContext, ProbePlugin, ProbePluginFactory,
    ResetPlugin, ResetPluginFactory,
};
