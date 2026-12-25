# Technical Requirements Document (TRD): ai-hil-harness

**Status:** Draft v1.2  
**Repository:** `https://github.com/mr0bit/ai-hil-harness.git`  
**Reference Deployment:** TI Sitara AM62x (`am62x-sk`, TI MCU+ SDK `12.01.00.31`)  
**Host Stack:** Rust 2021 (`tokio`, `clap`, `Ratatui`, `Tauri v2`, `Leptos` WASM, `rust-mcp-sdk`)

---

## 1. Architectural Scope & "Everything is a Plugin" Rule

`ai-hil-harness` is strictly focused on **Warm Reset**, **Cold Reset**, **Pluggable Boot/Liveness Observation**, and **Hardware Diagnostics** in Phase 1. Flashing methods, protocols, and user SBL customizations are **out of scope** for Phase 1.

Every hardware capability is modeled as a plugin behind an async trait and registered by `plugin_id` in `PluginRegistry`:
1. **`ResetPlugin`** — Executes a specific **Warm** or **Cold** reset strategy (e.g., `ti_k3_jtag_warm`, `ti_sitara_pmic_i2c`, `serial_arduino`, `usb_hid_relay`, `gpio_reset`, or external user plugin).
2. **`ProbePlugin`** — Provides low-level debug/bus transport (`halt_all_cores`, `phys_read32`, `phys_write32`, `assert_pin_reset`) for backends like `openocd`, `dslite`, `probe_rs`, `jlink`, `trace32`.
3. **`ObserverPlugin`** — Verifies boot success or target liveness after a reset without assuming UART (`uart_banner`, `usb_enum`, `jtag_register`, `network_ping`, `gpio_pin`, `delay_only`, or external user plugin).

```mermaid
flowchart TB
    subgraph L1["Layer 1: Presentation & Agent Interfaces"]
        TUI["hil-tui<br/>clap + Ratatui + AI Setup Client"]
        GUI["hil-gui-wasm<br/>Tauri v2 + Leptos (wasm32)"]
        MCP["hil-mcp<br/>rust-mcp-sdk (stdio + Streamable HTTP)"]
    end

    subgraph L2["Layer 2: Plugin-First Core Engine (Native Rust / tokio)"]
        ORCH["Reset Escalation Orchestrator<br/>Ordered Warm/Cold Chain + Per-Board Mutex"]
        REG["Profile & Plugin Registry<br/>serde YAML + Built-in & External Plugins"]
        BCAST["Telemetry Broadcast Bus<br/>tokio::sync::broadcast"]
    end

    subgraph L3["Layer 3: Pluggable Capabilities"]
        RP["ResetPlugin<br/>(ti_k3_jtag_warm / ti_sitara_pmic_i2c / serial_arduino / usb_hid / custom)"]
        PP["ProbePlugin<br/>(openocd / dslite / probe_rs / jlink / trace32 / custom)"]
        OP["ObserverPlugin<br/>(uart_banner / usb_enum / jtag_register / ping / gpio / custom)"]
    end

    subgraph L4["Layer 4: Reference Deployment — AM62x (am62x-sk / Custom PCB)"]
        PROBE["XDS110 / JTAG Probe"]
        SOC["AM62x SoC + WKUP_CTRL_MMR0 + WKUP_I2C0 -> TPS65219"]
        ARD["Arduino Due (COM6) / Relay"]
    end

    TUI & GUI & MCP --> ORCH
    ORCH --> REG & BCAST
    ORCH --> RP & OP
    RP --> PP & ARD
    PP --> PROBE --> SOC
    ARD -. "MCU_PORz / Power Cut" .-> SOC
    OP -. "Liveness Check" .-> SOC
```

---

## 2. Cargo Workspace Structure

