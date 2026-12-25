import React, { useEffect } from 'react';
import {
  Check,
  Layers,
  Minus,
  Pin,
  PinOff,
  Plus,
  RotateCcw,
  Settings,
  X,
} from 'lucide-react';
import { THEMES } from '../data/themes';

function ToggleRow({ label, description, checked, onChange }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      onClick={() => onChange(!checked)}
      className="settings-row flex w-full items-center justify-between gap-3 rounded-xl px-2.5 py-2 text-left transition"
    >
      <div className="min-w-0">
        <div
          className="settings-row-label truncate text-[12px] font-medium"
          style={{ color: 'var(--ink-primary)' }}
        >
          {label}
        </div>
        {description && (
          <div
            className="settings-row-desc truncate text-[10px]"
            style={{ color: 'var(--ink-muted)' }}
          >
            {description}
          </div>
        )}
      </div>
      <span
        aria-hidden="true"
        className="relative inline-flex h-[18px] w-[32px] shrink-0 items-center rounded-full transition-colors duration-150"
        style={{
          backgroundColor: checked ? 'var(--accent)' : 'var(--border-strong)',
        }}
      >
        <span
          className="inline-block h-[14px] w-[14px] rounded-full bg-white shadow-sm transition-transform duration-150"
          style={{
            transform: checked ? 'translateX(16px)' : 'translateX(2px)',
          }}
        />
      </span>
    </button>
  );
}

const SHORTCUTS = [
  { keys: 'Ctrl+K', label: 'Command Palette' },
  { keys: 'Ctrl+Shift+P', label: 'Actions' },
  { keys: 'Ctrl+± / 0', label: 'Zoom UI' },
  { keys: 'Esc', label: 'Close overlays' },
];

