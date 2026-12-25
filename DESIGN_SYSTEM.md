# `HIL HARNESS` Studio — Design System & UI Architecture

> **MANDATORY RULE FOR ALL LLMs & CODING AGENTS**
>
> **Always read and obey `DESIGN_SYSTEM.md` before creating, modifying, refactoring, or styling any `ai-hil-harness` Studio UI.**
>
> - Treat the archived React reference mockup at [`design/studio-mockup/`](design/studio-mockup/) as the visual and behavioral source of truth.
> - Do **not** revert to legacy chrome, add ad-hoc colors, re-introduce removed inputs/bars, break theme tokens, or violate the 120fps guardrails below.
> - If a new feature introduces a surface, control, or widget, derive its tokens, layout, and windowing behavior directly from this specification.

---

## 1. Brand & Logo Rules

- **Source of truth:** [`design/studio-mockup/public/hil-harness-logo.svg`](design/studio-mockup/public/hil-harness-logo.svg).
- **Geometry:** Pure **5-path cubic Bézier vector** (`viewBox="0 0 512 512"`). **ZERO** raster `<image>` tags, PNGs, or base64 bitmaps are permitted in the logo.
- **Dynamic Color Binding:**
  - In the live app UI (`TopBar.jsx`), bind the `<g>` fill dynamically to **`var(--accent, #F05832)`** — **never** hardcode `#111EC5` (or any static theme hex) in the live UI markup.
  - The raw SVG file may keep a neutral vector fill for standalone asset preview, and the app swaps the tab favicon at runtime via a **`data:image/svg+xml;charset=utf-8,...`** data URL recolored to the active theme accent (zero page reload).
- **Wordmark:** `HIL HARNESS` (with `HARNESS` in `var(--accent)`) over `STUDIO` eyebrow, rendered in **`Space Grotesk`** bold (`tracking-[-0.025em]`).
- **Strict Prohibitions:**
  - **NEVER** invert the logo.
  - **NEVER** add a border, box, frame, squircle background, or stroke around the logo.
  - **NEVER** alter, shrink, crop, dim, or hide the **`44×44px` logo** or the **`HIL HARNESS` / `STUDIO` wordmark** — including in **Compact Mode**.

---

## 2. 4-Theme CSS Variable System

All UI colors live in CSS custom properties scoped to `[data-theme="<id>"]` (`src/index.css` and `src/data/themes.js`), persisted in `localStorage` under `ai-hil:theme`. Theme swaps must happen in `0ms` with zero JS re-render cost.

**Default theme:** `flowos` (Flowos Alabaster).

