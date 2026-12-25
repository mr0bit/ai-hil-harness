import React, { useMemo, useState } from 'react';
import {
  Activity,
  ArrowRight,
  ArrowUpRight,
  Cpu,
  Radio,
  RotateCcw,
  Sparkles,
  Terminal,
  Usb,
  Waves,
} from 'lucide-react';

/**
 * Signature Flowos Dot-Matrix Column Chart
 */
function DotMatrixChart({ columns }) {
  const maxDots = 9;
  return (
    <div className="flex items-end justify-between gap-2 pt-3">
      {columns.map((col) => (
        <div key={col.label} className="flex flex-1 flex-col items-center gap-2">
          <div className="flex flex-col-reverse items-center gap-[4px]">
            {Array.from({ length: maxDots }).map((_, idx) => {
              const lit = idx < col.level;
              const isPeak = lit && idx === col.level - 1;
              return (
                <span
                  key={idx}
                  className="h-[5px] w-[5px] rounded-full transition-all duration-300"
                  style={{
                    backgroundColor: !lit
                      ? 'rgba(28, 31, 27, 0.08)'
                      : col.accent === 'orange'
                        ? isPeak
                          ? '#F05832'
                          : '#3A3E38'
                        : col.accent === 'sage'
                          ? isPeak
                            ? '#6D9470'
                            : '#4B524A'
                          : '#2E322D',
                    opacity: lit ? 0.52 + (idx / maxDots) * 0.48 : 1,
                  }}
                />
              );
            })}
          </div>
          <span className="font-mono text-[10px] font-medium text-[#7B7F77]">
            {col.label}
          </span>
        </div>
      ))}
    </div>
  );
}

function getToolVisual(tool = '') {
  const t = tool.toLowerCase();
  if (t.includes('dfu') || t.includes('boot')) {
    return { Icon: Usb, tileBg: '#FCECE7', iconColor: '#E04A24' };
  }
  if (t.includes('reset') || t.includes('pulse')) {
    return { Icon: RotateCcw, tileBg: '#FCECE7', iconColor: '#E04A24' };
  }
  if (t.includes('i2c') || t.includes('logic')) {
    return { Icon: Waves, tileBg: '#E5EFFC', iconColor: '#2F5FA3' };
  }
  return { Icon: Terminal, tileBg: '#E6F3E4', iconColor: '#346238' };
}

function formatDuration(ms) {
  if (ms >= 1000) return `${(ms / 1000).toFixed(1)} s`;
  return `${ms} ms`;
}

function isAgentEvent(source) {
  return source === 'mcp-http' || source === 'AI';
}

