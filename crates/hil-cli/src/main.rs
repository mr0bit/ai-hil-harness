mod server;

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use hil_core::{PluginRegistry, ResetOrchestrator};
use hil_plugins::register_builtin_plugins;
use hil_proto::ResetMode;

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
    Ports,
    /// Reset a target board using its YAML profile.
    Reset {
        #[arg(long, default_value = "profiles/boards/am62x_sk.yaml")]
        profile: PathBuf,
        #[arg(long, value_enum, default_value = "auto")]
        mode: CliResetMode,
        #[arg(long)]
        plugin: Option<String>,
    },
    /// Start local HTTP control & diagnostics web console.
    Serve {
        #[arg(long, default_value = "profiles/boards/am62x_sk.yaml")]
        profile: PathBuf,
        #[arg(long, default_value = "127.0.0.1:7420")]
        bind: String,
        #[arg(long)]
        logic_url: Option<String>,
    },
    /// Run MCP JSON-RPC server over stdio.
    Mcp {
        #[arg(long, default_value = "profiles/boards/am62x_sk.yaml")]
        profile: PathBuf,
        #[arg(long)]
        logic_url: Option<String>,
    },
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
        Commands::Ports => {
            let ports = serialport::available_ports()?;
            if ports.is_empty() {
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
        } => {
            let board = ResetOrchestrator::load_board_profile(&profile)?;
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
        } => {
            server::run_server_with_logic_url(profile, bind, registry, logic_url).await?;
        }
        Commands::Mcp { profile, logic_url } => {
            let board = ResetOrchestrator::load_board_profile(&profile)?;
            hil_mcp::run_stdio_with_logic_url(board, registry, logic_url).await?;
        }
    }

    Ok(())
}