| Token | `flowos` *(default, light)* | `obsidian` *(dark)* | `paper` *(light)* | `amber` *(dark)* |
| :--- | :--- | :--- | :--- | :--- |
| `--bg-canvas` | `#EFEFE8` | `#0E1116` | `#F2F5F9` | `#141210` |
| `--surface-card` | `rgba(255, 255, 255, 0.88)` | `rgba(22, 27, 35, 0.94)` | `rgba(255, 255, 255, 0.96)` | `rgba(30, 27, 24, 0.95)` |
| `--surface-floating` | `rgba(255, 255, 255, 0.90)` | `rgba(20, 25, 33, 0.94)` | `rgba(255, 255, 255, 0.94)` | `rgba(28, 25, 22, 0.95)` |
| `--surface-terminal` | `#F7F7F2` | `#0B0E13` | `#F1F5F9` | `#100E0C` |
| `--surface-subtle` | `rgba(244, 244, 238, 0.86)` | `rgba(30, 37, 49, 0.85)` | `#EDF2F7` | `rgba(42, 37, 32, 0.86)` |
| `--surface-input` | `#FFFFFF` | `#10141B` | `#FFFFFF` | `#171412` |
| `--border-subtle` | `rgba(28, 31, 27, 0.08)` | `rgba(230, 234, 240, 0.09)` | `rgba(15, 23, 42, 0.09)` | `rgba(243, 239, 234, 0.09)` |
| `--border-strong` | `rgba(28, 31, 27, 0.18)` | `rgba(230, 234, 240, 0.18)` | `rgba(15, 23, 42, 0.18)` | `rgba(243, 239, 234, 0.19)` |
| `--ink-primary` | `#1C1F1B` | `#E6EAF0` | `#0F172A` | `#F3EFEA` |
| `--ink-secondary` | `#5E625B` | `#A1AAB8` | `#475569` | `#B5ADA2` |
| `--ink-muted` | `#8B8F87` | `#6E7786` | `#64748B` | `#7F776D` |
| `--accent` | `#F05832` | `#38BDF8` | `#2563EB` | `#F59E0B` |
| `--accent-hover` | `#E04A24` | `#0EA5E9` | `#1D4ED8` | `#D97706` |
| `--accent-soft` | `#FCECE7` | `rgba(56, 189, 248, 0.14)` | `#DBEAFE` | `rgba(245, 158, 11, 0.15)` |
| `--ok-bg` | `#E6F3E4` | `rgba(16, 185, 129, 0.15)` | `#CCFBF1` | `rgba(104, 163, 109, 0.18)` |
| `--ok-ink` | `#157A3D` | `#34D399` | `#0F766E` | `#86C88B` |
| `--ok-bar` | `#157A3D` | `#10B981` | `#0D9488` | `#68A36D` |
| `--warn-bar` | `#D96A10` | `#F59E0B` | `#D97706` | `#F59E0B` |
| `--err-bar` | `#C82829` | `#F87171` | `#DC2626` | `#F87171` |
| `--dot-grid` | `rgba(28, 31, 27, 0.09)` | `rgba(230, 234, 240, 0.07)` | `rgba(37, 99, 235, 0.11)` | `rgba(243, 239, 234, 0.07)` |

---

## 3. Typography

| Family | Role | Rules |
| :--- | :--- | :--- |
| **`Plus Jakarta Sans`** | Primary UI & page titles | Use light weight (`300`) for page titles (`Bench Setup`), clean `400–600` for UI controls/body. |
| **`Space Grotesk`** | Brand wordmark | Reserved for `HIL HARNESS` / `STUDIO` header lockup (`bold`, tight tracking). |
| **`Doto`** | Dot-matrix KPIs | Always use `font-variant-numeric: tabular-nums`. **CRITICAL:** Only display `%` while an actual task or action with measurable progress is actively running (never show fake/idle percentages). |
| **`JetBrains Mono`** | PTY & console output | Used for UART streams, timestamps, MCP traces, register/pin values, and keyboard badges (`<kbd>`). |

---

## 4. Layout & Windowing Architecture

- **Viewport Contract:** Single-page zero-scroll shell (`h-screen overflow-hidden`), full-width padding (`w-full px-5 lg:px-6`). Individual panes scroll internally if needed — the outer window never scrolls.
- **Recursive Binary Split Tree:** Powered by [`design/studio-mockup/src/utils/dockTree.js`](design/studio-mockup/src/utils/dockTree.js) and rendered with **`react-resizable-panels@4.28.1`** (`Group`, `Panel`, `Separator`), persisted in `localStorage`.
- **First-Class Windows:** All 6 workspace widgets are equal, first-class windows:
  - `bench` (Hardware Twin Canvas)
  - `uart` (Direct PTY Console)
  - `dfu` (Boot Studio — USB DFU / UART Hello)
  - `logic` (Logic Analyzer)
  - `xds110` (XDS110 Probe & Rails)
  - `activity` (MCP Activity Log)
  Every window supports:
  - **Float / Pin:** Detach into a draggable floating window or dock back into the split tree.
  - **Drag & Resize:** GPU-accelerated `translate3d` drag and smooth corner/edge resizing.
  - **Minimize:** Floating windows hide while preserving state; pinned windows use `pruneTree(tree, visibleIds)` so remaining siblings expand immediately, placing a restore chip in the bottom minimized pill tray.
  - **Localized Splitting:** Hovering a pane edge during drag shows a 50% dashed preview (`local-split-preview`) for **`Split Top` / `Split Bottom` / `Split Left` / `Split Right`** (`28%` edge band with closest-edge fallback).
