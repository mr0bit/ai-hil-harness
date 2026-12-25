import React, { useEffect, useRef, useState } from 'react';
import {
  Maximize2,
  Minimize2,
  OctagonX,
  Plug,
  Trash2,
  Unplug,
} from 'lucide-react';

function UartPane({
  port,
  focused,
  currentLine,
  onChangeLine,
  onCommitLine,
  onHistoryNav,
  onInterrupt,
  onToggleFocus,
  onToggleAttach,
  onClear,
  onCycleEol,
  onKillBusy,
  hideFocusToggle = false,
}) {
  const [confirmClear, setConfirmClear] = useState(false);
  const [isFocused, setIsFocused] = useState(false);
  const endRef = useRef(null);
  const termRef = useRef(null);

  useEffect(() => {
    endRef.current?.scrollIntoView({ behavior: 'auto', block: 'end' });
  }, [port.logs.length, currentLine, port.attached]);

  useEffect(() => {
    if (!confirmClear) return;
    const onKey = (e) => {
      if (e.key === 'Escape') setConfirmClear(false);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [confirmClear]);

  // Auto-dismiss clear confirmation when switching ports
  useEffect(() => {
    setConfirmClear(false);
  }, [port.id]);

  const handleToggleAttach = () => {
    const nextAttached = !port.attached;
    onToggleAttach(port.id);
    if (nextAttached) {
      requestAnimationFrame(() => termRef.current?.focus());
    }
  };

  const handleKeyDown = (e) => {
    if (!port.attached) return;

    // Ctrl+C emits ^C and resets line to a fresh prompt
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'c') {
      const hasSelection = window.getSelection()?.toString();
      if (!hasSelection) {
        e.preventDefault();
        onInterrupt(port.id, currentLine);
      }
      return;
    }

    // Allow browser shortcuts like Ctrl+V (handled by onPaste), Ctrl+A, etc.
    if (e.ctrlKey || e.metaKey || e.altKey) return;

    if (e.key === 'Enter') {
      e.preventDefault();
      onCommitLine(port.id, currentLine);
      return;
    }

    if (e.key === 'Backspace') {
      e.preventDefault();
      onChangeLine(port.id, currentLine.slice(0, -1));
      return;
    }

    if (e.key === 'ArrowUp') {
      e.preventDefault();
      onHistoryNav(port.id, 'up');
      return;
    }

    if (e.key === 'ArrowDown') {
      e.preventDefault();
      onHistoryNav(port.id, 'down');
      return;
    }

    if (e.key === 'Tab') {
      e.preventDefault();
      onChangeLine(port.id, `${currentLine}  `);
      return;
    }

    if (e.key.length === 1) {
      e.preventDefault();
      onChangeLine(port.id, currentLine + e.key);
    }
  };

  const handlePaste = (e) => {
    if (!port.attached) return;
    const text = e.clipboardData?.getData('text');
    if (!text) return;
    e.preventDefault();
    const normalized = text.replace(/\r\n/g, '\n').replace(/\r/g, '\n');
    const lines = normalized.split('\n');
    if (lines.length === 1) {
      onChangeLine(port.id, currentLine + lines[0]);
      return;
    }
    // Multi-line paste: commit complete lines and leave trailing text on live line
    const first = currentLine + lines[0];
    if (first.trim()) onCommitLine(port.id, first);
    for (let i = 1; i < lines.length - 1; i += 1) {
      onCommitLine(port.id, lines[i]);
    }
    onChangeLine(port.id, lines[lines.length - 1]);
  };

  return (
    <div
      className={`glass-card relative flex h-full min-h-[160px] flex-col overflow-hidden rounded-[22px] transition ${
        port.attached ? 'ring-2 ring-[#F05832]/35' : ''
      }`}
    >
      {/* Header */}
      <div className="uart-pane-header flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-[#1C1F1B]/[0.06] px-3.5 py-2.5">
        <div className="flex min-w-0 items-center gap-2">
          <span
            className={`h-2 w-2 shrink-0 rounded-full ${
              port.attached ? 'bg-[#F05832]' : 'bg-[#6D9470]'
            }`}
          />
          <span className="font-mono text-[12.5px] font-semibold text-[#1C1F1B]">
            {port.name}
          </span>
          <span className="truncate text-[11.5px] text-[#7A7E76]">
            {port.role}
          </span>
          <span
            className={`inline-flex shrink-0 items-center rounded-full px-2 py-0.5 text-[10px] font-medium ${
              port.attached
                ? 'bg-[#FCECE7] text-[#C83D1A]'
                : 'bg-[#E6F3E4] text-[#346238]'
            }`}
          >
            {port.attached ? 'Attached' : 'Observer'}
          </span>
        </div>

        <div className="flex items-center gap-1.5">
          {/* Icon-only Connect / Disconnect */}
          <button
            type="button"
            onClick={handleToggleAttach}
            title={
              port.attached
                ? 'Disconnect (Yield COM port)'
                : 'Connect (Attach COM port)'
            }
            aria-label={
              port.attached
                ? 'Disconnect (Yield COM port)'
                : 'Connect (Attach COM port)'
            }
            className={`inline-flex h-7 w-7 items-center justify-center rounded-full transition ${
              port.attached
                ? 'btn-signal text-white'
                : 'bg-white/90 text-[#1C1F1B] shadow-xs ring-1 ring-[#1C1F1B]/[0.08] hover:bg-white'
            }`}
          >
            {port.attached ? (
              <Unplug className="h-3.5 w-3.5" strokeWidth={2} />
            ) : (
              <Plug className="h-3.5 w-3.5" strokeWidth={2} />
            )}
          </button>

          {!hideFocusToggle && (
            <button
              type="button"
              onClick={() => onToggleFocus(port.id)}
              title={focused ? 'Return to 2×2 grid' : 'Focus 1×'}
              className="inline-flex h-7 items-center gap-1 rounded-full bg-white/75 px-2.5 font-mono text-[10.5px] font-medium text-[#4D514B] transition hover:bg-white hover:text-[#1C1F1B]"
            >
              {focused ? (
                <Minimize2 className="h-3 w-3" />
              ) : (
                <Maximize2 className="h-3 w-3" />
              )}
              <span>{focused ? '2×2' : '1×'}</span>
            </button>
          )}

          <button
            type="button"
            onClick={() => onCycleEol(port.id)}
            title="Cycle line ending"
            className="h-7 rounded-full bg-white/60 px-2 font-mono text-[10px] text-[#5E625B] transition hover:bg-white"
          >
            {port.eol}
          </button>

          <button
            type="button"
            onClick={() => setConfirmClear((v) => !v)}
            title="Clear terminal buffer"
            aria-label={`Clear ${port.name} buffer`}
            className={`inline-flex h-7 w-7 items-center justify-center rounded-full transition ${
              confirmClear
                ? 'bg-[#FCECE7] text-[#C83D1A]'
                : 'bg-white/60 text-[#5E625B] hover:bg-white hover:text-[#1C1F1B]'
            }`}
          >
            <Trash2 className="h-3.5 w-3.5" />
          </button>

          <button
            type="button"
            onClick={() => onKillBusy(port.id)}
            title="Force-release port (kill external process holding COM lock, e.g. TeraTerm)"
            aria-label="Force-release busy port"
            className="inline-flex h-7 w-7 items-center justify-center rounded-full bg-white/60 text-[#7A7E76] transition hover:bg-[#FCECE7] hover:text-[#C83D1A]"
          >
            <OctagonX className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {/* Inline Liquid-Glass Clear Confirmation Bar */}
      {confirmClear && (
        <div
          role="alertdialog"
          aria-label={`Confirm clear ${port.name} buffer`}
          className="liquid-glass mx-3 mt-2.5 flex shrink-0 items-center justify-between gap-2 rounded-2xl px-3 py-2 text-[11.5px] animate-fade-in"
        >
          <span className="font-medium text-[#1C1F1B]">
            Clear <span className="font-mono font-semibold">{port.name}</span>{' '}
            buffer?
          </span>
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => setConfirmClear(false)}
              className="h-6 rounded-full bg-[#EFEFE8] px-2.5 text-[11px] font-medium text-[#4D514B] transition hover:bg-[#E4E4DC]"
            >
              Cancel
            </button>
            <button
              type="button"
              onClick={() => {
                onClear(port.id);
                setConfirmClear(false);
                requestAnimationFrame(() => termRef.current?.focus());
              }}
              className="btn-signal h-6 rounded-full px-2.5 text-[11px] font-semibold text-white"
            >
              Clear
            </button>
          </div>
        </div>
      )}

      {/* Real TeraTerm-Style Direct Interactive PTY Viewport */}
      <div
        ref={termRef}
        tabIndex={0}
        role="textbox"
        aria-label={`${port.name} interactive serial terminal`}
        aria-readonly={!port.attached}
        onFocus={() => setIsFocused(true)}
        onBlur={() => setIsFocused(false)}
        onClick={() => termRef.current?.focus()}
        onKeyDown={handleKeyDown}
        onPaste={handlePaste}
        className={`uart-terminal-viewport @container relative min-h-0 flex-1 overflow-y-auto bg-[#F8F8F3]/90 p-2.5 font-mono text-[11px] leading-[1.6] outline-none transition @md:p-3.5 @md:text-[11.5px] @md:leading-[1.65] ${
          port.attached
            ? isFocused
              ? 'cursor-text ring-2 ring-inset ring-[#F05832]/30'
              : 'cursor-text ring-1 ring-inset ring-[#F05832]/15'
            : isFocused
              ? 'cursor-default ring-1 ring-inset ring-[#1C1F1B]/15'
              : 'cursor-default'
        }`}
      >
        {port.logs.length === 0 && !port.attached ? (
          <div className="text-[#8B8F87]">
            — buffer cleared ({port.baud} 8N1) —
          </div>
        ) : (
          <div className="space-y-0.5 pb-5">
            {port.logs.map((entry, idx) => (
              <div key={idx} className="uart-log-line flex gap-0 @md:gap-3">
                <span className="hidden shrink-0 select-none text-[10px] text-[#9A9E96] @md:inline">
                  {entry.ts}
                </span>
                <span
                  className={`whitespace-pre-wrap break-all ${
                    entry.type === 'tx'
                      ? 'font-semibold text-[#E04A24]'
                      : entry.type === 'pass'
                        ? 'font-semibold text-[#346238]'
                        : entry.type === 'warn'
                          ? 'font-medium text-[#C83D1A]'
                          : entry.type === 'info'
                            ? 'text-[#6A6E66]'
                            : entry.type === 'prompt'
                              ? 'font-semibold text-[#1C1F1B]'
                              : 'text-[#2B2E2A]'
                  }`}
                >
                  {entry.type === 'tx' ? `=> ${entry.text}` : entry.text}
                </span>
              </div>
            ))}

            {/* Live Active Input Line (Inline right after prompt when Attached) */}
            {port.attached && (
              <div className="flex gap-0 @md:gap-3">
                <span className="hidden shrink-0 select-none text-[10px] text-[#F05832]/80 @md:inline">
                  live
                </span>
                <span className="whitespace-pre-wrap break-all font-semibold text-[#1C1F1B]">
                  <span className="text-[#F05832]">=&gt; </span>
                  <span>{currentLine}</span>
                  <span
                    aria-hidden="true"
                    className={`ml-[1px] inline-block h-[13px] w-[7px] translate-y-[2px] rounded-[1px] ${
                      isFocused
                        ? 'pty-caret bg-[#F05832]'
                        : 'border border-[#F05832]/70 bg-transparent'
                    }`}
                  />
                </span>
              </div>
            )}
            <div ref={endRef} />
          </div>
        )}

        {/* Subtle micro-hint in Observer mode (never an input bar!) */}
        {!port.attached && (
          <div className="pointer-events-none sticky bottom-0 flex justify-end pt-1">
            <span className="rounded-full bg-white/80 px-2.5 py-0.5 font-sans text-[10px] font-medium text-[#7A7E76] ring-1 ring-[#1C1F1B]/[0.06]">
              Read-only · Click Connect icon to interact
            </span>
          </div>
        )}
      </div>
    </div>
  );
}

