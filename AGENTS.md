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