- **Page Header & TopBar:**
  - Main page heading is **`Bench Setup`**.
  - TopBar has **NO search input** — replaced by a clickable **`Ctrl+K`** / **`Ctrl+Shift+P`** Command Palette pill.
  - **`Warm`** / **`Cold`** reset controls live on the **EVM Board Plugin** (right-hand bench sidebar), **NOT** in the TopBar.
- **Pinnable `Settings` Sidebar:** Opened via the TopBar gear icon; supports pinning alongside the workspace (`ai-hil:settings-pinned`). Contains:
  - 4-theme switcher
  - `Compact Mode` toggle (`ai-hil:compact-mode`)
  - `Zoom` stepper (`Ctrl+` / `Ctrl-` / `Ctrl+0`, range `70%–150%`, `ai-hil:ui-zoom`) with **zoom-scaled drag math** so floating drags track the pointer 1:1 at every zoom level
  - `Reset Bench Layout` action
  - Keyboard shortcuts reference
- **`MCP Activity` Bottom Dock Bar & Unified Observability:**
  - Automatically hides when the `activity` widget is pinned or floating.
  - Timeline bars use **one color meaning only: Status** — `#157A3D` (OK), `#D96A10` (Slow/Live, taller), `#C82829` (Error, tallest) — paired with an inline legend.
  - Calls initiated from the **GUI** (rather than an external MCP agent) carry a **hollow white dot cap** marker.
  - Both `ActivityDrawer` and `TimelineWorkspace` display unified activity from `server.rs` (`tool_logs`) with distinct **`MCP`** (`mcp-http`), **`GUI`** (`gui`), and **`UART`** (`uart`) source badges and filter pills (`All`, `MCP`, `GUI`, `UART`).

### Responsive Breakpoints & Mobile / Tablet Shells (`useViewportMode.js`)
- **Viewport Mode Gate:** `studio-ui/src/hooks/useViewportMode.js` uses `matchMedia('(max-width: 767px)')` and `(max-width: 1023px)` to return `'mobile' | 'tablet' | 'desktop'`. `dockTree` `localStorage` persistence writes are strictly gated to `viewportMode === 'desktop'` so smaller screens never overwrite the saved desktop layout.
- **Mobile (`<768px` — `MobileShell.jsx`):** `h-[100dvh] overflow-hidden overscroll-none` shell bypassing `react-resizable-panels` and `FloatingWindow`. Includes a `56px` safe-area TopBar (preserving the `44×44px` logo + wordmark, with icon-only `44×44px` Command Palette & Settings triggers), a `40px` pinned live status strip (showing `Doto` `%` only when actively running), a single active view, and a `56px` 5-slot bottom tab bar (`Boot`, `UART`, `Bench`, `MCP`, `Tools` slide-up sheet for `Logic` & `XDS110`). Zero `backdrop-filter` on the bottom nav, status strip, or static cards (`blur(8px)` strictly on slide-up/over sheets).
- **Tablet (`768px–1023px` — `TabletShell.jsx`):** Simplified 2-pane `react-resizable-panels` split (`Bench/Boot` + `UART`; horizontal in landscape, vertical in portrait) with `18px` touch hit-areas over `.flowos-sep-pill` and compact switcher pills for `Logic`, `XDS110`, and `MCP`. No free-floating windows.
- **Touch Ergonomics:**
  - Minimum `44×44px` touch targets on `<768px` for primary header/nav/UART controls.
  - Inline 2-tap **Arm → Confirm** guard on destructive actions (**Cold PORz**, **Kill Busy** under `@media (pointer: coarse)`, and **UART Clear**).
  - **`BenchMobileView.jsx`:** Aspect-locked authentic PCB SVG (`max-h-[240px]`, zero theme tinting) stacked above `min-h-[76px]` Warm/Cold tiles and tappable UART port rows.
  - **`BootStudio`:** Reorders narrow/mobile layout so Mode Toggle, 4-Stage Pipeline, and `.btn-signal` CTA (`h-12`) sit above `Artifact Directory` (`text-[16px] md:text-[11.5px]`) and `Pre-Boot Reset Mode`.
  - **`UartWorkspace`:** Keeps direct-focus PTY (no `<input>` + `Send` bar) with an invisible proxy `<textarea>` (`autoCapitalize="off" autoCorrect="off" spellCheck={false}`), a `38px` Touch Accessory Bar (`Ctrl+C`, `Tab`, `Up`, `Down`, `Enter`, `Paste`) under `@media (pointer: coarse)`, timestamps hidden `<448px`, and a floating `Jump to Live` pill on upward scroll.