```text
ai-hil-harness/
├── Cargo.toml                  # Workspace root
├── docs/
│   └── product/
│       ├── PRD.md
│       └── TRD.md
├── crates/
│   ├── hil-proto/              # #![no_std]-compatible shared types (Native + WASM)
│   │   └── src/lib.rs          # BoardProfile, PluginConfig, ResetKind, TelemetryEvent
│   ├── hil-core/               # Core orchestrator, plugin traits, registry & telemetry bus
│   │   ├── traits.rs           # ResetPlugin, ProbePlugin, ObserverPlugin, ResourceLock
│   │   ├── registry.rs         # Built-in + external (stdio/CLI/FFI) plugin loader
│   │   ├── orchestrator.rs     # Escalation loop + per-board tokio::sync::Mutex
│   │   └── i2c_engine.rs       # Shared TI Sitara AXI-AP I2C helper for TI plugins
│   ├── hil-plugins/            # Built-in plugin implementations
│   │   ├── reset/
│   │   │   ├── ti_k3_warm.rs   # Partition 6 unlock + SW_MAIN_WARMRST
│   │   │   ├── ti_pmic_cold.rs # AXI-AP I2C PMIC cold reset
│   │   │   ├── serial_arduino.rs # COMx RESET / ON / OFF / CYCLE
│   │   │   └── usb_hid.rs      # USB HID relay power cut
│   │   ├── probe/
│   │   │   ├── openocd.rs      # Persistent TCP Tcl RPC (XDS110, XDS200)
│   │   │   ├── dslite.rs       # TI CCS DSLite adapter
│   │   │   ├── probe_rs.rs     # Native CMSIS-DAP / J-Link / FTDI
│   │   │   ├── jlink.rs        # Segger J-Link SDK FFI
│   │   │   └── trace32.rs      # Lauterbach RCL TCP client
│   │   └── observer/
│   │       ├── uart_banner.rs  # tokio-serial ring buffer + regex banner check
│   │       ├── usb_enum.rs     # USB VID/PID enumeration check
│   │       ├── jtag_reg.rs     # JTAG PC / register liveness check
│   │       ├── net_ping.rs     # ICMP / TCP port check
│   │       └── delay.rs        # Blind settle-time fallback
│   ├── hil-mcp/                # MCP tool & resource server (rust-mcp-sdk)
│   ├── hil-tui/                # Guided setup wizard (Ratatui + AI diagnostic client)
│   └── hil-gui-wasm/           # Frontend compiled to wasm32-unknown-unknown (Leptos)
│       ├── twin_canvas.rs      # 2D orthographic SVG/Canvas PCB + animated signal pulses
│       └── telemetry_store.rs  # Reactive Leptos signals bound to Tauri/WS events
├── src-tauri/                  # Native Tauri v2 desktop wrapper + single-binary `ai-hil` CLI
└── profiles/
    ├── boards/                 # am62x_sk.yaml, custom_am62a_revb.yaml
    └── probes/                 # xds110_default.yaml, jlink_lab.yaml
```

---

## 3. Core Plugin Traits (`hil-core/traits.rs`)

```rust
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ResetKind {
    Warm,
    Cold,
}

#[async_trait]
pub trait ResetPlugin: Send + Sync {
    fn id(&self) -> &str;
    fn kind(&self) -> ResetKind;
    async fn execute(&self, ctx: &PluginContext<'_>) -> Result<ResetOutcome>;
}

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

#[async_trait]
pub trait ObserverPlugin: Send + Sync {
    fn id(&self) -> &str;
    async fn start(&mut self) -> Result<()>;
    async fn wait_for_boot(&self, timeout: Duration) -> Result<ObserverReport>;
    async fn read_recent(&self, limit: usize, filter: Option<&str>) -> Result<Vec<String>>;
    async fn release(&mut self) -> Result<()>;   // Yield COM/USB/probe resource to external tools
    async fn acquire(&mut self) -> Result<()>;   // Re-attach after external tool finishes
}
```

### External / Custom Plugin Extension
To let users or maintainers add custom reset, probe, or observer plugins without recompiling `ai-hil`, `PluginRegistry` also supports **external command plugins** (`type: "exec"` in YAML) that communicate over JSON-lines on `stdin`/`stdout` (invoked with `execute`, `wait_for_boot`, `release`, `acquire`).

