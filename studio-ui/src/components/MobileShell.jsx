import React, { useEffect, useState } from 'react';
import {
  Activity,
  Cpu,
  Rocket,
  Search,
  Settings,
  Terminal,
  Wrench,
  X,
} from 'lucide-react';
import { HilHarnessLogo } from './TopBar';
import { DFU_STAGES, HELLO_WORLD_STEPS } from '../data/mockBench';

const PRIMARY_TABS = [
  { id: 'dfu', label: 'Boot', icon: Rocket },
  { id: 'uart', label: 'UART', icon: Terminal },
  { id: 'bench', label: 'Bench', icon: Cpu },
  { id: 'activity', label: 'MCP', icon: Activity },
];

const TOOL_ITEMS = [
  {
    id: 'logic',
    label: 'Logic / I2C Analyzer',
    description: 'Saleae capture, burst mode & decoded I2C table',
    icon: Activity,
  },
  {
    id: 'xds110',
    label: 'XDS110 Probe & Rails',
    description: 'JTAG probe serial, core states & voltage rails',
    icon: Cpu,
  },
];

export default function MobileShell({
  activeTab,
  onSelectTab,
  onOpenPalette,
  onOpenSettings,
  attachedCount = 0,
  dfuState,
  helloState,
  activeSignal,
  boardInfo,
  renderView,
}) {
  const [toolsOpen, setToolsOpen] = useState(false);

  useEffect(() => {
    if (!toolsOpen) return undefined;
    const onKey = (e) => {
      if (e.key === 'Escape') setToolsOpen(false);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [toolsOpen]);

  const isDfuRunning = Boolean(dfuState?.running);
  const isHelloRunning = Boolean(helloState?.running);
  const isResetting = activeSignal === 'warm' || activeSignal === 'cold';
  const isRunning = isDfuRunning || isHelloRunning;

  const activePct = isDfuRunning
    ? Number(dfuState?.progress ?? 0)
    : isHelloRunning
      ? Number(
          helloState?.progress ??
            Math.round(
              ((Math.max(0, helloState?.stepIndex ?? 0) + 0.5) /
                HELLO_WORLD_STEPS.length) *
                100
            )
        )
      : 0;

  const activeElapsedMs = isDfuRunning
    ? Number(dfuState?.elapsedMs ?? 0)
    : Number(helloState?.elapsedMs ?? 0);

  let statusStage = boardInfo?.shortName ? `${boardInfo.shortName} Ready` : 'Bench Ready';
  let statusDotColor = 'var(--ok-bar)';
  if (isDfuRunning) {
    const st = DFU_STAGES[Math.min(Math.max(0, dfuState?.stageIndex ?? 0), DFU_STAGES.length - 1)];
    statusStage = st ? `DFU · ${st.file}` : 'DFU Booting';
    statusDotColor = 'var(--accent)';
  } else if (isHelloRunning) {
    const st = HELLO_WORLD_STEPS[Math.min(Math.max(0, helloState?.stepIndex ?? 0), HELLO_WORLD_STEPS.length - 1)];
    statusStage = st ? `UART · ${st.label}` : 'UART Booting';
    statusDotColor = 'var(--accent)';
  } else if (isResetting) {
    statusStage = activeSignal === 'cold' ? 'Cold Reset (PORz)' : 'Warm Reset (RESETz)';
    statusDotColor = 'var(--warn-bar)';
  } else if (dfuState?.failed || helloState?.error) {
    statusStage = 'Boot Failed';
    statusDotColor = 'var(--err-bar)';
  } else if (dfuState?.completed || helloState?.completed) {
    statusStage = 'Boot Verified';
    statusDotColor = 'var(--ok-bar)';
  }

  const isToolsActive = activeTab === 'logic' || activeTab === 'xds110';

  return (
    <div
      className="flowos-canvas flex h-[100dvh] w-full flex-col overflow-hidden overscroll-none"
      style={{ color: 'var(--ink-primary)' }}
    >
      {/* Mobile TopBar: 56px + safe-area-inset-top */}
      <header
        className="shrink-0 px-3 pt-[env(safe-area-inset-top)]"
        style={{
          backgroundColor: 'var(--bg-canvas)',
          borderBottom: '1px solid var(--border-subtle)',
        }}
      >
        <div className="flex h-[56px] w-full items-center justify-between gap-2">
          <div className="flex min-w-0 items-center gap-2.5">
            <HilHarnessLogo />
            <div className="flex min-w-0 flex-col leading-none">
              <span
                className="truncate text-[18px] font-bold tracking-[-0.025em]"
                style={{
                  fontFamily: "var(--font-display, 'Space Grotesk', sans-serif)",
                  color: 'var(--ink-primary)',
                }}
              >
                HIL <span style={{ color: 'var(--accent)' }}>HARNESS</span>
              </span>
              <span
                className="mt-[2px] text-[9px] font-semibold uppercase tracking-[0.18em]"
                style={{ color: 'var(--ink-muted)' }}
              >
                STUDIO
              </span>
            </div>
          </div>

          <div className="flex shrink-0 items-center gap-1.5">
            <button
              type="button"
              onClick={onOpenPalette}
              aria-label="Open Command Palette"
              title="Commands (Ctrl+K)"
              className="glass-pill inline-flex h-[44px] w-[44px] items-center justify-center rounded-full transition active:scale-95"
              style={{ color: 'var(--ink-secondary)' }}
            >
              <Search className="h-[18px] w-[18px]" strokeWidth={1.9} />
            </button>
            <button
              type="button"
              onClick={onOpenSettings}
              aria-label="Open Settings"
              title="Settings"
              className="glass-pill inline-flex h-[44px] w-[44px] items-center justify-center rounded-full transition active:scale-95"
              style={{ color: 'var(--ink-secondary)' }}
            >
              <Settings className="h-[18px] w-[18px]" strokeWidth={1.9} />
            </button>
          </div>
        </div>
      </header>

      {/* Pinned Live Status Strip: 40px, zero backdrop-filter */}
      <button
        type="button"
        onClick={() => onSelectTab('dfu')}
        className="flex h-[40px] w-full shrink-0 items-center justify-between gap-2 px-3 text-left transition active:opacity-80"
        style={{
          backgroundColor: 'var(--surface-card)',
          borderBottom: '1px solid var(--border-subtle)',
          color: 'var(--ink-primary)',
        }}
        aria-label="Live bench status — tap to open Boot"
      >
        <div className="flex min-w-0 items-center gap-2">
          <span
            className={`h-2 w-2 shrink-0 rounded-full ${isRunning || isResetting ? 'animate-pulse' : ''}`}
            style={{ backgroundColor: statusDotColor }}
          />
          <span
            className="truncate font-mono text-[11.5px] font-medium"
            style={{ color: 'var(--ink-primary)' }}
          >
            {statusStage}
          </span>
        </div>

        <div className="flex shrink-0 items-center gap-2.5">
          {isRunning && (
            <span
              className="font-doto text-[16px] font-semibold leading-none"
              style={{ color: 'var(--accent)' }}
            >
              {activePct}%
            </span>
          )}
          <span
            className="font-mono text-[11px] tabular-nums"
            style={{ color: 'var(--ink-muted)' }}
          >
            {(activeElapsedMs / 1000).toFixed(1)}s
          </span>
        </div>
      </button>

      {/* Active View: single widget at a time */}
      <main
        className={`@container flex min-h-0 flex-1 flex-col overflow-x-hidden overscroll-contain ${
          activeTab === 'uart'
            ? 'overflow-hidden p-0'
            : activeTab === 'activity'
              ? 'overflow-hidden p-2'
              : 'overflow-y-auto p-3'
        }`}
      >
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">
          {renderView(activeTab)}
        </div>
      </main>

      {/* Fixed 5-slot Bottom Tab Bar: 56px + safe-area-inset-bottom, zero backdrop-filter */}
      <nav
        aria-label="Mobile workspace navigation"
        className="mobile-bottom-nav shrink-0 pb-[env(safe-area-inset-bottom)]"
        style={{
          backgroundColor: 'var(--surface-card)',
          borderTop: '1px solid var(--border-subtle)',
        }}
      >
        <div className="grid h-[56px] w-full grid-cols-5">
          {PRIMARY_TABS.map(({ id, label, icon: Icon }) => {
            const active = activeTab === id;
            return (
              <button
                key={id}
                type="button"
                onClick={() => {
                  setToolsOpen(false);
                  onSelectTab(id);
                }}
                aria-current={active ? 'page' : undefined}
                className="relative flex min-h-[44px] min-w-[44px] flex-col items-center justify-center gap-0.5 transition active:opacity-75"
                style={{
                  color: active ? 'var(--accent)' : 'var(--ink-secondary)',
                }}
              >
                {active && (
                  <span
                    aria-hidden="true"
                    className="absolute top-0 h-[2px] w-8 rounded-full"
                    style={{ backgroundColor: 'var(--accent)' }}
                  />
                )}
                <span className="relative flex items-center justify-center">
                  <Icon className="h-[19px] w-[19px]" strokeWidth={active ? 2.1 : 1.75} />
                  {id === 'uart' && attachedCount > 0 && (
                    <span
                      className="absolute -right-2 -top-1 flex h-4 min-w-4 items-center justify-center rounded-full px-1 font-mono text-[9px] font-semibold"
                      style={{
                        backgroundColor: 'var(--accent)',
                        color: '#ffffff',
                      }}
                    >
                      {attachedCount}
                    </span>
                  )}
                </span>
                <span className="text-[10.5px] font-medium leading-none">{label}</span>
              </button>
            );
          })}

          <button
            type="button"
            onClick={() => setToolsOpen(true)}
            aria-haspopup="dialog"
            aria-expanded={toolsOpen}
            className="relative flex min-h-[44px] min-w-[44px] flex-col items-center justify-center gap-0.5 transition active:opacity-75"
            style={{
              color: isToolsActive || toolsOpen ? 'var(--accent)' : 'var(--ink-secondary)',
            }}
          >
            {(isToolsActive || toolsOpen) && (
              <span
                aria-hidden="true"
                className="absolute top-0 h-[2px] w-8 rounded-full"
                style={{ backgroundColor: 'var(--accent)' }}
              />
            )}
            <Wrench className="h-[19px] w-[19px]" strokeWidth={isToolsActive ? 2.1 : 1.75} />
            <span className="text-[10.5px] font-medium leading-none">Tools</span>
          </button>
        </div>
      </nav>

      {/* Tools Slide-Up Sheet (blur(8px) allowed strictly on overlays) */}
      {toolsOpen && (
        <div
          className="fixed inset-0 z-[95] flex items-end justify-center animate-fade-in"
          style={{ backgroundColor: 'rgba(0, 0, 0, 0.28)' }}
          onMouseDown={(e) => {
            if (e.target === e.currentTarget) setToolsOpen(false);
          }}
          role="dialog"
          aria-modal="true"
          aria-label="Workspace tools"
        >
          <div
            className="liquid-glass w-full rounded-t-[24px] px-4 pb-[calc(1rem+env(safe-area-inset-bottom))] pt-3 animate-drawer-up"
            style={{ borderBottom: 'none' }}
          >
            <div className="mb-3 flex items-center justify-between gap-2">
              <div className="min-w-0">
                <div
                  className="text-[14px] font-semibold"
                  style={{ color: 'var(--ink-primary)' }}
                >
                  Tools
                </div>
                <div
                  className="text-[11px]"
                  style={{ color: 'var(--ink-muted)' }}
                >
                  Secondary hardware interfaces
                </div>
              </div>
              <button
                type="button"
                onClick={() => setToolsOpen(false)}
                aria-label="Close tools sheet"
                className="inline-flex h-[44px] w-[44px] items-center justify-center rounded-full"
                style={{
                  backgroundColor: 'var(--surface-subtle)',
                  color: 'var(--ink-secondary)',
                }}
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="flex flex-col gap-2">
              {TOOL_ITEMS.map(({ id, label, description, icon: Icon }) => {
                const selected = activeTab === id;
                return (
                  <button
                    key={id}
                    type="button"
                    onClick={() => {
                      setToolsOpen(false);
                      onSelectTab(id);
                    }}
                    className="flex min-h-[56px] w-full items-center gap-3 rounded-2xl px-3.5 py-2.5 text-left transition active:scale-[0.99]"
                    style={{
                      backgroundColor: selected ? 'var(--accent-soft)' : 'var(--surface-subtle)',
                      border: `1px solid ${selected ? 'var(--accent)' : 'var(--border-subtle)'}`,
                      color: 'var(--ink-primary)',
                    }}
                  >
                    <span
                      className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl"
                      style={{
                        backgroundColor: selected ? 'var(--accent)' : 'var(--surface-card)',
                        color: selected ? '#ffffff' : 'var(--ink-primary)',
                      }}
                    >
                      <Icon className="h-4 w-4" strokeWidth={1.9} />
                    </span>
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-[13px] font-semibold">{label}</div>
                      <div
                        className="truncate text-[11px]"
                        style={{ color: 'var(--ink-muted)' }}
                      >
                        {description}
                      </div>
                    </div>
                  </button>
                );
              })}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