---

## 5. Component & Control Semantics

### Selectors vs. Actions
- **Segmented toggles** (e.g., `USB DFU | UART Hello`) use a calm, elevated **white thumb** (or `--surface-card` in dark themes).
- **Reserve glowing `.btn-signal` strictly for primary action CTAs** (e.g., launching a boot, flashing, or starting a capture). Never apply `.btn-signal` to mode switches or tabs.

### TeraTerm-Style Direct PTY (`UartWorkspace`)
- **NO `<input>` + `Send` button bar.**
- Click anywhere in the terminal viewport to focus directly.
- Renders inline `=> <line><caret>` prompt with blinking `.pty-caret`, command history navigation, `Ctrl+C` interrupt, and direct clipboard paste.
- Use **`Plug` / `Unplug`** icons for Connect/Disconnect.
- Require **inline confirmation** for `Clear`.
- Provide a clear tooltip explaining **Force-Release (`Kill Busy`)** when a COM port is locked by another process.

### Container Queries (`@container`)
- **NEVER** rely on viewport breakpoints (`sm:`, `md:`, `lg:`) inside dockable/resizable panes.
- Always declare `@container` on pane roots with `min-w-0` and `overflow-x-hidden`, and respond using **`@md:`**, **`@lg:`**, **`@2xl:`**.
- Auto-hide UART line timestamps below **`448px`** (`@md`).

### Hardware Twin PCBs (`BenchTwinCanvas`)
- Authentic Fritzing/Tinkercad-style vector boards (**Arduino Due** teal, **TI SK-AM62** green).
- **PCBs stay hardware-authentic across all 4 themes** — do not tint silkscreen or solder-mask colors with `--accent` or dark-theme grayscale overrides.

---

## 6. 120fps Performance Guardrails

- **Zero `backdrop-filter`** on static cards (`.glass-card`), pills (`.glass-pill`), dock drop zones (`.dock-drop-zone`), drag ghosts (`.dock-drag-ghost`), and split previews (`.local-split-preview`).
- **Max `blur(8px)`** strictly on floating overlays, the Settings drawer, the Command Palette, and floating windows (`.liquid-glass`, `.floating-window-glass`).
- **Zero SVG `<feDropShadow>` or `<feGaussianBlur>` filters** — use flat layered offset shadows instead.
- **Idle = 0% GPU:** Animate jumper-wire dashes (`.animate-signal-dash`) **only** during active resets or boots.
- **Zero per-frame React re-renders during drag/resize:** Update floating window positions via direct DOM **`translate3d(...)`** ref mutations and commit state only on pointer release.

---

## 7. True Compact Mode Rules

Toggled via `html[data-compact="true"]`:

