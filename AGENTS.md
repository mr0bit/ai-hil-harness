# AGENTS.md

## Chat UI & Inline Visual Cards (Orca)

When responding inside Orca's Chat UI, proactively render inline visual cards (`::orca-visual`) and Mermaid diagrams (`mermaid`) for UI mockups, multi-pane layouts, comparisons, telemetry dashboards, and architecture flows.

### 1. How to Render `::orca-visual` Cards (Strict Protocol)
NEVER put raw HTML inside a ```` ```orca-visual ```` code fence. Instead, follow these two steps:
1. **Write the HTML file to `$ORCA_CHAT_SCRATCH_DIR`:**
   - Check `ORCA_CHAT_SCRATCH_DIR` (`printenv ORCA_CHAT_SCRATCH_DIR` in bash/WSL, `$env:ORCA_CHAT_SCRATCH_DIR` in PowerShell). If unset or unwritable, fall back to Markdown/Mermaid.
   - Save one self-contained `.html` file (under 512 KB) directly in `$ORCA_CHAT_SCRATCH_DIR` with a unique name (e.g., `hil-uart-panes-4a2b.html`).
2. **Embed it on its own line outside any code block:**
   ::orca-visual{file="hil-uart-panes-4a2b.html" title="AI-HIL Harness Multi-Pane GUI"}
   - `file` must be the bare filename only (never a full path). Max 8 visuals per reply.

### 2. HTML/CSS Sandbox & Readability Rules for `::orca-visual`
- **Self-contained:** Inline all `<style>`, `<script>`, and SVG assets. External CDNs are restricted to `cdn.jsdelivr.net`, `unpkg.com`, `cdnjs.cloudflare.com`, `esm.sh`, `fonts.googleapis.com`, and `fonts.gstatic.com`. No runtime `fetch()`/XHR network calls.
- **Explicit Theme & Contrast Lock (Zero Invisible Text):**
  - Never mix hardcoded colors with theme variables on the same element. Either use Orca's semantic variables across **both** `background` and `color`, or wrap the entire card in a self-contained theme scope (e.g., `.card-root { background: #0f172a; color: #f1f5f9; }`) where every surface, border, and text color is explicitly paired.
  - Use exact Orca/shadcn text vs. surface tokens:
    - Surfaces: `var(--background)`, `var(--card)`, `var(--muted)`, `var(--accent)`
    - Text: `var(--foreground)` (primary), `var(--muted-foreground)` (secondary—NEVER use `var(--muted)` as a `color`), `var(--accent-foreground)` (text on `--accent` fills)
    - Borders: `var(--border)`
  - Explicitly set `background`, `color`, and `border` on all `<button>`, `<input>`, `<select>`, `<code>`, and `<pre>` elements—never rely on browser default form colors.
  - Maintain WCAG AA contrast (`>= 4.5:1` for body/logs, `>= 3:1` for borders/badges).
- **Responsive Width & Multi-Pane Safety (650px–800px Chat Column):**
  - Design for a `680px` container width first; never use `100vw`, `100vh`, or fixed horizontal widths wider than `100%`.
  - Add `min-width: 0; overflow-wrap: anywhere;` on flex/grid children so hex dumps, UART logs, and register names wrap or scroll cleanly inside their pane (`overflow-x: auto`) instead of colliding.
  - Cap side-by-side columns to 2 panes (or use top tabs to switch panes) so telemetry tables and UART consoles stay readable without opening full-tab view.
- **Auto-height & local interactivity only:** Let document height flow naturally (no outer padding/border on `html`/`body`). Use local tabs/toggles only—never render fake "Send to Chat" buttons.

### 3. Diagrams
- For state machines, sequences, and block diagrams, use standard fenced ```` ```mermaid ```` blocks (Orca renders them natively with theme support).

## Pre-Flight Interface Discovery & Launch Workflow

COM port numbers change across USB hubs and host machines. Before starting `ai-hil serve`, always discover attached serial devices dynamically instead of assuming hardcoded ports:

1. **Discover ports as JSON:**
   ```powershell
   ai-hil ports --json
   ```
   Inspect each entry's `port_name`, `port_type`, `vid`, `pid`, `serial_number`, `manufacturer`, and `product`.

2. **Match hardware interfaces:**
   - **Arduino Due (`reset_port`):** Match the Firmata reset controller (e.g., USB VID `0x2341`, PID `0x003D`/`0x003E`, or `manufacturer`/`product` mentioning Arduino Due).
   - **Target EVM UARTs (`uarts`):** Match the board's multi-channel UART bridge (e.g., FTDI `FT4232H` VID `0x0403` / PID `0x6011` or TI XDS110 VID `0x0451` / PID `0xBEF3`) and assign roles:
     - `main` — Main UART0 (RBL/SBL/U-Boot bootloader port)
     - `wkup` — WKUP UART0
     - `mcu` — MCU UART0
     - `m4f` — M4F / Main1 UART

3. **Write an `interfaces.json` (or `.yaml` / `.yml`) override file:**
   ```json
   {
     "reset_port": "COM6",
     "uarts": [
       { "port": "COM9",  "label": "Main UART0 (RBL/SBL)", "role": "main", "baud_rate": 115200, "auto_attach": false },
       { "port": "COM10", "label": "WKUP UART0",           "role": "wkup", "baud_rate": 115200, "auto_attach": false },
       { "port": "COM11", "label": "MCU UART0",            "role": "mcu",  "baud_rate": 115200, "auto_attach": false },
       { "port": "COM12", "label": "M4F / Main1",          "role": "m4f",  "baud_rate": 115200, "auto_attach": false }
     ]
   }
   ```
   `baud_rate` defaults to `115200` and `auto_attach` defaults to `false` if omitted.

4. **Launch Studio with the discovered overrides:**
   ```powershell
   ai-hil serve --profile profiles/boards/am62x_sk.yaml --interfaces interfaces.json
   ```
   `--interfaces` applies `reset_port` to all `firmata` steps in `reset_chain`, replaces `board.uarts`, and updates the `uart_banner` observer port for the `main` role. Resolved interfaces are exposed via `GET /api/status` under `interfaces: { reset_port, uarts }`.
   `ai-hil reset` also accepts `--interfaces interfaces.json` for scriptable resets.

## TI USB DFU eMMC Flashing & `sbl_mmc` Boot (`texas-instruments\`)

Board-config-driven Windows PowerShell scripts under `texas-instruments\` handle USB DFU + Fastboot eMMC flashing and `sbl_mmc` booting across TI EVMs (starting with `am62x-lp-evm`):

- **Board configs:** `texas-instruments\boards\<board>\board.json` (JSON parsed natively with `ConvertFrom-Json`; add a new board by copying a folder and editing `board.json` — no script edits required).
- **One-time Windows USB tool setup:** `.\texas-instruments\scripts\setup_windows_tools.ps1` (`fastboot.exe`, `dfu-util.exe`, `zadig.exe` for WinUSB on `VID 0451 / PID 6165`).
- **Flash eMMC:** `.\texas-instruments\scripts\flash_dfu_emmc.ps1 -Board am62x-lp-evm -Interfaces interfaces.json` (supports `-DryRun`, `-SkipReset`, `-Profile`, `-MainUart`, `-BaudRate`).
- **Boot `sbl_mmc` over DFU:** `.\texas-instruments\scripts\boot_dfu_sbl_mmc.ps1 -Board am62x-lp-evm -Interfaces interfaces.json` (supports `-DryRun`, `-SkipReset`, `-Profile`).

See `texas-instruments\README.md` for full setup and board-extension instructions.

## Studio UI & Unified MCP/GUI State

- **Design system (mandatory):** Read `DESIGN_SYSTEM.md` before modifying any UI. Reference mockup lives untouched in `design/studio-mockup/`; production frontend lives in `studio-ui/` and builds into `studio-ui/dist/` (embedded via `include_str!` in `crates/hil-cli/src/server.rs`).
- **Responsive shells & persistence:** `studio-ui/src/hooks/useViewportMode.js` selects `'mobile'` (`<768px`, `MobileShell.jsx` + `BenchMobileView.jsx`), `'tablet'` (`768px–1023px`, `TabletShell.jsx`), or `'desktop'` (`>=1024px`). `dockTree` `localStorage` persistence writes are gated strictly to `desktop` so mobile/tablet sessions never overwrite saved desktop layouts.
- **Unified DFU, UART & Activity Observability:** `AppState` implements `hil_mcp::UartBridge` over persistent `uart_streams` + `/ws/uart` broadcast channels so MCP `read_uart`, `write_uart`, and `boot_usb_dfu` share live output with the GUI whether the COM port is Attached or in Observer mode. Both GUI and MCP update the same `DfuBootStatus` (`active`, `stage`, `stage_name`, `elapsed_ms`, `reset_mode`, `source`, `prompt_verified`). External scripts/tools should call the single `POST /mcp` JSON-RPC endpoint (`tools/call`). `crates/hil-cli/src/server.rs` records `/mcp` (`mcp-http`), `/api/tool` and `/api/uart/force-kill` (`gui`), and `/api/uart/attach`, `/api/uart/yield`, `/api/uart/tx`, `/api/uart/clear` (`uart`) into `tool_logs`, displayed with **`MCP`**, **`GUI`**, and **`UART`** badges and filter pills in `ActivityDrawer.jsx` and `TimelineWorkspace.jsx`.
- **LAN observation:** Launch with `ai-hil serve --profile profiles/boards/am62x_sk.yaml --bind 0.0.0.0:7420 --interfaces interfaces.json` so engineers can monitor flashing and booting from phones or tablets on the local network.
