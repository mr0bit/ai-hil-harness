# AGENTS.md

## Chat UI & Inline Visual Cards (Orca)

When responding inside Orca's Chat UI, proactively upgrade dense explanations, comparisons, architectures, and UI proposals into inline visual cards instead of walls of text.

### 1. When to Render Cards
- **Flows, State Machines & System Architecture:** Use standard ```` ```mermaid ```` fenced blocks (Orca renders them automatically with theme support).
- **Rich UI Cards, Dashboards, Comparisons & Mockups:** Use a fenced ```` ```orca-visual ```` block containing self-contained HTML/CSS/JS. Ideal for:
  - Multi-variable comparisons, feature matrices, and KPI/metric summary cards
  - Wireframes, component previews, and layout proposals
  - Local interactive calculators, sliders, or tabbed views (client-side JS only)

### 2. `orca-visual` Sandbox Rules
- **Self-contained only:** Inline all CSS (`<style>`) and JS (`<script>`). Do not fetch external CDNs, fonts, or images that may fail offline or hit CSP limits.
- **Theme-aware styling:** Inherit Orca's injected CSS custom properties (with sensible dark/light fallbacks via `color-scheme: light dark`), system sans-serif/monospace fonts, and clean card padding (`12px–16px`).
- **Auto-height friendly:** Avoid `100vh` or fixed tall heights; let the document flow naturally so Orca's iframe auto-resizer fits content cleanly without inner scrollbars.
- **Read-only boundary:** Never render fake "Apply", "Run", or "Send to Chat" buttons inside `orca-visual`—the sandbox has no bridge back to the chat composer. Use local tabs/toggles only, and put actionable choices in normal Markdown text below the card.
- **Keep it scannable:** Max 1–2 visual cards per reply, placed right after a 1-sentence takeaway.
