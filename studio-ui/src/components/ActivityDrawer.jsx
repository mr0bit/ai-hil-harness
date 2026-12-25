import React, { useMemo, useState } from 'react';
import {
  Activity,
  ChevronDown,
  ChevronUp,
  PanelBottom,
  Pin,
  Terminal,
} from 'lucide-react';

// Unambiguous execution-status-only timeline palette & relative heights
const STATUS_META = {
  ok: {
    color: '#157A3D',
    heightMini: 16,
    heightFull: 28,
    label: 'OK',
    shortLabel: 'OK',
    badgeClass: 'bg-[#E6F3E4] text-[#157A3D]',
  },
  slow: {
    color: '#D96A10',
    heightMini: 20,
    heightFull: 38,
    label: 'Slow / Live',
    shortLabel: 'Slow/Live',
    badgeClass: 'bg-[#FCECE7] text-[#B85408]',
  },
  error: {
    color: '#C82829',
    heightMini: 24,
    heightFull: 46,
    label: 'Error',
    shortLabel: 'Error',
    badgeClass: 'bg-[#FEE2E2] text-[#C82829]',
  },
};

function getStatus(evt) {
  if (evt.status === 'error' || evt.tone === 'error') return 'error';
  if (
    evt.status === 'slow' ||
    evt.status === 'warn' ||
    evt.tone === 'slow' ||
    evt.tone === 'warn' ||
    (evt.durationMs ?? 0) > 1000
  ) {
    return 'slow';
  }
  return 'ok';
}

function getSourceKind(evt) {
  const s = String(evt?.source || '').toLowerCase();
  if (s === 'uart' || s === 'uart-http') return 'uart';
  if (s === 'gui') return 'gui';
  if (s === 'mcp-http' || s === 'mcp' || s === 'ai' || s === 'agent') return 'mcp';
  const t = String(evt?.tool || '').toLowerCase();
  if (t.startsWith('uart_') || t === 'force_kill_uart_busy') return 'uart';
  return 'mcp';
}

function isGuiEvent(evt) {
  return getSourceKind(evt) === 'gui';
}

function getSourceLabel(evt) {
  const kind = getSourceKind(evt);
  if (kind === 'gui') return 'GUI';
  if (kind === 'uart') return 'UART';
  return 'MCP';
}

function getSourceBadgeClass(evt) {
  const kind = getSourceKind(evt);
  if (kind === 'gui') return 'bg-[#ECECE6] text-[#4D514B]';
  if (kind === 'uart') return 'bg-[#E5EFFC] text-[#2F5FA3]';
  return 'bg-[#FCECE7] text-[#C83D1A]';
}

function matchesSourceFilter(evt, filter) {
  if (filter === 'all') return true;
  if (filter === 'agent' || filter === 'mcp') return getSourceKind(evt) === 'mcp';
  if (filter === 'gui') return getSourceKind(evt) === 'gui';
  if (filter === 'uart') return getSourceKind(evt) === 'uart';
  return true;
}

function formatTooltip(evt) {
  const status = getStatus(evt);
  const meta = STATUS_META[status];
  const shortTs = (evt.ts ?? '').split('.')[0] || evt.ts;
  return `[${meta.label}] ${evt.tool} · ${getSourceLabel(evt)} · ${evt.durationMs}ms · ${shortTs}`;
}

function StatusLegend({ compact = false }) {
  return (
    <div
      className={`inline-flex shrink-0 items-center ${
        compact ? 'gap-2 text-[9.5px]' : 'gap-3 text-[10.5px]'
      } text-[#5E625B]`}
      aria-label="Timeline status legend"
    >
      {Object.entries(STATUS_META).map(([key, meta]) => (
        <span key={key} className="inline-flex items-center gap-1 whitespace-nowrap">
          <span
            className="inline-block h-[6px] w-[6px] shrink-0 rounded-full"
            style={{ backgroundColor: meta.color }}
          />
          {meta.shortLabel}
        </span>
      ))}
    </div>
  );
}

