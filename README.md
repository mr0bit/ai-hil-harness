# `ai-hil-harness`

Windows-native Hardware-in-the-Loop (HIL) harness combining a Rust MCP server (`hil-mcp`), Firmata open-drain reset automation, Saleae Logic 2 capture/I2C decoding, USB DFU RAM boot, and an embedded React Studio UI (`studio-ui/`).

## Studio UI Redesign (`studio-ui/`)

- **Source & build:** Production Vite + React 18 + Tailwind v4 + `react-resizable-panels@4.28.1` app in [`studio-ui/`](studio-ui/), built to deterministic assets (`dist/index.html`, `dist/assets/app.js`, `dist/assets/app.css`, `dist/hil-harness-logo.svg`) and embedded directly into `ai-hil.exe` via `include_str!` in [`crates/hil-cli/src/server.rs`](crates/hil-cli/src/server.rs).
- **Design System:** Strictly governed by [`DESIGN_SYSTEM.md`](DESIGN_SYSTEM.md) — 4 live CSS-variable themes (`flowos`, `obsidian`, `paper`, `amber`), pure 5-path vector logo bound to `var(--accent)` with dynamic accent favicon recolor, recursive binary split-tree windowing (`dockTree.js`), `Ctrl+K` / `Ctrl+Shift+P` Command Palette, Compact Mode, zoom controls (`70%–150%`), TeraTerm-style direct PTY, and 120fps guardrails.
- **Reference archive:** [`design/studio-mockup/`](design/studio-mockup/) is kept untouched as the visual and behavioral source of truth.

```powershell
# Rebuild Studio UI bundle before cargo build
cd studio-ui
npm ci
npm run build
cd ..
cargo test
cargo build --release
```

## Unified MCP + Studio GUI Architecture

Studio (`http://127.0.0.1:17420`) and MCP (`POST /mcp` or stdio `ai-hil mcp`) share live hardware state without port-lock conflicts:

- **Shared `DfuBootStatus`:** `POST /mcp` `boot_usb_dfu` and Studio `POST /api/boot/usb-dfu` update the exact same `DfuBootStatus` (`active`, `stage` `1..3`, `stage_name`, `elapsed_ms`, `message`, `failed`, `reset_mode`, `source`, `prompt_verified`). The GUI polls `/api/status` at `200 ms` while a boot is active (`800 ms` idle) and triggers HW Bench Twin reset animations whenever `boot_pipeline.last_reset_id` increments.
- **Shared `UartBridge` + `/ws/uart`:** `AppState` keeps persistent `uart_streams` separate from `attached_uarts` and implements `hil_mcp::UartBridge`.
  - When a COM port is **attached** in the Studio GUI, MCP `read_uart`, `write_uart`, and `boot_usb_dfu` reuse the open serial session with zero port-lock conflicts.
  - When a COM port is **detached** (Observer mode), MCP opens the port directly and broadcasts all TX/RX bytes to `uart_streams` and `/ws/uart` subscribers so every byte appears live in the GUI terminal.

## Quick Start

```powershell
# 1. Discover dynamic COM ports
ai-hil ports --json

# 2. Launch Studio + HTTP MCP server (uses discovered interfaces.json)
ai-hil serve --profile profiles/boards/am62x_sk.yaml --bind 127.0.0.1:17420 --interfaces interfaces.json
```

See [`AGENTS.md`](AGENTS.md) for pre-flight interface discovery and [`texas-instruments/README.md`](texas-instruments/README.md) for USB DFU RAM boot, eMMC flashing, and U-Boot verification.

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
- `mw.l 0x82000000 0xA55A1234 4` → `md.l 0x82000000 4` → `cmp.l 0x82000000 0x82000010 4` (after writing matching pattern) to validate read/write integrity.