- Slim **`29px`** pane title bars (`.pinned-pane-header`, `.floating-window-header`).
- Tighter card radii (`16px`), separators (`6px`), and pane body padding (`8px`).
- Denser typography & line-heights: **`10.5px` / `1.35`** in the UART PTY viewport, tighter sidebar rows (`5px 8px`), and `36px` MCP bottom dock bar.
- **Hands off the brand:** Do **NOT** shrink, hide, restyle, or reposition the **`44×44px` logo** or **`HIL HARNESS` / `STUDIO` wordmark** in Compact Mode.

---

## 8. Backend Wiring Guide (`ai-hil-harness`)

Mapping from the archived mockup modules in `design/studio-mockup/src/components/` to the real Rust server endpoints in [`crates/hil-cli/src/server.rs`](crates/hil-cli/src/server.rs):

| Mockup Module | Primary Backend Endpoint(s) | Notes |
| :--- | :--- | :--- |
| **`BenchTwinCanvas`** / `SideDock` | `GET /api/status` | Live board/profile state, attached COM ports, probe metadata, reset triggers. |
| **`BootStudio`** | `POST /api/boot/usb-dfu`, `POST /api/boot` | Primary CTA triggers DFU or UART boot; stream step progress for `Doto` `%` KPI. |
| **`UartWorkspace`** | `GET /ws/uart?port=<p>&since=<s>`, `POST /api/uart/attach`, `POST /api/uart/tx`, `POST /api/uart/clear`, `POST /api/uart/yield`, `POST /api/uart/yield-all`, `POST /api/uart/force-kill` | Direct PTY WebSocket stream + attach/disconnect (`Plug`/`Unplug`), inline clear confirm, Force-Release (`Kill Busy`). |
| **`LogicWorkspace`** | `GET /api/logic/status`, `POST /api/logic/capture`, `POST /api/logic/stop`, `POST /api/logic/burst`, `GET /api/logic/i2c`, `POST /api/logic/i2c`, `GET /api/logic/waveform` | Capture control, burst mode, I2C decode table, waveform samples. |
| **`Xds110Panel`** / `RailsCard` | `GET /api/status`, `POST /api/tool` | Probe serial, target voltage rails, and direct tool invocations. |
| **`ActivityDrawer`** / `TimelineWorkspace` | `POST /mcp`, `POST /api/tool`, `POST /api/uart/*` | Single `POST /mcp` JSON-RPC endpoint (`Copy JSON` pill points to `/mcp`) + unified live activity log recording `mcp-http` (`MCP`), `gui` (`GUI`), and `uart` (`UART`: `attach`, `yield`, `tx`, `clear`) with status-colored timeline bars and hollow white dot caps for GUI-originated calls. |

---

## 9. Archived Mockup Layout

```text
design/studio-mockup/
├── .gitignore
├── index.html
├── package.json
├── package-lock.json
├── vite.config.js
├── public/
│   └── hil-harness-logo.svg        # Canonical 5-path cubic Bézier vector logo
└── src/
    ├── App.jsx                     # Root state, dynamic favicon, zoom/compact/theme persistence
    ├── index.css                   # 4-theme CSS variables, Compact Mode, 120fps utilities
    ├── main.jsx
    ├── components/
    │   ├── ActivityDrawer.jsx
    │   ├── BenchTwin.jsx
    │   ├── BenchTwinCanvas.jsx
    │   ├── BootStudio.jsx
    │   ├── CommandPalette.jsx
    │   ├── FloatingWindow.jsx
    │   ├── LogicWorkspace.jsx
    │   ├── RailsCard.jsx
    │   ├── SettingsSidebar.jsx
    │   ├── SideDock.jsx
    │   ├── TimelineWorkspace.jsx
    │   ├── TopBar.jsx
    │   ├── UartWorkspace.jsx
    │   └── Xds110Panel.jsx
    ├── data/
    │   ├── mockBench.js
    │   └── themes.js
    └── utils/
        └── dockTree.js             # Recursive binary split tree & drop math
```