---

## 4. AM62x Reference Deployment: Warm & Cold Reset

### 4.1 AM62x Reset & Control Registers (Verified Against SDK `12.01.00.31`)

From `SDKRA_am62x/source/drivers/hw_include/am62x/cslr_soc_baseaddress.h`, `cslr_wkup_ctrl_mmr.h`, `cslr_mcu_ctrl_mmr.h`, and `source/drivers/soc/am62x/soc.c`:

| Register / Block | Physical Address | Reset Role & Silicon Constraints |
| :--- | :--- | :--- |
| `WKUP_CTRL_MMR0_CFG0_BASE` | `0x43000000` | Wakeup CTRL MMR base |
| `WKUP_CTRL_MMR_CFG0_RST_CTRL` | `0x43018170` | `SW_MAIN_WARMRST` (`[3:0] = 0x6`), `SW_MAIN_POR` (`[7:4] = 0x6`) |
| `WKUP_CTRL_MMR_CFG0_RST_SRC` | `0x43018178` | Reset cause status register |
| `WKUP_CTRL_MMR_CFG0_LOCK6_KICK0/1` | `0x43019008` / `0x4301900C` | Partition 6 unlock keys (`0x68EF3490`, `0xD172BC5A`) — **must be unlocked before writing `RST_CTRL`** |
| `MCU_CTRL_MMR0_CFG0_BASE` | `0x04500000` | MCU CTRL MMR base |
| `MCU_CTRL_MMR_CFG0_RST_CTRL` | `0x04518170` | `SW_MCU_WARMRST` (`[3:0] = 0x6`) — resets MCU domain only; do not use alone for full SoC RBL re-entry |
| `MCU_CTRL_MMR_CFG0_LOCK6_KICK0/1` | `0x04519008` / `0x0451900C` | MCU Partition 6 unlock keys (`0x68EF3490`, `0xD172BC5A`) |
| `WKUP_I2C0_CFG_BASE` | `0x2B200000` | Primary PMIC I2C controller on AM62x-SK (`TPS65219`) |
| `MCU_I2C0_CFG_BASE` | `0x04900000` | Alternative MCU-domain I2C controller |

### 4.2 Escalation Flow Across Configured Plugins

```mermaid
sequenceDiagram
    autonumber
    participant Caller as CLI / Agent (MCP)
    participant Orch as Reset Orchestrator
    participant Reset as ResetPlugin Chain (Warm -> Cold)
    participant Obs as ObserverPlugin (UART / USB / JTAG / Ping)

    Caller->>Orch: reset_target(board_id, mode="auto")
    Note over Orch: Acquire per-board tokio::sync::Mutex

    loop For each enabled ResetPlugin matching mode
        Orch->>Reset: execute(ctx)
        Reset-->>Orch: ResetOutcome (ok / unavailable / error)
        alt ResetPlugin succeeded
            Orch->>Obs: wait_for_boot(timeout)
            Obs-->>Orch: ObserverReport (booted / timeout)
            Note over Orch: Break on confirmed boot; otherwise escalate to next ResetPlugin
        end
    end

    Orch-->>Caller: { status, plugin_used, reset_kind, duration_ms, observer_tail }
```

### 4.3 Declarative Board Profile (`profiles/boards/am62x_sk.yaml`)