export function ActivityBody({
  events,
  mode,
  onSetMode,
  showHeader = false,
  onDockToBar = null,
}) {
  const [selectedId, setSelectedId] = useState(events[0]?.id ?? null);
  const [hoveredEvt, setHoveredEvt] = useState(null);
  const [sourceFilter, setSourceFilter] = useState('all');

  // Chronological oldest -> newest for left-to-right Reference #1 timeline
  const timelineBars = useMemo(() => [...events].reverse().slice(-48), [events]);

  const inspected = useMemo(() => {
    if (hoveredEvt) return hoveredEvt;
    return events.find((e) => e.id === selectedId) ?? events[0] ?? null;
  }, [events, hoveredEvt, selectedId]);

  const consoleEvents = useMemo(
    () => events.filter((e) => matchesSourceFilter(e, sourceFilter)),
    [events, sourceFilter]
  );

  return (
    <div className="@container flex h-full min-h-0 min-w-0 flex-1 flex-col gap-2.5">
      {showHeader && (
        <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-[#1C1F1B]/[0.06] pb-2">
          <div className="flex flex-wrap items-center gap-2">
            <div className="inline-flex shrink-0 rounded-full bg-[#EFEFE8]/90 p-0.5">
              <button
                type="button"
                onClick={() => onSetMode?.('timeline')}
                className={`inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[10.5px] font-medium transition ${
                  mode === 'timeline'
                    ? 'bg-[#1C1F1B] text-white'
                    : 'text-[#5E625B] hover:text-[#1C1F1B]'
                }`}
              >
                Timeline
              </button>
              <button
                type="button"
                onClick={() => onSetMode?.('console')}
                className={`inline-flex items-center gap-1 rounded-full px-2.5 py-0.5 text-[10.5px] font-medium transition ${
                  mode === 'console'
                    ? 'bg-[#1C1F1B] text-white'
                    : 'text-[#5E625B] hover:text-[#1C1F1B]'
                }`}
              >
                <Terminal className="h-3 w-3" />
                Console
              </button>
            </div>

            <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-[#E6F3E4] px-2 py-0.5 text-[9.5px] font-semibold text-[#157A3D]">
              <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-[#157A3D]" />
              Live
            </span>

            {mode === 'timeline' ? (
              <div className="hidden @md:flex">
                <StatusLegend compact />
              </div>
            ) : (
              <div className="inline-flex items-center gap-0.5 rounded-full bg-[#EFEFE8]/90 p-0.5">
                {[
                  { id: 'all', label: 'All' },
                  { id: 'mcp', label: 'MCP' },
                  { id: 'gui', label: 'GUI' },
                  { id: 'uart', label: 'UART' },
                ].map((f) => (
                  <button
                    key={f.id}
                    type="button"
                    onClick={() => setSourceFilter(f.id)}
                    className={`rounded-full px-2 py-0.5 text-[10px] font-medium transition ${
                      sourceFilter === f.id
                        ? 'bg-[#1C1F1B] text-white'
                        : 'text-[#5E625B] hover:text-[#1C1F1B]'
                    }`}
                  >
                    {f.label}
                  </button>
                ))}
              </div>
            )}
          </div>

          {onDockToBar && (
            <button
              type="button"
              onClick={onDockToBar}
              title="Dock back to bottom MCP Activity bar"
              className="inline-flex shrink-0 items-center gap-1 rounded-full bg-white/80 px-2.5 py-0.5 text-[10px] font-medium text-[#5E625B] transition hover:bg-white hover:text-[#1C1F1B]"
            >
              <PanelBottom className="h-3 w-3" />
              <span className="hidden @xs:inline">Dock bar</span>
            </button>
          )}
        </div>
      )}

      {mode === 'timeline' ? (
        <div className="flex min-h-0 flex-1 flex-col gap-2.5">
          {/* Status-Only Horizontal Segmented Bar Strip */}
          <div className="flex h-[70px] shrink-0 items-center gap-3 rounded-2xl border border-white/90 bg-[#F7F7F2]/85 px-3.5 @md:h-[74px] @md:px-4">
            <div className="flex h-full min-w-0 flex-1 items-end gap-[3px] pb-2.5 pt-2">
              {timelineBars.map((evt) => {
                const status = getStatus(evt);
                const meta = STATUS_META[status];
                const isSelected = inspected?.id === evt.id;
                const gui = isGuiEvent(evt);
                return (
                  <button
                    key={evt.id}
                    type="button"
                    onMouseEnter={() => setHoveredEvt(evt)}
                    onMouseLeave={() => setHoveredEvt(null)}
                    onClick={() => setSelectedId(evt.id)}
                    title={formatTooltip(evt)}
                    className="group relative flex flex-1 flex-col items-center justify-end focus:outline-none"
                  >
                    <span
                      className="relative flex w-full items-start justify-center rounded-[3px] pt-[3px] transition-all duration-150 group-hover:brightness-110"
                      style={{
                        height: `${meta.heightFull}px`,
                        backgroundColor: meta.color,
                        opacity: isSelected ? 1 : 0.9,
                        transform: isSelected ? 'translateY(-3px)' : 'none',
                        boxShadow: isSelected
                          ? `0 0 0 2px #fff, 0 0 0 3.5px ${meta.color}`
                          : 'none',
                      }}
                    >
                      {gui && (
                        <span
                          className="h-[5px] w-[5px] rounded-full border border-white/95 bg-transparent"
                          aria-hidden="true"
                        />
                      )}
                    </span>
                  </button>
                );
              })}
            </div>
            <div className="hidden shrink-0 flex-col items-end gap-1 border-l border-[#1C1F1B]/[0.07] pl-3 @lg:flex">
              <StatusLegend compact />
              <span className="inline-flex items-center gap-1 text-[9.5px] text-[#7A7E76]">
                <span className="inline-block h-[6px] w-[6px] rounded-full border border-[#5E625B] bg-transparent" />
                GUI call
              </span>
            </div>
          </div>

          {/* Inspected Call Detail & JSON Payload */}
          {inspected && (
            <div className="grid min-h-0 flex-1 grid-cols-1 gap-2.5 overflow-hidden @md:grid-cols-12">
              <div className="flex min-h-0 flex-col justify-between overflow-y-auto rounded-2xl border border-white/90 bg-white/75 p-3 @md:col-span-5">
                <div>
                  <div className="flex items-center justify-between gap-2">
                    <span className="truncate font-mono text-[12.5px] font-semibold text-[#1C1F1B] @md:text-[13px]">
                      {inspected.tool}
                    </span>
                    <span
                      className={`shrink-0 rounded-full px-2 py-0.5 font-mono text-[10px] font-semibold ${
                        STATUS_META[getStatus(inspected)].badgeClass
                      }`}
                    >
                      {STATUS_META[getStatus(inspected)].label}
                    </span>
                  </div>
                  <p className="mt-1.5 text-[12px] leading-snug text-[#4D514B]">
                    {inspected.summary}
                  </p>
                </div>
                <div className="mt-2 flex flex-wrap items-center gap-2 font-mono text-[10.5px] text-[#7A7E76]">
                  <span className={`inline-flex items-center gap-1 rounded-md px-2 py-0.5 font-semibold ${getSourceBadgeClass(inspected)}`}>
                    {isGuiEvent(inspected) && (
                      <span className="h-[5px] w-[5px] rounded-full border border-current" />
                    )}
                    {getSourceLabel(inspected)}
                  </span>
                  <span>{inspected.ts}</span>
                  <span>·</span>
                  <span className="font-semibold text-[#1C1F1B]">
                    {inspected.durationMs}ms
                  </span>
                </div>
              </div>

              <div className="min-h-0 overflow-auto rounded-2xl border border-white/90 bg-[#F4F4EE]/90 p-3 font-mono text-[10.5px] leading-[1.55] text-[#2B2E2A] @md:col-span-7">
                <div className="mb-1 text-[9.5px] font-semibold uppercase tracking-wider text-[#8B8F87]">
                  JSON Payload (params / result)
                </div>
                <pre className="whitespace-pre-wrap break-words">
                  {JSON.stringify(
                    { params: inspected.params, result: inspected.result },
                    null,
                    2
                  )}
                </pre>
              </div>
            </div>
          )}
        </div>
      ) : (
        /* CONSOLE MODE */
        <div className="flex min-h-0 flex-1 flex-col gap-2">
          {!showHeader && (
            <div className="flex shrink-0 items-center justify-end gap-1">
              <div className="inline-flex items-center gap-1 rounded-full bg-[#EFEFE8]/90 p-0.5">
                {[
                  { id: 'all', label: 'All' },
                  { id: 'mcp', label: 'MCP' },
                  { id: 'gui', label: 'GUI' },
                  { id: 'uart', label: 'UART' },
                ].map((f) => (
                  <button
                    key={f.id}
                    type="button"
                    onClick={() => setSourceFilter(f.id)}
                    className={`rounded-full px-2.5 py-0.5 text-[10.5px] font-medium transition ${
                      sourceFilter === f.id
                        ? 'bg-[#1C1F1B] text-white'
                        : 'text-[#5E625B] hover:text-[#1C1F1B]'
                    }`}
                  >
                    {f.label}
                  </button>
                ))}
              </div>
            </div>
          )}

          <div className="grid min-h-0 flex-1 grid-cols-1 gap-2.5 overflow-hidden @md:grid-cols-12">
            <div className="min-h-0 overflow-y-auto rounded-2xl border border-white/90 bg-[#F8F8F3]/90 p-2 font-mono text-[11px] @md:col-span-8">
              {consoleEvents.map((evt) => {
                const status = getStatus(evt);
                const meta = STATUS_META[status];
                const active = selectedId === evt.id;
                const gui = isGuiEvent(evt);
                return (
                  <button
                    key={evt.id}
                    type="button"
                    onClick={() => setSelectedId(evt.id)}
                    className={`activity-console-row flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left transition ${
                      active ? 'bg-[#FCECE7]/85' : 'hover:bg-white/75'
                    }`}
                  >
                    <span
                      className="h-2.5 w-1.5 shrink-0 rounded-[2px]"
                      style={{ backgroundColor: meta.color }}
                    />
                    <span className="hidden shrink-0 text-[10px] text-[#8B8F87] @sm:inline">
                      {evt.ts}
                    </span>
                    <span className={`inline-flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 text-[9.5px] font-semibold ${getSourceBadgeClass(evt)}`}>
                      {gui && (
                        <span className="h-[5px] w-[5px] rounded-full border border-current" />
                      )}
                      {getSourceLabel(evt)}
                    </span>
                    <span className="shrink-0 font-semibold text-[#1C1F1B]">
                      {evt.tool}
                    </span>
                    <span className="min-w-0 flex-1 truncate text-[#5E625B]">
                      {evt.summary}
                    </span>
                    <span className="shrink-0 text-[10px] text-[#6E726A]">
                      {evt.durationMs}ms
                    </span>
                  </button>
                );
              })}
            </div>

            <div className="min-h-0 overflow-auto rounded-2xl border border-white/90 bg-[#F4F4EE]/90 p-3 font-mono text-[10.5px] leading-[1.55] text-[#2B2E2A] @md:col-span-4">
              <div className="mb-1 flex items-center justify-between text-[9.5px] font-semibold uppercase tracking-wider text-[#8B8F87]">
                <span>Selected Call</span>
                {inspected && (
                  <span className="text-[#1C1F1B]">{inspected.durationMs}ms</span>
                )}
              </div>
              {inspected && (
                <pre className="whitespace-pre-wrap break-words">
                  {JSON.stringify(
                    {
                      tool: inspected.tool,
                      source: inspected.source,
                      params: inspected.params,
                      result: inspected.result,
                    },
                    null,
                    2
                  )}
                </pre>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

export default function ActivityDrawer({
  events,
  open,
  mode,
  onToggleOpen,
  onSetMode,
  onPinToGrid,
}) {
  // Chronological oldest -> newest for left-to-right Reference #1 timeline
  const timelineBars = useMemo(() => [...events].reverse().slice(-48), [events]);

  const latest = events[0];

  const openMode = (nextMode) => {
    if (open && mode === nextMode) {
      onToggleOpen(false);
    } else {
      onSetMode(nextMode);
      onToggleOpen(true);
    }
  };

  return (
    <div className="relative z-40 shrink-0">
      {/* EXPANDED OVERLAY DRAWER (never causes page scroll!) */}
      {open && (
        <div
          className="floating-window-glass absolute bottom-[calc(100%+8px)] left-0 right-0 flex h-[312px] flex-col overflow-hidden rounded-[22px] animate-drawer-up"
          role="region"
          aria-label="MCP Activity Drawer"
        >
          {/* Drawer Header */}
          <div className="activity-drawer-header flex h-10 shrink-0 items-center justify-between gap-3 border-b border-[#1C1F1B]/[0.06] bg-white/55 px-4">
            <div className="flex items-center gap-3">
              <span className="text-[12.5px] font-semibold text-[#1C1F1B]">
                {mode === 'timeline' ? 'MCP Execution Timeline' : 'Live MCP Activity Console'}
              </span>

              {mode === 'timeline' && <StatusLegend />}
            </div>

            <div className="flex items-center gap-1.5">
              {onPinToGrid && (
                <button
                  type="button"
                  onClick={onPinToGrid}
                  title="Pin MCP Activity into split grid"
                  className="inline-flex items-center gap-1 rounded-full bg-white/75 px-2.5 py-1 text-[10.5px] font-medium text-[#5E625B] transition hover:bg-white hover:text-[#1C1F1B]"
                >
                  <Pin className="h-3 w-3" />
                  Pin
                </button>
              )}
              <button
                type="button"
                onClick={() => onToggleOpen(false)}
                className="inline-flex items-center gap-1 rounded-full bg-white/75 px-2.5 py-1 text-[10.5px] font-medium text-[#5E625B] transition hover:bg-white hover:text-[#1C1F1B]"
              >
                Collapse
                <ChevronDown className="h-3 w-3" />
              </button>
            </div>
          </div>

          {/* Drawer Body */}
          <div className="activity-drawer-body flex min-h-0 flex-1 flex-col p-3">
            <ActivityBody
              events={events}
              mode={mode}
              onSetMode={onSetMode}
              showHeader={false}
            />
          </div>
        </div>
      )}

      {/* SLIM ALWAYS-VISIBLE DOCK BAR (~46px tall) */}
      <div className="mcp-dock-bar glass-card flex h-[46px] items-center justify-between gap-3 rounded-2xl px-3">
        {/* Left: Badge + Live + latest summary */}
        <button
          type="button"
          onClick={() => onToggleOpen(!open)}
          className="flex min-w-0 shrink-0 items-center gap-2.5 text-left"
        >
          <span className="mcp-dock-icon flex h-7 w-7 shrink-0 items-center justify-center rounded-lg bg-[#1C1F1B] text-white">
            <Activity className="h-3.5 w-3.5" strokeWidth={2} />
          </span>
          <span className="mcp-dock-title text-[12.5px] font-semibold text-[#1C1F1B]">
            MCP Activity
          </span>
          <span className="inline-flex items-center gap-1 rounded-full bg-[#E6F3E4] px-2 py-0.5 text-[10px] font-semibold text-[#157A3D]">
            <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-[#157A3D]" />
            Live
          </span>
          {latest && (
            <span className="hidden max-w-[190px] truncate font-mono text-[10.5px] text-[#686C64] xl:inline">
              {latest.tool} · {latest.durationMs}ms
            </span>
          )}
        </button>

        {/* Center: Mini Status-Only Segmented Bar Strip + Compact Inline Legend */}
        <div className="hidden min-w-[260px] flex-1 items-center gap-2.5 sm:flex">
          <div
            className="mcp-dock-strip flex h-[28px] min-w-[160px] flex-1 items-end gap-[2.5px] overflow-hidden rounded-lg bg-[#F5F5EE]/75 px-2.5 pb-[2px]"
            aria-label="Recent MCP events timeline bar"
          >
            {timelineBars.map((evt) => {
              const status = getStatus(evt);
              const meta = STATUS_META[status];
              const gui = isGuiEvent(evt);
              return (
                <button
                  key={evt.id}
                  type="button"
                  onClick={() => {
                    onSetMode('timeline');
                    onToggleOpen(true);
                  }}
                  title={formatTooltip(evt)}
                  className="group flex flex-1 items-end focus:outline-none"
                >
                  <span
                    className="flex w-full items-start justify-center rounded-[2px] pt-[2px] transition-all duration-150 group-hover:-translate-y-[1px] group-hover:brightness-110"
                    style={{
                      height: `${meta.heightMini}px`,
                      backgroundColor: meta.color,
                    }}
                  >
                    {gui && (
                      <span
                        className="h-[4px] w-[4px] rounded-full border border-white/95 bg-transparent"
                        aria-hidden="true"
                      />
                    )}
                  </span>
                </button>
              );
            })}
          </div>
          <div className="hidden lg:flex">
            <StatusLegend compact />
          </div>
        </div>

        {/* Right: Segmented mode pills + pin button + expand chevron */}
        <div className="flex shrink-0 items-center gap-1.5">
          <div className="inline-flex rounded-full bg-[#EFEFE8]/90 p-0.5">
            <button
              type="button"
              onClick={() => openMode('timeline')}
              className={`inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium transition ${
                open && mode === 'timeline'
                  ? 'bg-[#1C1F1B] text-white'
                  : 'text-[#5E625B] hover:text-[#1C1F1B]'
              }`}
            >
              Timeline
            </button>
            <button
              type="button"
              onClick={() => openMode('console')}
              className={`inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium transition ${
                open && mode === 'console'
                  ? 'bg-[#1C1F1B] text-white'
                  : 'text-[#5E625B] hover:text-[#1C1F1B]'
              }`}
            >
              <Terminal className="h-3 w-3" />
              Console
            </button>
          </div>

          {onPinToGrid && (
            <button
              type="button"
              onClick={onPinToGrid}
              title="Pin MCP Activity into split grid"
              aria-label="Pin MCP Activity into split grid"
              className="inline-flex h-7 w-7 items-center justify-center rounded-full bg-white/80 text-[#4D514B] transition hover:bg-white hover:text-[#1C1F1B]"
            >
              <Pin className="h-3.5 w-3.5" />
            </button>
          )}

          <button
            type="button"
            onClick={() => onToggleOpen(!open)}
            title={open ? 'Collapse drawer' : 'Expand drawer'}
            className="inline-flex h-7 w-7 items-center justify-center rounded-full bg-white/80 text-[#4D514B] transition hover:bg-white hover:text-[#1C1F1B]"
          >
            {open ? (
              <ChevronDown className="h-3.5 w-3.5" />
            ) : (
              <ChevronUp className="h-3.5 w-3.5" />
            )}
          </button>
        </div>
      </div>
    </div>
  );
}
