pub mod observer;
pub mod probe;
pub mod reset;

use std::sync::Arc;

use hil_core::PluginRegistry;

use crate::observer::{delay::DelayObserver, uart_banner::UartBannerObserver};
use crate::probe::openocd::OpenOcdProbePlugin;
use crate::reset::{
    exec::ExecResetPlugin, firmata::FirmataResetPlugin, serial_arduino::SerialArduinoResetPlugin,
    ti_k3_warm::TiK3WarmResetPlugin, ti_pmic_cold::TiPmicColdResetPlugin,
    xds110_reset::Xds110ResetPlugin,
};

/// Registers all built-in Reset, Probe, and Observer plugins.
pub fn register_builtin_plugins(registry: &mut PluginRegistry) {
    registry.register_reset(
        "ti_k3_jtag_warm",
        Arc::new(|kind, cfg| Ok(Box::new(TiK3WarmResetPlugin::from_value(kind, cfg)?))),
    );
    registry.register_reset(
        "ti_sitara_pmic_i2c",
        Arc::new(|kind, cfg| Ok(Box::new(TiPmicColdResetPlugin::from_value(kind, cfg)?))),
    );
    registry.register_reset(
        "firmata",
        Arc::new(|kind, cfg| Ok(Box::new(FirmataResetPlugin::from_value(kind, cfg)?))),
    );
    registry.register_reset(
        "serial_arduino",
        Arc::new(|kind, cfg| Ok(Box::new(SerialArduinoResetPlugin::from_value(kind, cfg)?))),
    );
    registry.register_reset(
        "xds110_reset",
        Arc::new(|kind, cfg| Ok(Box::new(Xds110ResetPlugin::from_value(kind, cfg)?))),
    );
    registry.register_reset(
        "exec",
        Arc::new(|kind, cfg| Ok(Box::new(ExecResetPlugin::from_value(kind, cfg)?))),
    );

    registry.register_probe(
        "openocd",
        Arc::new(|cfg| Ok(Box::new(OpenOcdProbePlugin::from_value(cfg)?))),
    );

    registry.register_observer(
        "uart_banner",
        Arc::new(|cfg| Ok(Box::new(UartBannerObserver::from_value(cfg)?))),
    );
    registry.register_observer(
        "delay",
        Arc::new(|cfg| Ok(Box::new(DelayObserver::from_value(cfg)?))),
    );
}