export default function SettingsSidebar({
  open,
  pinned,
  themeId,
  compactMode,
  zoom = 100,
  confirmColdReset,
  floatingCount = 0,
  onTogglePin,
  onClose,
  onSelectTheme,
  onResetLayout,
  onCloseFloating,
  onToggleCompactMode,
  onToggleConfirmColdReset,
  onZoomIn,
  onZoomOut,
  onZoomReset,
}) {
  // Close overlay drawer on Escape (leave pinned sidebar open)
  useEffect(() => {
    if (!open || pinned) return;
    const onKeyDown = (e) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        onClose?.();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, pinned, onClose]);

  if (!open && !pinned) return null;

  const content = (
    <div className="flex h-full min-h-0 flex-col">
      {/* Header */}
      <div
        className="settings-header flex shrink-0 items-center justify-between gap-2 px-4 py-3"
        style={{ borderBottom: '1px solid var(--border-subtle)' }}
      >
        <div className="flex min-w-0 items-center gap-2">
          <span
            className="flex h-6 w-6 shrink-0 items-center justify-center rounded-lg"
            style={{
              backgroundColor: 'var(--accent-soft)',
              color: 'var(--accent)',
            }}
          >
            <Settings className="h-3.5 w-3.5" strokeWidth={2} />
          </span>
          <h2
            className="truncate text-[13.5px] font-semibold tracking-[-0.01em]"
            style={{ color: 'var(--ink-primary)' }}
          >
            Settings
          </h2>
        </div>

        <div className="flex shrink-0 items-center gap-1">
          <button
            type="button"
            onClick={onTogglePin}
            title={pinned ? 'Unpin to overlay drawer' : 'Pin sidebar beside bench'}
            aria-label={pinned ? 'Unpin settings sidebar' : 'Pin settings sidebar'}
            className="inline-flex h-7 items-center gap-1 rounded-full px-2.5 text-[11px] font-medium transition"
            style={
              pinned
                ? {
                    backgroundColor: 'var(--accent-soft)',
                    color: 'var(--accent)',
                  }
                : {
                    backgroundColor: 'var(--surface-subtle)',
                    color: 'var(--ink-secondary)',
                  }
            }
          >
            {pinned ? (
              <>
                <PinOff className="h-3 w-3" strokeWidth={2} />
                <span>Unpin</span>
              </>
            ) : (
              <>
                <Pin className="h-3 w-3" strokeWidth={2} />
                <span>Pin</span>
              </>
            )}
          </button>

          <button
            type="button"
            onClick={onClose}
            title="Close Settings"
            aria-label="Close Settings"
            className="settings-icon-btn inline-flex h-7 w-7 items-center justify-center rounded-full transition"
            style={{ color: 'var(--ink-secondary)' }}
          >
            <X className="h-3.5 w-3.5" strokeWidth={2} />
          </button>
        </div>
      </div>

      {/* Scrollable Body */}
      <div className="settings-body flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-3.5 py-3.5">
        {/* SECTION: THEME */}
        <section className="flex flex-col gap-2">
          <div className="flex items-center justify-between px-0.5">
            <span
              className="font-mono text-[10px] font-semibold uppercase tracking-wider"
              style={{ color: 'var(--ink-muted)' }}
            >
              Theme
            </span>
            <span
              className="font-mono text-[9.5px]"
              style={{ color: 'var(--ink-muted)' }}
            >
              0ms live swap
            </span>
          </div>

          <div className="grid grid-cols-2 gap-2">
            {THEMES.map((theme) => {
              const active = theme.id === themeId;
              const s = theme.swatch;
              return (
                <button
                  key={theme.id}
                  type="button"
                  onClick={() => onSelectTheme?.(theme.id)}
                  aria-pressed={active}
                  title={theme.fullName}
                  className="group relative flex flex-col gap-1.5 rounded-2xl p-2 text-left transition active:scale-[0.98]"
                  style={{
                    backgroundColor: active
                      ? 'var(--accent-soft)'
                      : 'var(--surface-subtle)',
                    border: active
                      ? '1.5px solid var(--accent)'
                      : '1px solid var(--border-subtle)',
                    boxShadow: active ? 'var(--accent-shadow)' : 'none',
                  }}
                >
                  {/* Mini-swatch preview */}
                  <div
                    className="relative flex h-[48px] w-full flex-col justify-between overflow-hidden rounded-xl p-1.5"
                    style={{
                      backgroundColor: s.canvas,
                      border: `1px solid ${s.border}`,
                    }}
                  >
                    {/* Tiny top bar dots */}
                    <div className="flex items-center justify-between">
                      <span
                        className="h-1.5 w-1.5 rounded-full"
                        style={{ backgroundColor: s.accent }}
                      />
                      <div className="flex items-center gap-0.5">
                        <span
                          className="h-1 w-3 rounded-full"
                          style={{ backgroundColor: s.muted, opacity: 0.45 }}
                        />
                        <span
                          className="h-1 w-1 rounded-full"
                          style={{ backgroundColor: s.ok }}
                        />
                      </div>
                    </div>

                    {/* Tiny card + sidebar blocks */}
                    <div className="flex flex-1 items-end gap-1 pt-1">
                      <div
                        className="h-[22px] flex-1 rounded-md"
                        style={{
                          backgroundColor: s.card,
                          border: `1px solid ${s.border}`,
                        }}
                      />
                      <div
                        className="flex h-[22px] w-[18px] flex-col justify-end gap-0.5 rounded-md p-0.5"
                        style={{
                          backgroundColor: s.card,
                          border: `1px solid ${s.border}`,
                        }}
                      >
                        <span
                          className="h-1 w-full rounded-sm"
                          style={{ backgroundColor: s.accent }}
                        />
                        <span
                          className="h-1 w-2/3 rounded-sm"
                          style={{ backgroundColor: s.ok }}
                        />
                      </div>
                    </div>

                    {/* Active checkmark badge */}
                    {active && (
                      <span
                        className="absolute right-1 top-1 flex h-4 w-4 items-center justify-center rounded-full text-white shadow-sm"
                        style={{ backgroundColor: 'var(--accent)' }}
                      >
                        <Check className="h-2.5 w-2.5" strokeWidth={3} />
                      </span>
                    )}
                  </div>

                  {/* Theme name */}
                  <div className="flex items-center justify-between gap-1 px-0.5">
                    <span
                      className="truncate text-[11.5px] font-semibold"
                      style={{ color: 'var(--ink-primary)' }}
                    >
                      {theme.name}
                    </span>
                    <span
                      className="h-2 w-2 shrink-0 rounded-full"
                      style={{ backgroundColor: s.accent }}
                    />
                  </div>
                </button>
              );
            })}
          </div>
        </section>

        {/* SECTION: WORKSPACE */}
        <section
          className="flex flex-col gap-2 pt-3"
          style={{ borderTop: '1px solid var(--border-subtle)' }}
        >
          <span
            className="px-0.5 font-mono text-[10px] font-semibold uppercase tracking-wider"
            style={{ color: 'var(--ink-muted)' }}
          >
            Workspace
          </span>

          <div className="flex flex-col gap-1.5">
            <button
              type="button"
              onClick={onResetLayout}
              className="settings-action-btn flex w-full items-center gap-2.5 rounded-xl px-3 py-2 text-left text-[12px] font-medium transition active:scale-[0.99]"
              style={{
                backgroundColor: 'var(--surface-subtle)',
                border: '1px solid var(--border-subtle)',
                color: 'var(--ink-primary)',
              }}
            >
              <RotateCcw
                className="h-3.5 w-3.5 shrink-0"
                style={{ color: 'var(--accent)' }}
                strokeWidth={2}
              />
              <span className="truncate">Reset Bench Layout</span>
            </button>

            <button
              type="button"
              onClick={onCloseFloating}
              className="settings-action-btn flex w-full items-center justify-between gap-2 rounded-xl px-3 py-2 text-left text-[12px] font-medium transition active:scale-[0.99]"
              style={{
                backgroundColor: 'var(--surface-subtle)',
                border: '1px solid var(--border-subtle)',
                color: 'var(--ink-primary)',
              }}
            >
              <span className="flex min-w-0 items-center gap-2.5">
                <Layers
                  className="h-3.5 w-3.5 shrink-0"
                  style={{ color: 'var(--ink-secondary)' }}
                  strokeWidth={2}
                />
                <span className="truncate">Close Floating Windows</span>
              </span>
              {floatingCount > 0 && (
                <span
                  className="shrink-0 rounded-full px-1.5 py-0.5 font-mono text-[9.5px] font-semibold"
                  style={{
                    backgroundColor: 'var(--accent-soft)',
                    color: 'var(--accent)',
                  }}
                >
                  {floatingCount}
                </span>
              )}
            </button>
          </div>

          <div
            className="mt-1 flex flex-col gap-0.5 rounded-xl p-1"
            style={{
              backgroundColor: 'var(--surface-subtle)',
              border: '1px solid var(--border-subtle)',
            }}
          >
            <ToggleRow
              label="Compact Mode"
              description="Reclaim padding, bar height & type"
              checked={compactMode}
              onChange={onToggleCompactMode}
            />
            <ToggleRow
              label="Confirm Cold Reset"
              description="Double-click safety on D3 PORz"
              checked={confirmColdReset}
              onChange={onToggleConfirmColdReset}
            />
          </div>

          {/* Zoom Pill Stepper */}
          <div
            className="mt-1 flex items-center justify-between gap-2 rounded-xl px-2.5 py-2"
            style={{
              backgroundColor: 'var(--surface-subtle)',
              border: '1px solid var(--border-subtle)',
            }}
          >
            <div className="min-w-0">
              <div
                className="settings-row-label truncate text-[12px] font-medium"
                style={{ color: 'var(--ink-primary)' }}
              >
                Zoom
              </div>
              <div
                className="settings-row-desc truncate text-[10px]"
                style={{ color: 'var(--ink-muted)' }}
              >
                70% – 150% viewport scale
              </div>
            </div>

            <div
              className="inline-flex shrink-0 items-center rounded-full p-0.5"
              style={{
                backgroundColor: 'var(--surface-input)',
                border: '1px solid var(--border-subtle)',
              }}
            >
              <button
                type="button"
                onClick={onZoomOut}
                disabled={zoom <= 70}
                title="Zoom Out (Ctrl+-)"
                aria-label="Zoom out"
                className="settings-icon-btn inline-flex h-6 w-6 items-center justify-center rounded-full transition disabled:opacity-35"
                style={{ color: 'var(--ink-secondary)' }}
              >
                <Minus className="h-3 w-3" strokeWidth={2.2} />
              </button>
              <button
                type="button"
                onClick={onZoomReset}
                title="Reset Zoom to 100% (Ctrl+0)"
                aria-label={`Reset zoom from ${zoom}% to 100%`}
                className="min-w-[44px] rounded-full px-1.5 py-0.5 font-mono text-[10.5px] font-semibold transition hover:opacity-80"
                style={{
                  color: zoom === 100 ? 'var(--ink-primary)' : 'var(--accent)',
                }}
              >
                {zoom}%
              </button>
              <button
                type="button"
                onClick={onZoomIn}
                disabled={zoom >= 150}
                title="Zoom In (Ctrl++)"
                aria-label="Zoom in"
                className="settings-icon-btn inline-flex h-6 w-6 items-center justify-center rounded-full transition disabled:opacity-35"
                style={{ color: 'var(--ink-secondary)' }}
              >
                <Plus className="h-3 w-3" strokeWidth={2.2} />
              </button>
            </div>
          </div>
        </section>

        {/* SECTION: SHORTCUTS */}
        <section
          className="mt-auto flex flex-col gap-1.5 pt-3"
          style={{ borderTop: '1px solid var(--border-subtle)' }}
        >
          <span
            className="px-0.5 font-mono text-[10px] font-semibold uppercase tracking-wider"
            style={{ color: 'var(--ink-muted)' }}
          >
            Shortcuts
          </span>

          <div className="flex flex-col gap-1">
            {SHORTCUTS.map((sc) => (
              <div
                key={sc.keys}
                className="flex items-center justify-between gap-2 rounded-lg px-2 py-1.5"
                style={{ backgroundColor: 'var(--surface-subtle)' }}
              >
                <span
                  className="text-[11px]"
                  style={{ color: 'var(--ink-secondary)' }}
                >
                  {sc.label}
                </span>
                <kbd
                  className="shrink-0 rounded-md px-1.5 py-0.5 font-mono text-[9.5px] font-semibold"
                  style={{
                    backgroundColor: 'var(--surface-input)',
                    border: '1px solid var(--border-subtle)',
                    color: 'var(--ink-primary)',
                  }}
                >
                  {sc.keys}
                </kbd>
              </div>
            ))}
          </div>
        </section>
      </div>
    </div>
  );

  // Mode 1: Pinned docked sidebar (zero overlap, static card -> zero backdrop-filter for 120fps)
  if (pinned) {
    return (
      <aside
        aria-label="Settings Sidebar"
        className="glass-card settings-sidebar-pinned flex h-full min-h-0 w-[290px] shrink-0 flex-col overflow-hidden rounded-[26px]"
      >
        {content}
      </aside>
    );
  }

  // Mode 2: Unpinned overlay drawer (blur(8px) overlay only)
  return (
    <aside
      aria-label="Settings Drawer"
      className="floating-window-glass settings-drawer-enter fixed bottom-3 right-5 top-[64px] z-[85] flex w-[300px] flex-col overflow-hidden rounded-[26px] lg:right-6"
    >
      {content}
    </aside>
  );
}