export default function UartWorkspace({
  ports,
  onToggleAttach,
  onSendCommand,
  onInterrupt,
  onClear,
  onCycleEol,
  onKillBusy,
  compact = false,
}) {
  const [focusedId, setFocusedId] = useState(null);
  const [activeTabId, setActiveTabId] = useState(ports[0]?.id ?? 'COM9');
  const [lineByPort, setLineByPort] = useState({});
  const [historyByPort, setHistoryByPort] = useState({});
  const [histIdxByPort, setHistIdxByPort] = useState({});

  const handleChangeLine = (portId, next) => {
    setLineByPort((prev) => ({ ...prev, [portId]: next }));
  };

  const handleCommitLine = (portId, raw) => {
    const cmd = raw.trim();
    if (cmd.toLowerCase() === 'clear') {
      onClear(portId);
    } else {
      onSendCommand(portId, cmd);
    }
    if (cmd) {
      setHistoryByPort((prev) => {
        const existing = prev[portId] ?? [];
        if (existing[existing.length - 1] === cmd) return prev;
        return { ...prev, [portId]: [...existing.slice(-49), cmd] };
      });
    }
    setLineByPort((prev) => ({ ...prev, [portId]: '' }));
    setHistIdxByPort((prev) => ({ ...prev, [portId]: -1 }));
  };

  const handleInterrupt = (portId, raw) => {
    if (onInterrupt) {
      onInterrupt(portId, raw);
    } else {
      onSendCommand(portId, `${raw}^C`, { interrupt: true });
    }
    setLineByPort((prev) => ({ ...prev, [portId]: '' }));
    setHistIdxByPort((prev) => ({ ...prev, [portId]: -1 }));
  };

  const handleHistoryNav = (portId, direction) => {
    const hist = historyByPort[portId] ?? [];
    if (hist.length === 0) return;
    const currentIdx = histIdxByPort[portId] ?? -1;

    if (direction === 'up') {
      const nextIdx =
        currentIdx === -1 ? hist.length - 1 : Math.max(0, currentIdx - 1);
      setHistIdxByPort((prev) => ({ ...prev, [portId]: nextIdx }));
      setLineByPort((prev) => ({ ...prev, [portId]: hist[nextIdx] }));
    } else {
      if (currentIdx === -1) return;
      const nextIdx = currentIdx + 1;
      if (nextIdx >= hist.length) {
        setHistIdxByPort((prev) => ({ ...prev, [portId]: -1 }));
        setLineByPort((prev) => ({ ...prev, [portId]: '' }));
      } else {
        setHistIdxByPort((prev) => ({ ...prev, [portId]: nextIdx }));
        setLineByPort((prev) => ({ ...prev, [portId]: hist[nextIdx] }));
      }
    }
  };

  if (compact) {
    const activePort = ports.find((p) => p.id === activeTabId) ?? ports[0];
    if (!activePort) {
      return (
        <div className="flex h-full items-center justify-center p-4 font-mono text-[11.5px] text-[#8B8F87]">
          Waiting for UART interfaces from /api/status…
        </div>
      );
    }
    return (
      <div className="@container flex h-full min-h-0 min-w-0 flex-col gap-2 overflow-x-hidden animate-fade-in">
        {/* Port Tabs */}
        <div className="flex shrink-0 flex-wrap items-center gap-1.5">
          {ports.map((p) => {
            const active = p.id === activePort.id;
            return (
              <button
                key={p.id}
                type="button"
                onClick={() => setActiveTabId(p.id)}
                className={`inline-flex min-w-0 items-center gap-1.5 rounded-full px-2.5 py-1 font-mono text-[10.5px] font-medium transition @md:px-3 @md:text-[11px] ${
                  active
                    ? 'bg-[#1C1F1B] text-white shadow-sm'
                    : 'bg-white/75 text-[#4D514B] hover:bg-white'
                }`}
              >
                <span
                  className={`h-1.5 w-1.5 shrink-0 rounded-full ${
                    p.attached ? 'bg-[#F05832]' : 'bg-[#157A3D]'
                  }`}
                />
                <span className="shrink-0">{p.name}</span>
                <span className={`hidden @sm:inline ${active ? 'text-white/65' : 'text-[#8B8F87]'}`}>
                  {p.role.split(' ')[0]}
                </span>
              </button>
            );
          })}
        </div>

        {/* Single Active PTY Terminal */}
        <div className="flex min-h-0 flex-1 flex-col">
          <UartPane
            port={activePort}
            focused
            hideFocusToggle
            currentLine={lineByPort[activePort.id] ?? ''}
            onChangeLine={handleChangeLine}
            onCommitLine={handleCommitLine}
            onHistoryNav={handleHistoryNav}
            onInterrupt={handleInterrupt}
            onToggleFocus={() => {}}
            onToggleAttach={onToggleAttach}
            onClear={onClear}
            onCycleEol={onCycleEol}
            onKillBusy={onKillBusy}
          />
        </div>
      </div>
    );
  }

  const visiblePorts = focusedId
    ? ports.filter((p) => p.id === focusedId)
    : ports;

  return (
    <div className="@container h-full min-h-0 min-w-0 overflow-x-hidden animate-fade-in">
      <div
        className={`grid h-full min-h-0 min-w-0 gap-3.5 ${
          focusedId ? 'grid-cols-1' : 'grid-cols-1 @2xl:grid-cols-2'
        }`}
      >
        {visiblePorts.map((port) => (
          <UartPane
            key={port.id}
            port={port}
            focused={focusedId === port.id}
            currentLine={lineByPort[port.id] ?? ''}
            onChangeLine={handleChangeLine}
            onCommitLine={handleCommitLine}
            onHistoryNav={handleHistoryNav}
            onInterrupt={handleInterrupt}
            onToggleFocus={(id) =>
              setFocusedId((prev) => (prev === id ? null : id))
            }
            onToggleAttach={onToggleAttach}
            onClear={onClear}
            onCycleEol={onCycleEol}
            onKillBusy={onKillBusy}
          />
        ))}
      </div>
    </div>
  );
}
