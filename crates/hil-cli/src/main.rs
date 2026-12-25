mod server;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use hil_core::{PluginRegistry, ResetOrchestrator};
use hil_plugins::register_builtin_plugins;
use hil_proto::{BoardProfile, InterfaceOverrides, ResetMode};
use serde::Serialize;
use serde_json::Value;
use serialport::{SerialPortInfo, SerialPortType};

#[derive(Parser)]
#[command(name = "ai-hil", about = "Plugin-first HIL reset & diagnostic harness")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, ValueEnum)]
enum CliResetMode {
    Auto,
    Warm,
    Cold,
}

impl From<CliResetMode> for ResetMode {
    fn from(value: CliResetMode) -> Self {
        match value {
            CliResetMode::Auto => ResetMode::Auto,
            CliResetMode::Warm => ResetMode::Warm,
            CliResetMode::Cold => ResetMode::Cold,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// List registered Reset, Probe, and Observer plugins.
    Plugins,
    /// List detected host serial/COM ports.
    Ports {
        /// Output detected ports as structured JSON.
        #[arg(long)]
        json: bool,
    },
    /// Reset a target board using its YAML profile.
    Reset {
        #[arg(long, default_value = "profiles/boards/am62x_sk.yaml")]
        profile: PathBuf,
        #[arg(long, value_enum, default_value = "auto")]
        mode: CliResetMode,
        #[arg(long)]
        plugin: Option<String>,
        /// Optional JSON or YAML InterfaceOverrides file (reset_port, uarts).
        #[arg(long)]
        interfaces: Option<PathBuf>,
    },
    /// Start local HTTP control & diagnostics web console.
    Serve {
        #[arg(long, default_value = "profiles/boards/am62x_sk.yaml")]
        profile: PathBuf,
        #[arg(long, default_value = "127.0.0.1:7420")]
        bind: String,
        #[arg(long)]
        logic_url: Option<String>,
        /// Optional JSON or YAML InterfaceOverrides file (reset_port, uarts).
        #[arg(long)]
        interfaces: Option<PathBuf>,
    },
    /// Run MCP JSON-RPC server over stdio.
    Mcp {
        #[arg(long, default_value = "profiles/boards/am62x_sk.yaml")]
        profile: PathBuf,
        #[arg(long)]
        logic_url: Option<String>,
        /// Optional JSON or YAML InterfaceOverrides file (reset_port, uarts).
        #[arg(long)]
        interfaces: Option<PathBuf>,
    },
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
struct PortInfoJson {
    port_name: String,
    port_type: String,
    vid: Option<String>,
    pid: Option<String>,
    serial_number: Option<String>,
    manufacturer: Option<String>,
    product: Option<String>,
}

fn port_info_to_json(info: SerialPortInfo) -> PortInfoJson {
    match info.port_type {
        SerialPortType::UsbPort(usb) => PortInfoJson {
            port_name: info.port_name,
            port_type: "usb".to_string(),
            vid: Some(format!("0x{:04X}", usb.vid)),
            pid: Some(format!("0x{:04X}", usb.pid)),
            serial_number: usb.serial_number,
            manufacturer: usb.manufacturer,
            product: usb.product,
        },
        SerialPortType::PciPort => PortInfoJson {
            port_name: info.port_name,
            port_type: "pci".to_string(),
            vid: None,
            pid: None,
            serial_number: None,
            manufacturer: None,
            product: None,
        },
        SerialPortType::BluetoothPort => PortInfoJson {
            port_name: info.port_name,
            port_type: "bluetooth".to_string(),
            vid: None,
            pid: None,
            serial_number: None,
            manufacturer: None,
            product: None,
        },
        SerialPortType::Unknown => PortInfoJson {
            port_name: info.port_name,
            port_type: "unknown".to_string(),
            vid: None,
            pid: None,
            serial_number: None,
            manufacturer: None,
            product: None,
        },
    }
}

fn load_interface_overrides(path: &Path) -> Result<InterfaceOverrides> {
    let raw = std::fs::read_to_string(path)?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "json" => Ok(serde_json::from_str(&raw)?),
        "yaml" | "yml" => Ok(serde_yaml::from_str(&raw)?),
        _ => anyhow::bail!(
            "Unsupported interfaces file extension '.{}' (expected .json, .yaml, or .yml): {}",
            ext,
            path.display()
        ),
    }
}

fn apply_interface_overrides(board: &mut BoardProfile, overrides: &InterfaceOverrides) {
    if let Some(ref reset_port) = overrides.reset_port {
        for step in &mut board.reset_chain {
            if step.plugin == "firmata" {
                if let Some(obj) = step.config.as_object_mut() {
                    obj.insert("port".to_string(), Value::String(reset_port.clone()));
                } else {
                    step.config = serde_json::json!({ "port": reset_port });
                }
            }
        }
    }

    if let Some(ref uarts) = overrides.uarts {
        board.uarts = uarts.clone();
        if let Some(main_uart) = uarts
            .iter()
            .find(|u| u.role.as_deref().is_some_and(|r| r.eq_ignore_ascii_case("main")))
        {
            for observer in &mut board.observers {
                if observer.plugin == "uart_banner" {
                    if let Some(obj) = observer.config.as_object_mut() {
                        obj.insert("port".to_string(), Value::String(main_uart.port.clone()));
                        obj.insert("baud_rate".to_string(), Value::from(main_uart.baud_rate));
                    } else {
                        observer.config = serde_json::json!({
                            "port": main_uart.port,
                            "baud_rate": main_uart.baud_rate,
                        });
                    }
                }
            }
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();

    let cli = Cli::parse();
    let mut registry = PluginRegistry::new();
    register_builtin_plugins(&mut registry);
    let registry = Arc::new(registry);

    match cli.command {
        Commands::Plugins => {
            println!("Reset plugins:    {:?}", registry.list_resets());
            println!("Probe plugins:    {:?}", registry.list_probes());
            println!("Observer plugins: {:?}", registry.list_observers());
        }
        Commands::Ports { json } => {
            let ports = serialport::available_ports()?;
            if json {
                let structured: Vec<PortInfoJson> =
                    ports.into_iter().map(port_info_to_json).collect();
                println!("{}", serde_json::to_string_pretty(&structured)?);
            } else if ports.is_empty() {
                println!("No serial ports detected.");
            } else {
                for p in ports {
                    println!("{}  ({:?})", p.port_name, p.port_type);
                }
            }
        }
        Commands::Reset {
            profile,
            mode,
            plugin,
            interfaces,
        } => {
            let mut board = ResetOrchestrator::load_board_profile(&profile)?;
            if let Some(interfaces_path) = interfaces {
                let overrides = load_interface_overrides(&interfaces_path)?;
                apply_interface_overrides(&mut board, &overrides);
            }
            let orchestrator = ResetOrchestrator::new(registry);
            let result = orchestrator
                .reset_target(&board, mode.into(), plugin.as_deref())
                .await?;
            println!("{}", serde_json::to_string_pretty(&result)?);
        }
        Commands::Serve {
            profile,
            bind,
            logic_url,
            interfaces,
        } => {
            let mut board = ResetOrchestrator::load_board_profile(&profile)?;
            if let Some(interfaces_path) = interfaces {
                let overrides = load_interface_overrides(&interfaces_path)?;
                apply_interface_overrides(&mut board, &overrides);
            }
            server::run_server_with_profile(board, bind, registry, logic_url).await?;
        }
        Commands::Mcp {
            profile,
            logic_url,
            interfaces,
        } => {
            let mut board = ResetOrchestrator::load_board_profile(&profile)?;
            if let Some(interfaces_path) = interfaces {
                let overrides = load_interface_overrides(&interfaces_path)?;
                apply_interface_overrides(&mut board, &overrides);
            }
            hil_mcp::run_stdio_with_logic_url(board, registry, logic_url).await?;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use hil_proto::{ObserverBinding, ResetKind, ResetStepConfig, UartConfig};
    use serialport::UsbPortInfo;

    fn sample_board() -> BoardProfile {
        BoardProfile {
            id: "am62x_sk".to_string(),
            display_name: "Test AM62x-SK".to_string(),
            soc: "AM62X".to_string(),
            probe: None,
            observers: vec![
                ObserverBinding {
                    plugin: "delay".to_string(),
                    enabled: true,
                    primary: true,
                    config: serde_json::json!({ "settle_ms": 100 }),
                },
                ObserverBinding {
                    plugin: "uart_banner".to_string(),
                    enabled: false,
                    primary: false,
                    config: serde_json::json!({ "port": "COM9", "baud_rate": 115200 }),
                },
            ],
            reset_chain: vec![
                ResetStepConfig {
                    plugin: "firmata".to_string(),
                    kind: ResetKind::Warm,
                    enabled: true,
                    boot_timeout_ms: 4000,
                    config: serde_json::json!({ "port": "COM6", "pin": 2 }),
                },
                ResetStepConfig {
                    plugin: "firmata".to_string(),
                    kind: ResetKind::Cold,
                    enabled: true,
                    boot_timeout_ms: 4000,
                    config: serde_json::json!({ "port": "COM6", "pin": 3 }),
                },
                ResetStepConfig {
                    plugin: "xds110".to_string(),
                    kind: ResetKind::Warm,
                    enabled: false,
                    boot_timeout_ms: 4000,
                    config: serde_json::json!({ "port": "COM99" }),
                },
            ],
            uarts: vec![],
            logic: None,
        }
    }

    #[test]
    fn port_info_to_json_formats_usb_and_non_usb() {
        let usb_info = SerialPortInfo {
            port_name: "COM14".to_string(),
            port_type: SerialPortType::UsbPort(UsbPortInfo {
                vid: 0x0403,
                pid: 0x6011,
                serial_number: Some("FT12345".to_string()),
                manufacturer: Some("FTDI".to_string()),
                product: Some("Quad RS232-HS".to_string()),
            }),
        };
        let parsed = port_info_to_json(usb_info);
        assert_eq!(parsed.port_name, "COM14");
        assert_eq!(parsed.port_type, "usb");
        assert_eq!(parsed.vid.as_deref(), Some("0x0403"));
        assert_eq!(parsed.pid.as_deref(), Some("0x6011"));
        assert_eq!(parsed.serial_number.as_deref(), Some("FT12345"));
        assert_eq!(parsed.manufacturer.as_deref(), Some("FTDI"));
        assert_eq!(parsed.product.as_deref(), Some("Quad RS232-HS"));

        let pci_info = SerialPortInfo {
            port_name: "COM1".to_string(),
            port_type: SerialPortType::PciPort,
        };
        let parsed_pci = port_info_to_json(pci_info);
        assert_eq!(parsed_pci.port_type, "pci");
        assert_eq!(parsed_pci.vid, None);
        assert_eq!(parsed_pci.pid, None);
    }

    #[test]
    fn load_interface_overrides_supports_json_yaml_and_rejects_other_ext() {
        let tmp = std::env::temp_dir().join(format!("ai-hil-iface-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&tmp);

        let json_path = tmp.join("interfaces.json");
        std::fs::write(
            &json_path,
            r#"{
                "reset_port": "COM8",
                "uarts": [
                    { "port": "COM14", "label": "Main", "role": "main" }
                ]
            }"#,
        )
        .unwrap();
        let from_json = load_interface_overrides(&json_path).unwrap();
        assert_eq!(from_json.reset_port.as_deref(), Some("COM8"));
        assert_eq!(from_json.uarts.as_ref().unwrap()[0].baud_rate, 115_200);
        assert!(!from_json.uarts.as_ref().unwrap()[0].auto_attach);

        let yaml_path = tmp.join("interfaces.yaml");
        std::fs::write(
            &yaml_path,
            "reset_port: COM18\nuarts:\n  - port: COM20\n    label: Main\n    role: main\n    baud_rate: 921600\n    auto_attach: true\n",
        )
        .unwrap();
        let from_yaml = load_interface_overrides(&yaml_path).unwrap();
        assert_eq!(from_yaml.reset_port.as_deref(), Some("COM18"));
        assert_eq!(from_yaml.uarts.as_ref().unwrap()[0].port, "COM20");
        assert_eq!(from_yaml.uarts.as_ref().unwrap()[0].baud_rate, 921_600);
        assert!(from_yaml.uarts.as_ref().unwrap()[0].auto_attach);

        let yml_path = tmp.join("interfaces.yml");
        std::fs::write(&yml_path, "reset_port: COM22\n").unwrap();
        let from_yml = load_interface_overrides(&yml_path).unwrap();
        assert_eq!(from_yml.reset_port.as_deref(), Some("COM22"));
        assert_eq!(from_yml.uarts, None);

        let bad_path = tmp.join("interfaces.toml");
        std::fs::write(&bad_path, "reset_port = \"COM1\"\n").unwrap();
        assert!(load_interface_overrides(&bad_path).is_err());

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn apply_interface_overrides_updates_firmata_uarts_and_main_banner_observer() {
        let mut board = sample_board();
        let overrides = InterfaceOverrides {
            reset_port: Some("COM18".to_string()),
            uarts: Some(vec![
                UartConfig {
                    port: "COM21".to_string(),
                    label: "WKUP UART0".to_string(),
                    role: Some("wkup".to_string()),
                    baud_rate: 115_200,
                    auto_attach: false,
                },
                UartConfig {
                    port: "COM20".to_string(),
                    label: "Main UART0".to_string(),
                    role: Some("main".to_string()),
                    baud_rate: 921_600,
                    auto_attach: true,
                },
            ]),
        };

        apply_interface_overrides(&mut board, &overrides);

        assert_eq!(board.reset_chain[0].config["port"], "COM18");
        assert_eq!(board.reset_chain[1].config["port"], "COM18");
        // Non-firmata reset steps remain untouched.
        assert_eq!(board.reset_chain[2].config["port"], "COM99");
        // Board UARTs replaced.
        assert_eq!(board.uarts.len(), 2);
        assert_eq!(board.uarts[1].port, "COM20");
        // uart_banner observer updated to main role port and baud rate.
        assert_eq!(board.observers[1].config["port"], "COM20");
        assert_eq!(board.observers[1].config["baud_rate"], 921_600);
    }

    #[test]
    fn apply_interface_overrides_without_main_role_leaves_observer_port() {
        let mut board = sample_board();
        let overrides = InterfaceOverrides {
            reset_port: None,
            uarts: Some(vec![UartConfig {
                port: "COM30".to_string(),
                label: "Aux".to_string(),
                role: Some("m4f".to_string()),
                baud_rate: 115_200,
                auto_attach: false,
            }]),
        };

        apply_interface_overrides(&mut board, &overrides);

        assert_eq!(board.reset_chain[0].config["port"], "COM6");
        assert_eq!(board.uarts.len(), 1);
        assert_eq!(board.observers[1].config["port"], "COM9");
    }
}
