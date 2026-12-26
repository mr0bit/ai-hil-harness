<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/hil-harness-logo-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="docs/media/hil-harness-logo-light.svg" />
    <img src="docs/media/hil-harness-logo-light.svg" alt="HIL HARNESS Logo" width="72" height="72" />
  </picture>

  <h1>HIL HARNESS <sub>studio</sub></h1>

  <p>Windows-native Hardware-in-the-Loop (HIL) harness combining a Rust MCP server (<code>hil-mcp</code>), Firmata open-drain reset automation, Saleae Logic 2 capture &amp; I2C decoding, USB DFU + Fastboot flashing, and an embedded React Studio UI.</p>

  <p>
    <a href="#features">Features</a> &middot;
    <a href="#quick-start">Quick Start</a> &middot;
    <a href="#mcp-architecture">MCP Architecture</a> &middot;
    <a href="DESIGN_SYSTEM.md">Design System</a>
  </p>
</div>

---

## Features

### Hardware Twin & 3-Stage DFU + Fastboot eMMC Boot
Interactive Arduino Due and TI SK-AM62 PCB twin driving deterministic `tiboot3.bin` → `tispl.bin` → `u-boot.img` USB DFU transfer, U-Boot prompt verification, and Fastboot eMMC flashing inside one calm studio canvas.

<p align="center">
  <img src="docs/media/01-hardware-twin-dfu-boot.gif" alt="Hardware Twin and DFU + Fastboot eMMC boot flow" width="840" />
</p>

### Unified MCP, GUI & UART Observability
Every `POST /mcp` JSON-RPC call, Studio GUI action, and serial port event (`uart_attach`, `uart_tx`, `uart_yield`, `uart_clear`) streams into one live activity timeline with distinct `MCP`, `GUI`, and `UART` badges alongside the direct-focus VT100 PTY terminal.

<p align="center">
  <img src="docs/media/02-unified-mcp-observability.gif" alt="Unified MCP, GUI, and UART activity observability with VT100 PTY" width="840" />
</p>

### Dockable Split Workspace & Command Palette
Organize, drag, split, tab-group, and pin both Studio widgets and FT4232H UART panes with `react-resizable-panels`, plus instant `Ctrl+K` Command Palette actions and True Compact Mode.

<p align="center">
  <img src="docs/media/03-dockable-workspace.gif" alt="Dockable split workspace and Ctrl+K command palette" width="840" />
</p>

### LAN Mobile & Tablet Bench Control
Serve Studio over your local network with `--bind 0.0.0.0:7420` to monitor flashing from phones and tablets with a dedicated safe-area mobile shell, UART Touch Accessory Bar, and 2-tap **Arm → Confirm** safety guard on destructive resets.

<p align="center">
  <img src="docs/media/04-lan-mobile-bench.gif" alt="LAN mobile bench control with touch accessory bar and cold reset guard" width="840" />
</p>

---

## Quick Start

```powershell
# 1. Discover dynamic COM ports
ai-hil ports --json

# 2. Launch Studio + HTTP MCP server on localhost (uses discovered interfaces.json)
ai-hil serve --profile profiles/boards/am62x_sk.yaml --bind 127.0.0.1:17420 --interfaces interfaces.json

# Or bind to LAN so engineers can observe flashing/booting from phones or tablets
ai-hil serve --profile profiles/boards/am62x_sk.yaml --bind 0.0.0.0:7420 --interfaces interfaces.json
```

See [`AGENTS.md`](AGENTS.md) for pre-flight interface discovery and [`texas-instruments/README.md`](texas-instruments/README.md) for USB DFU RAM boot, eMMC flashing, and U-Boot verification.

### Rebuild Studio UI & Binary

```powershell
cd studio-ui
npm ci
npm run build
cd ..
cargo test
cargo build --release
```

Production Vite + React 18 + Tailwind v4 assets (`dist/index.html`, `dist/assets/app.js`, `dist/assets/app.css`, `dist/hil-harness-logo.svg`) are embedded directly into `ai-hil.exe` via `include_str!` in [`crates/hil-cli/src/server.rs`](crates/hil-cli/src/server.rs).

---

## MCP Architecture

Studio (`http://127.0.0.1:17420`, or LAN `http://<host-ip>:7420`) and the single `POST /mcp` JSON-RPC endpoint (plus stdio `ai-hil mcp`) share live hardware state without port-lock conflicts:

- **Single `POST /mcp` JSON-RPC Endpoint:** External scripts, CI runners, and AI agents send standard JSON-RPC `tools/call` requests to `POST /mcp` so every action runs through the same `AppState` lock and broadcasts live state to Studio:
  ```powershell
  Invoke-RestMethod -Method Post -Uri http://127.0.0.1:7420/mcp -ContentType 'application/json' -Body '{
    "jsonrpc": "2.0",
    "id": 1,
    "method": "tools/call",
    "params": { "name": "reset_target", "arguments": { "mode": "warm" } }
  }'
  ```
- **Unified Activity Observability (`MCP`, `GUI`, `UART`):** [`crates/hil-cli/src/server.rs`](crates/hil-cli/src/server.rs) records all activity into the shared `tool_logs` ring buffer—`/mcp` (`source: "mcp-http"`), `/api/tool` and `/api/uart/force-kill` (`source: "gui"`), and `/api/uart/attach`, `/api/uart/yield`, `/api/uart/tx`, `/api/uart/clear` (`source: "uart"`). Both [`ActivityDrawer.jsx`](studio-ui/src/components/ActivityDrawer.jsx) and [`TimelineWorkspace.jsx`](studio-ui/src/components/TimelineWorkspace.jsx) display **`MCP`**, **`GUI`**, and **`UART`** badges and filter pills (`All`, `MCP`, `GUI`, `UART`).
- **Shared `DfuBootStatus`:** `POST /mcp` `boot_usb_dfu` and Studio `POST /api/boot/usb-dfu` update the exact same `DfuBootStatus` (`active`, `stage` `1..3`, `stage_name`, `elapsed_ms`, `message`, `failed`, `reset_mode`, `source`, `prompt_verified`).
- **Shared `UartBridge` + `/ws/uart`:** `AppState` keeps persistent `uart_streams` separate from `attached_uarts` and implements `hil_mcp::UartBridge` so attached and observer-mode sessions stream live TX/RX bytes into Studio with zero COM port-lock conflicts.

## Verified 3-Stage SK-AM62 DDR4 RAM DFU Boot

Zero eMMC writes — boots `tiboot3.bin` → `tispl.bin` → `u-boot.img` directly into RAM over USB DFU using WinUSB (`VID 0451 / PID 6165`) and verifies the `=>` prompt on the main UART:

```json
{
  "tool": "boot_usb_dfu",
  "arguments": {
    "image_directory": "D:\\p\\ai-hil-harness\\texas-instruments\\boards\\am62x-lp-evm\\binaries\\",
    "reset_mode": "auto",
    "verify_prompt": true,
    "prompt_timeout_s": 12
  }
}
```

Once `=>` appears on the main UART, verify DDR4 memory via `write_uart`:
- `bdinfo` — confirm DRAM bank base/size (`2 GiB` at `0x80000000`).
- `mw.l 0x82000000 0xA55A1234 4` → `md.l 0x82000000 4` → `cmp.l 0x82000000 0x82000010 4` to validate read/write integrity.