```yaml
# profiles/boards/am62x_sk.yaml
id: "am62x_sk"
display_name: "TI AM62x-SK EVM"
soc: "AM62X"

probe:
  plugin: "openocd"
  enabled: false                  # Set true when external XDS110/JTAG is attached
  config:
    interface_cfg: "interface/xds110.cfg"
    target_cfg: "target/ti_k3.cfg"

observers:
  - plugin: "uart_banner"
    primary: true
    config:
      port: "COM9"                # FT4232H Channel A (Main UART0)
      baud_rate: 115200
      boot_banner_regex: "(SBL|SYSFW|U-Boot|Booting)"
      timeout_ms: 3000

reset_chain:
  - plugin: "ti_k3_jtag_warm"
    kind: "warm"
    enabled: false                # Requires probe.enabled: true
    config:
      lock_kick0_addr: 0x43019008
      lock_kick1_addr: 0x4301900C
      rst_ctrl_addr: 0x43018170
      rst_ctrl_val: 0x00000006

  - plugin: "ti_sitara_pmic_i2c"
    kind: "cold"
    enabled: false                # Requires probe.enabled: true
    config:
      i2c_base_addr: 0x2B200000   # WKUP_I2C0
      i2c_func_clk_hz: 96000000
      i2c_bus_khz: 100
      pmic_i2c_addr: 0x30         # TPS65219
      sequence: []

  - plugin: "serial_arduino"
    kind: "cold"
    enabled: true                 # Active on current bench (Arduino Due on COM6)
    config:
      port: "COM6"
      baud_rate: 115200
      mode: "open_drain_reset"    # open_drain_reset | relay_cycle
      pulse_ms: 100
      off_duration_ms: 4000
```

---

## 5. MCP Server & Digital Twin GUI Contracts

### 5.1 MCP Interface (`hil-mcp`) & Unified Activity Log
- **Transports:** `stdio` (single-agent launch) and a single `POST /mcp` JSON-RPC (`streamable-http`) endpoint via `ai-hil serve` (default `127.0.0.1:17420`, or `--bind 0.0.0.0:7420` for LAN access from phones/tablets) so external scripts and multiple agents share per-board hardware locks.
- **Unified Activity Observability:** `crates/hil-cli/src/server.rs` records `/mcp` (`source: "mcp-http"`), `/api/tool` and `/api/uart/force-kill` (`source: "gui"`), and `/api/uart/attach`, `/api/uart/yield`, `/api/uart/tx`, `/api/uart/clear` (`source: "uart"`) into `tool_logs`. Studio surfaces (`ActivityDrawer.jsx`, `TimelineWorkspace.jsx`) render these with `MCP`, `GUI`, and `UART` badges and filter pills.
- **Tools & Resources:**
  - `reset_target(board_id, mode="auto", plugin_id=None)` -> `{ status, plugin_used, reset_kind, duration_ms, observer_tail }` (`mode`: `auto | warm | cold`)
  - `get_observer_status(board_id)` -> Current boot/liveness state from the active `ObserverPlugin`
  - `read_observer_log(board_id, lines=100, filter_regex=None)` -> Non-destructive slice from the observer ring buffer
  - `release_resource(board_id, resource="all")` / `acquire_resource(board_id, resource="all")` -> Temporarily yields exclusive hardware resources (COM port, probe) to external user tools
  - `diagnose_setup(board_id)` -> USB/COM enumeration, plugin health checks, and AI-ready diagnostic report
  - `hil://boards/{board_id}/status` -> Live JSON telemetry (`active_probe`, `active_observer`, `last_reset_plugin`, `last_reset_kind`, `boot_stage`)

### 5.2 Embedded Responsive Studio UI (`studio-ui/`)
- Production React 18 + Tailwind v4 frontend built into `studio-ui/dist/` and embedded into `ai-hil.exe` via `include_str!`.
- Uses `useViewportMode.js` to select desktop (`>=1024px`, recursive split tree + floating windows), tablet (`768px–1023px`, `TabletShell.jsx` 2-pane split with `18px` touch separators), or mobile (`<768px`, `MobileShell.jsx` + `BenchMobileView.jsx` safe-area shell with 5-slot bottom tab bar and touch ergonomics). `dockTree` `localStorage` persistence writes are gated strictly to `desktop` mode.
- Polls `/api/status` (`200 ms` active / `800 ms` idle) and streams UART TX/RX over `/ws/uart`, allowing LAN observation via `ai-hil serve --bind 0.0.0.0:7420`.
