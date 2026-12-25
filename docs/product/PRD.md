# Product Requirements Document (PRD): ai-hil-harness

**Status:** Draft v1.2  
**Repository:** `https://github.com/mr0bit/ai-hil-harness.git`  
**Reference Deployment:** TI Sitara AM62x (`am62x-sk`, EVM & Custom PCBs)  
**Host Stack:** Single Native Rust Binary (`ai-hil`) + Rust/WASM Frontend (Tauri v2 + Leptos) + MCP Server

---

## 1. TL;DR & Problem Statement

- **Problem:** Testing and recovering remote embedded boards (such as TI AM62x/AM62A EVMs and custom PCBs) typically requires manual DIP-switch flips, physical reset button presses, or manual power-cycling when firmware hangs or needs to enter a clean boot state.
- **Core Rule — "Everything is a Plugin":** Every hardware interaction in `ai-hil-harness`—**warm reset**, **cold reset**, **debug probe/transport**, and **boot-liveness observation**—is a pluggable implementation. Users and maintainers can add support for a new board, debugger, reset controller, or boot-success check by implementing or configuring a plugin, without modifying the core orchestrator.
- **Scope Boundary:**
  1. **Phase 1 Focus — Warm & Cold Reset + Plugin Architecture:** `ai-hil-harness` owns deterministic **Warm Reset** and **Cold Reset** escalation, pluggable boot/liveness observation, and hardware/setup diagnostics.
  2. **Flashing-Agnostic:** `ai-hil-harness` is agnostic to the flashing method and protocol. Boot-manager / SBL flashing-window customization is out of scope for Phase 1 and lives in the user's own repository.
  3. **Host Interfaces (Single Native Rust Binary + WASM UI):**
     - **Guided CLI/TUI (`clap` + `Ratatui`):** AI-assisted setup wizard auto-detecting serial ports, JTAG probes, reset hardware, and OS permissions.
     - **Desktop & Web GUI (`Tauri v2` + `Leptos` WASM):** Interactive 2D orthographic hardware digital twin visualizing power rails, plugin activity, reset-tier pulses, and live boot-stage transitions.
     - **Agent Interface (`MCP Server`):** Exposes deterministic warm/cold reset, observer logs/status, and setup diagnostics to CLI coding agents (`claude`, `gemini`, `opencode`, `agy`).

---

## 2. High-Level System Overview

```mermaid
flowchart LR
    subgraph Consumers["User & Agent Interfaces"]
        CLI["CLI / Ratatui TUI<br/>(AI Setup Wizard)"]
        GUI["Tauri v2 + Leptos WASM<br/>(2D Orthographic Digital Twin)"]
        MCP["MCP Server<br/>(stdio + Streamable HTTP)"]
    end

    subgraph Host["ai-hil-harness (Plugin-First Rust Core: ai-hil)"]
        CORE["Plugin Escalation Orchestrator<br/>(Ordered Reset Chain + Per-Board Mutex)"]
        R_PLUG["Reset Plugins<br/>(Warm & Cold: JTAG MMR / PMIC I2C / Arduino / HID / Custom)"]
        P_PLUG["Probe / Transport Plugins<br/>(OpenOCD / DSLite / probe-rs / J-Link / T32 / Custom)"]
        O_PLUG["Boot Observer Plugins<br/>(UART Banner / USB Enum / JTAG Poll / Ping / GPIO / Custom)"]
    end

    subgraph Target["Reference Target: AM62x (am62x-sk / Custom PCB)"]
        PROBE["Debug Probe<br/>(XDS110 / J-Link / TRACE32)"]
        SOC["AM62x SoC + PMIC<br/>(WKUP_CTRL_MMR0 / TPS65219)"]
        OOB["Out-of-Band Reset<br/>(Arduino Due COM6 / Relay)"]
    end

    CLI & GUI & MCP --> CORE
    CORE --> R_PLUG & P_PLUG & O_PLUG
    R_PLUG --> P_PLUG & OOB
    P_PLUG --> PROBE --> SOC
    OOB -. "MCU_PORz / Power Cut" .-> SOC
    O_PLUG -. "Observe Liveness" .-> SOC
```

---

## 3. Target Personas & Core Workflows

| Persona | Goal | Primary Workflow |
| :--- | :--- | :--- |
| **Embedded Bring-Up Engineer** | Deterministically warm-reset or cold-reset remote boards without lab access, then run their own tools. | Run `ai-hil reset --mode warm` (or `cold` / `auto`), then run their own flasher or test suite. |
| **Maintainer / Hardware Integrator** | Add a new board, reset method, debugger, or boot observer without touching core orchestration. | Implement or configure a `ResetPlugin`, `ProbePlugin`, or `ObserverPlugin` and reference it in `profiles/boards/*.yaml`. |
| **CI / Test Automation Agent** | Reset boards reliably and recover automatically from wedged firmware. | Call MCP `reset_target(board_id, mode="auto")` -> inspect `get_observer_status()` / `read_observer_log()`. |

---

## 4. Functional Requirements

### FR-1: "Everything is a Plugin" Architecture
- **FR-1.1 Reset Plugins (`ResetPlugin`):** Both **Warm Reset** and **Cold Reset** are implemented as plugins (e.g., `ti_k3_jtag_warm`, `ti_sitara_pmic_i2c`, `serial_arduino`, `usb_hid_relay`, `gpio_reset`, or custom user/maintainer plugins).
- **FR-1.2 Probe / Transport Plugins (`ProbePlugin`):** Debuggers and hardware transports (`openocd`, `dslite`, `probe_rs`, `jlink`, `trace32`, or custom) are plugins behind a shared trait.
- **FR-1.3 Boot / Liveness Observer Plugins (`ObserverPlugin`):** Boot success is **not** assumed to use UART. Observers are plugins (e.g., `uart_banner`, `usb_enum`, `jtag_register`, `network_ping`, `gpio_pin`, or `delay_only`) that verify whether a reset succeeded.
- **FR-1.4 Plugin Registry & Discovery:** Built-in compiled plugins plus external/dynamic plugin extension points (out-of-process RPC / CLI / dynamic library) configured declaratively in YAML.

