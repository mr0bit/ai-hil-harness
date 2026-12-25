import React, { useEffect, useMemo, useState } from 'react';
import { Clock, Code2, Search } from 'lucide-react';

const FILTERS = ['All', 'MCP', 'GUI', 'UART'];

function getSourceKind(source, tool) {
  const s = String(source || '').toLowerCase();
  if (s === 'uart' || s === 'uart-http') return 'uart';
  if (s === 'gui') return 'gui';
  if (s === 'mcp-http' || s === 'mcp' || s === 'ai' || s === 'agent') return 'mcp';
  const t = String(tool || '').toLowerCase();
  if (t.startsWith('uart_') || t === 'force_kill_uart_busy') return 'uart';
  return 'mcp';
}

function getSourceMeta(source, tool) {
  const kind = getSourceKind(source, tool);
  if (kind === 'gui') return { label: 'GUI', badgeClass: 'bg-[#ECECE6] text-[#4D514B]' };
  if (kind === 'uart') return { label: 'UART', badgeClass: 'bg-[#E5EFFC] text-[#2F5FA3]' };
  return { label: 'MCP', badgeClass: 'bg-[#FCECE7] text-[#C83D1A]' };
}

export default function TimelineWorkspace({ events, initialSelectedId = null }) {
  const [filter, setFilter] = useState('All');
  const [query, setQuery] = useState('');
  const [selectedId, setSelectedId] = useState(initialSelectedId ?? events[0]?.id ?? null);

  useEffect(() => {
    if (initialSelectedId) {
      setSelectedId(initialSelectedId);
    }
  }, [initialSelectedId]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    return events.filter((e) => {
      const kind = getSourceKind(e.source, e.tool);
      if (filter === 'MCP' && kind !== 'mcp') return false;
      if (filter === 'GUI' && kind !== 'gui') return false;
      if (filter === 'UART' && kind !== 'uart') return false;
      if (!q) return true;
      return (
        e.tool.toLowerCase().includes(q) ||
        e.summary.toLowerCase().includes(q) ||
        e.source.toLowerCase().includes(q)
      );
    });
  }, [events, filter, query]);

  const selected =
    filtered.find((e) => e.id === selectedId) ?? filtered[0] ?? null;

  return (
    <div className="grid grid-cols-1 gap-5 lg:grid-cols-12 animate-fade-in">
      {/* Master Event List */}
      <section className="glass-card flex min-h-[520px] flex-col overflow-hidden rounded-[28px] lg:col-span-7">
        {/* Filter + Search Pill Bar */}
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[#1C1F1B]/[0.06] px-5 py-3.5">
          <div className="inline-flex rounded-full p-1 glass-pill">
            {FILTERS.map((f) => (
              <button
                key={f}
                type="button"
                onClick={() => setFilter(f)}
                className={`rounded-full px-3.5 py-1 text-[11.5px] font-medium transition ${
                  filter === f
                    ? 'btn-signal text-white'
                    : 'text-[#5E625B] hover:text-[#1C1F1B]'
                }`}
              >
                {f}
              </button>
            ))}
          </div>

          <div className="relative min-w-[180px] flex-1 max-w-xs">
            <Search className="pointer-events-none absolute left-3.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-[#7A7E76]" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Filter tool or summary…"
              className="h-9 w-full rounded-full border border-white/90 bg-white/75 pl-9 pr-3.5 text-[12px] text-[#1C1F1B] outline-none transition placeholder:text-[#8B8F87] focus:border-[#F05832]/40 focus:bg-white"
            />
          </div>
        </div>

        {/* Rows */}
        <div className="flex-1 divide-y divide-[#1C1F1B]/[0.045] overflow-y-auto">
          {filtered.length === 0 ? (
            <div className="p-10 text-center text-[13px] text-[#8B8F87]">
              No MCP tool events match your filter.
            </div>
          ) : (
            filtered.map((evt) => {
              const active = selected?.id === evt.id;
              const sourceMeta = getSourceMeta(evt.source, evt.tool);
              return (
                <button
                  key={evt.id}
                  type="button"
                  onClick={() => setSelectedId(evt.id)}
                  className={`flex w-full items-start justify-between gap-3 px-5 py-3.5 text-left transition ${
                    active ? 'bg-[#FCECE7]/65' : 'hover:bg-white/55'
                  }`}
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span
                        className={`inline-flex items-center rounded-full px-2.5 py-0.5 font-mono text-[10px] font-semibold ${sourceMeta.badgeClass}`}
                      >
                        {sourceMeta.label}
                      </span>
                      <span className="font-mono text-[12.5px] font-semibold text-[#1C1F1B]">
                        {evt.tool}
                      </span>
                    </div>
                    <p className="mt-1 truncate text-[12.5px] text-[#5E625B]">
                      {evt.summary}
                    </p>
                  </div>

                  <div className="shrink-0 text-right font-mono">
                    <div className="text-[10.5px] text-[#8B8F87]">{evt.ts}</div>
                    <div className="mt-1 inline-flex items-center gap-1 rounded-full bg-white/80 px-2 py-0.5 text-[10px] text-[#5E625B]">
                      <Clock className="h-2.5 w-2.5" />
                      {evt.durationMs >= 1000
                        ? `${(evt.durationMs / 1000).toFixed(1)} s`
                        : `${evt.durationMs} ms`}
                    </div>
                  </div>
                </button>
              );
            })
          )}
        </div>
      </section>

      {/* JSON Inspector Panel */}
      <section className="glass-card flex min-h-[520px] flex-col overflow-hidden rounded-[28px] lg:col-span-5">
        <div className="flex items-center justify-between border-b border-[#1C1F1B]/[0.06] px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <div className="flex h-7 w-7 items-center justify-center rounded-xl bg-[#2B2E2A] text-white">
              <Code2 className="h-3.5 w-3.5" />
            </div>
            <h3 className="text-[14px] font-medium text-[#1C1F1B]">
              MCP Call Inspector
            </h3>
          </div>
          {selected && (
            <span className="rounded-full bg-[#E6F3E4] px-2.5 py-0.5 font-mono text-[10.5px] font-semibold text-[#346238]">
              200 OK
            </span>
          )}
        </div>

        {selected ? (
          <div className="flex-1 space-y-4 overflow-y-auto p-5">
            <div>
              <div className="font-mono text-[14px] font-semibold text-[#1C1F1B]">
                {selected.tool}
              </div>
              <p className="mt-0.5 text-[12.5px] text-[#5E625B]">
                {selected.summary}
              </p>
              <div className="mt-2.5 flex flex-wrap gap-2 font-mono text-[10.5px] text-[#7A7E76]">
                <span className="rounded-full bg-white/75 px-2.5 py-0.5">id: {selected.id}</span>
                <span className="rounded-full bg-white/75 px-2.5 py-0.5">source: {selected.source}</span>
                <span className="rounded-full bg-white/75 px-2.5 py-0.5">
                  {selected.durationMs >= 1000
                    ? `${(selected.durationMs / 1000).toFixed(2)} s`
                    : `${selected.durationMs} ms`}
                </span>
              </div>
            </div>

            <div>
              <div className="mb-1.5 font-mono text-[10.5px] font-semibold uppercase tracking-wider text-[#7A7E76]">
                Request Params
              </div>
              <pre className="overflow-x-auto rounded-[18px] border border-white/85 bg-[#F8F8F3] p-4 font-mono text-[11px] leading-relaxed text-[#2B2E2A]">
                {JSON.stringify(selected.params, null, 2)}
              </pre>
            </div>

            <div>
              <div className="mb-1.5 font-mono text-[10.5px] font-semibold uppercase tracking-wider text-[#7A7E76]">
                Response Payload
              </div>
              <pre className="overflow-x-auto rounded-[18px] border border-white/85 bg-[#F4F8F3] p-4 font-mono text-[11px] leading-relaxed text-[#346238]">
                {JSON.stringify(selected.result, null, 2)}
              </pre>
            </div>
          </div>
        ) : (
          <div className="flex flex-1 items-center justify-center p-8 text-[13px] text-[#8B8F87]">
            Select a tool call to inspect its JSON payload.
          </div>
        )}
      </section>
    </div>
  );
}