export default function RailsCard({
  ports,
  activeSignal,
  dfuState,
  events = [],
  onNavigate,
  onSelectEvent,
  onQuickDfu,
}) {
  const [sourceFilter, setSourceFilter] = useState('All');

  const isDfuRunning = dfuState?.running;
  const com9Msgs = ports?.[0]?.logs?.length ?? 7;

  const visibleEvents = useMemo(() => {
    const filtered = events.filter((evt) => {
      if (sourceFilter === 'AI Agent') return isAgentEvent(evt.source);
      if (sourceFilter === 'GUI') return !isAgentEvent(evt.source);
      return true;
    });
    return filtered.slice(0, 6);
  }, [events, sourceFilter]);

  const statusMeta = (status) => {
    if (status === 'running') {
      return { label: 'Running', cls: 'bg-[#FCECE7] text-[#C83D1A] animate-pulse' };
    }
    if (status === 'error') {
      return { label: 'Error', cls: 'bg-[#FEE2E2] text-[#B91C1C]' };
    }
    return { label: 'Done', cls: 'bg-[#E6F3E4] text-[#346238]' };
  };

  const chartColumns = useMemo(
    () => [
      { label: 'COM9', level: Math.min(9, 4 + Math.floor(com9Msgs / 3)), accent: 'sage' },
      { label: 'COM10', level: 5, accent: 'dark' },
      { label: 'COM11', level: 4, accent: 'dark' },
      { label: 'DFU', level: isDfuRunning ? Math.max(2, Math.round((dfuState.progress / 100) * 9)) : 7, accent: 'orange' },
      { label: 'D2', level: activeSignal === 'warm' ? 9 : 6, accent: 'orange' },
      { label: 'I2C', level: 8, accent: 'sage' },
    ],
    [activeSignal, com9Msgs, dfuState?.progress, isDfuRunning]
  );

  const bigMetric = isDfuRunning ? `${dfuState.progress}%` : `${242 + events.length}`;
  const bigLabel = isDfuRunning ? 'DFU Transfer' : 'Boot & Packets';

  return (
    <div className="grid grid-cols-1 gap-5 lg:grid-cols-12">
      {/* LEFT WIDE CARD (~66%): Live MCP Agent Activity */}
      <section className="glass-card flex flex-col rounded-[28px] p-5 sm:p-6 lg:col-span-8">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-3">
            <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-[#2B2E2A] text-white shadow-sm">
              <Sparkles className="h-4 w-4" strokeWidth={1.8} />
            </div>
            <div className="flex items-center gap-2.5">
              <h2 className="text-[16px] font-medium tracking-[-0.015em] text-[#1C1F1B]">
                MCP Agent Activity
              </h2>
              <span className="inline-flex items-center gap-1.5 rounded-full bg-[#E6F3E4] px-2.5 py-0.5 text-[10.5px] font-semibold text-[#346238]">
                <span className="h-1.5 w-1.5 rounded-full bg-[#557D58] animate-pulse" />
                Live
              </span>
            </div>
          </div>

          <div className="flex items-center gap-2">
            {/* Rounded Pill Source Filter: All | AI Agent | GUI */}
            <div className="inline-flex items-center rounded-full border border-white/90 bg-white/70 p-0.5 shadow-xs">
              {['All', 'AI Agent', 'GUI'].map((opt) => (
                <button
                  key={opt}
                  type="button"
                  onClick={() => setSourceFilter(opt)}
                  className={`h-8 rounded-full px-3 text-[11.5px] font-medium transition ${
                    sourceFilter === opt
                      ? 'bg-[#1C1F1B] text-white shadow-xs'
                      : 'text-[#5E625B] hover:text-[#1C1F1B]'
                  }`}
                >
                  {opt}
                </button>
              ))}
            </div>

            <button
              type="button"
              onClick={() => onNavigate('timeline')}
              title="Open full Timeline inspector"
              className="flex h-9 w-9 items-center justify-center rounded-full border border-white/90 bg-white/70 text-[#4D514B] shadow-xs transition hover:bg-white hover:text-[#1C1F1B]"
            >
              <ArrowUpRight className="h-3.5 w-3.5" strokeWidth={1.9} />
            </button>
          </div>
        </div>

        {/* Clean Borderless MCP Event Table */}
        <div className="mt-4 overflow-x-auto">
          <table className="w-full min-w-[540px] text-left">
            <thead>
              <tr className="text-[11.5px] font-normal text-[#8B8F87]">
                <th className="pb-2.5 pl-1 font-normal">Action</th>
                <th className="pb-2.5 font-normal">Source</th>
                <th className="pb-2.5 font-normal">Duration</th>
                <th className="pb-2.5 pr-1 text-right font-normal">Status</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[#1C1F1B]/[0.045]">
              {visibleEvents.length === 0 ? (
                <tr>
                  <td colSpan={4} className="py-8 text-center text-[12.5px] text-[#8B8F87]">
                    No {sourceFilter} events logged yet.
                  </td>
                </tr>
              ) : (
                visibleEvents.map((evt) => {
                  const { Icon, tileBg, iconColor } = getToolVisual(evt.tool);
                  const isAgent = isAgentEvent(evt.source);
                  const st = statusMeta(evt.status);
                  const tickRatio = Math.min(10, Math.max(2, Math.round(Math.log10((evt.durationMs || 10) + 10) * 3)));

                  return (
                    <tr
                      key={evt.id}
                      onClick={() => {
                        if (onSelectEvent) {
                          onSelectEvent(evt.id);
                        } else {
                          onNavigate('timeline');
                        }
                      }}
                      className="group cursor-pointer transition-colors hover:bg-white/55"
                    >
                      <td className="py-2.5 pl-1">
                        <div className="flex items-center gap-3">
                          <div
                            className="flex h-[38px] w-[38px] shrink-0 items-center justify-center rounded-[13px] transition-transform duration-150 group-hover:scale-105"
                            style={{ backgroundColor: tileBg }}
                          >
                            <Icon
                              className="h-[17px] w-[17px]"
                              style={{ color: iconColor }}
                              strokeWidth={1.85}
                            />
                          </div>
                          <div className="min-w-0 max-w-[260px]">
                            <div className="truncate font-mono text-[12.5px] font-semibold text-[#1C1F1B]">
                              {evt.tool}
                            </div>
                            <div className="truncate text-[11.5px] text-[#7A7E76]">
                              {evt.summary}
                            </div>
                          </div>
                        </div>
                      </td>

                      <td className="py-2.5">
                        <div className="flex flex-col items-start gap-0.5">
                          <span
                            className={`inline-flex items-center rounded-full px-2.5 py-0.5 text-[10.5px] font-semibold ${
                              isAgent
                                ? 'bg-[#FCECE7] text-[#C83D1A]'
                                : 'bg-[#ECECE6] text-[#4D514B]'
                            }`}
                          >
                            {isAgent ? 'AI Agent' : 'GUI'}
                          </span>
                          <span className="pl-1 font-mono text-[10px] text-[#8B8F87]">
                            {evt.ts}
                          </span>
                        </div>
                      </td>

                      <td className="py-2.5">
                        <div className="inline-flex items-center gap-2">
                          <span className="w-12 font-mono text-[12px] font-medium tabular-nums text-[#1C1F1B]">
                            {formatDuration(evt.durationMs)}
                          </span>
                          <div className="hidden items-center gap-[2px] sm:inline-flex" aria-hidden="true">
                            {Array.from({ length: 10 }).map((_, i) => (
                              <span
                                key={i}
                                className="h-[11px] w-[2px] rounded-full"
                                style={{
                                  backgroundColor:
                                    i < tickRatio
                                      ? isAgent
                                        ? '#F05832'
                                        : '#6D9470'
                                      : 'rgba(28,31,27,0.1)',
                                }}
                              />
                            ))}
                          </div>
                        </div>
                      </td>

                      <td className="py-2.5 pr-1 text-right">
                        <span
                          className={`inline-flex items-center rounded-full px-3 py-1 text-[11px] font-semibold ${st.cls}`}
                        >
                          {st.label}
                        </span>
                      </td>
                    </tr>
                  );
                })
              )}
            </tbody>
          </table>
        </div>
      </section>

      {/* RIGHT NARROW CARD (~34%): Boot & Activity Dot-Matrix KPI */}
      <section className="glass-card flex flex-col justify-between rounded-[28px] p-5 sm:p-6 lg:col-span-4">
        <div>
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2.5">
              <div className="flex h-8 w-8 items-center justify-center rounded-xl bg-[#2B2E2A] text-white shadow-sm">
                {isDfuRunning ? (
                  <Activity className="h-4 w-4" strokeWidth={1.8} />
                ) : (
                  <Cpu className="h-4 w-4" strokeWidth={1.8} />
                )}
              </div>
              <span className="text-[15px] font-medium tracking-[-0.015em] text-[#1C1F1B]">
                {bigLabel}
              </span>
            </div>
            <span className="inline-flex items-center gap-1 rounded-full bg-[#E6F3E4] px-2.5 py-0.5 text-[10.5px] font-medium text-[#346238]">
              <Radio className="h-2.5 w-2.5" />
              Live
            </span>
          </div>

          {/* Signature Huge Dot-Matrix Numeral */}
          <div className="mt-4 flex items-baseline justify-between gap-2">
            <div className="font-doto text-[56px] font-semibold leading-none tracking-[-0.03em] text-[#1C1F1B]">
              {bigMetric}
            </div>
            <button
              type="button"
              onClick={onQuickDfu}
              className="rounded-full bg-[#FCECE7] px-3 py-1 text-[11px] font-semibold text-[#C83D1A] transition hover:bg-[#F05832] hover:text-white"
            >
              {isDfuRunning ? 'Running…' : 'Simulate DFU'}
            </button>
          </div>

          {/* Signature Dot-Matrix Column Chart */}
          <div className="mt-2">
            <DotMatrixChart columns={chartColumns} />
          </div>
        </div>

        <button
          type="button"
          onClick={() => onNavigate('boot')}
          className="mt-5 inline-flex h-10 w-full items-center justify-center gap-2 rounded-full border border-white/90 bg-white/75 text-[12.5px] font-medium text-[#1C1F1B] shadow-xs transition hover:bg-[#1C1F1B] hover:text-white"
        >
          <span>Open Boot Studio</span>
          <ArrowRight className="h-3.5 w-3.5" />
        </button>
      </section>
    </div>
  );
}