### FR-2: Host Warm & Cold Reset Escalation Engine
- **FR-2.1 Declarative Escalation Chain:** Each board profile defines an ordered list of **Warm Reset** and **Cold Reset** plugin steps.
- **FR-2.2 Explicit & Auto Escalation Modes:** Support explicit reset requests (`--mode warm`, `--mode cold`, or `--plugin <id>`) as well as `--mode auto` (walking the board's configured escalation chain until the board's configured `ObserverPlugin` confirms liveness).
- **FR-2.3 AM62x Reference Chain (`am62x-sk`):**
  - *Warm Reset Plugin (Tier 1, when JTAG attached):* Halt cores -> unlock `WKUP_CTRL_MMR0` Partition 6 (`LOCK6_KICK0`/`LOCK6_KICK1`) -> trigger `SW_MAIN_WARMRST`.
  - *Cold Reset Plugin (Tier 2, when JTAG attached):* Halt cores -> drive `WKUP_I2C0` via physical `AXI-AP` -> issue `TPS65219` PMIC cold reset.
  - *Cold / Pin Reset Plugin (Tier 3, out-of-band):* `serial_arduino` (`COM6` open-drain `MCU_PORz` pulse or relay power cycle), USB HID relay, or GPIO relay.

### FR-3: Multi-Board & Multi-Probe Extensibility
- **FR-3.1 Declarative Board Profiles (`profiles/boards/*.yaml`):** Bind a board to its selected `ResetPlugin` chain, `ProbePlugin`, and `ObserverPlugin`(s) with per-plugin parameters.
- **FR-3.2 Exclusive Resource Handoff:** Any plugin holding an exclusive host resource (such as a COM port or debug probe) supports `release_resource` / `acquire_resource` so external user tools (e.g., flashers) can temporarily take over.

### FR-4: Consumer Interfaces (CLI/TUI + Digital Twin GUI + MCP)
- **FR-4.1 Guided Setup TUI (`ai-hil setup`):** Interactive terminal wizard detecting USB/COM devices, verifying serial permissions, scanning probes, and streaming AI troubleshooting guidance.
- **FR-4.2 Hardware Digital Twin GUI (`studio-ui/` embedded in `ai-hil serve`):** Live interactive PCB visualization with responsive shells for desktop (`>=1024px`), tablet (`768px–1023px`, `TabletShell.jsx`), and mobile (`<768px`, `MobileShell.jsx` + `BenchMobileView.jsx`) using `useViewportMode.js`, desktop-only `dockTree` persistence, touch-safe 2-tap guards, and LAN observation via `ai-hil serve --bind 0.0.0.0:7420`.
- **FR-4.3 MCP Server & Unified Observability (`ai-hil mcp` / `POST /mcp`):** Exposes `reset_target`, `boot_usb_dfu`, `read_uart`, `write_uart`, `diagnose_setup`, and logic tools over `stdio` and a single `POST /mcp` JSON-RPC (`streamable-http`) endpoint with per-board mutual exclusion locks. Studio's `ActivityDrawer` and `TimelineWorkspace` unify `/mcp` (`MCP`), `/api/tool` (`GUI`), and `/api/uart/*` (`UART`) events from `tool_logs` with source badges and filter pills.

---

## 5. Non-Functional Requirements

| Category | Target Metric |
| :--- | :--- |
| **Consumer Packaging** | Single native binary (`~7–15 MB`) for Windows (`x86_64`), Linux (`x86_64`/`aarch64`), and macOS (`arm64`); zero Python/Node runtime required. |
| **GUI Responsiveness** | Telemetry IPC latency `<= 30 ms` (`>= 30 FPS`); fine-grained WASM signal updates without full-tree re-renders. |
| **Observer Buffer Retention** | Non-blocking background ring buffer storing `>= 5,000` observer events/lines across resets. |
| **Reset Recovery Time** | Full auto-escalation across configured warm/cold plugins completes within `~6–10 s` without human intervention. |

---

## 6. Delivery Milestones

1. **M1 — Plugin Core & AM62x Warm/Cold Reset (`hil-proto` + `hil-core` + `hil-plugins` + CLI):** Implement `ResetPlugin`, `ProbePlugin`, and `ObserverPlugin` traits, YAML profile registry, and AM62x reference plugins (`serial_arduino` on `COM6`, `uart_banner` on `COM9`, `openocd` + `ti_k3_jtag_warm` + `ti_sitara_pmic_i2c`).
2. **M2 — `hil-mcp` (`Rust`):** Expose `reset_target`, observer tools, `diagnose_setup`, and resource handoff over `stdio` and `streamable-http`.
3. **M3 — `hil-tui` + AI Setup Wizard (`Ratatui`):** Build interactive port/probe/plugin auto-discovery wizard with streaming LLM troubleshooting guidance.
4. **M4 — `hil-gui-wasm` (`Tauri v2` + `Leptos`):** Build 2D orthographic PCB digital twin bound to `TelemetryEvent` broadcast stream.
5. **Future (Post-Phase 1):** Optional reference examples for user-repo boot manager / SBL flashing-window hooks.
