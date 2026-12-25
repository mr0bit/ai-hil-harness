import React, { useEffect, useMemo, useRef, useState } from 'react';
import { CornerDownLeft, Search, X } from 'lucide-react';

export default function CommandPalette({ open, onClose, commands }) {
  const [query, setQuery] = useState('');
  const [activeIndex, setActiveIndex] = useState(0);
  const inputRef = useRef(null);
  const listRef = useRef(null);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return commands;
    return commands.filter(
      (cmd) =>
        cmd.label.toLowerCase().includes(q) ||
        (cmd.category && cmd.category.toLowerCase().includes(q)) ||
        (cmd.meta && cmd.meta.toLowerCase().includes(q))
    );
  }, [commands, query]);

  useEffect(() => {
    if (open) {
      setQuery('');
      setActiveIndex(0);
      requestAnimationFrame(() => inputRef.current?.focus());
    }
  }, [open]);

  useEffect(() => {
    setActiveIndex(0);
  }, [query]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        onClose();
      } else if (e.key === 'ArrowDown') {
        e.preventDefault();
        setActiveIndex((i) => (filtered.length ? (i + 1) % filtered.length : 0));
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        setActiveIndex((i) =>
          filtered.length ? (i - 1 + filtered.length) % filtered.length : 0
        );
      } else if (e.key === 'Enter') {
        e.preventDefault();
        const target = filtered[activeIndex];
        if (target) {
          target.run();
          onClose();
        }
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, filtered, activeIndex, onClose]);

  useEffect(() => {
    const activeEl = listRef.current?.children?.[activeIndex];
    activeEl?.scrollIntoView({ block: 'nearest' });
  }, [activeIndex]);

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-[100] flex items-start justify-center bg-[#1C1F1B]/20 px-4 pt-[13vh] backdrop-blur-[2px] animate-fade-in"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      role="dialog"
      aria-modal="true"
      aria-label="Command Palette"
    >
      <div className="floating-window-glass w-full max-w-[560px] overflow-hidden rounded-[22px]">
        {/* Search Input Row */}
        <div className="flex items-center gap-2.5 border-b border-[#1C1F1B]/[0.07] px-4 py-3">
          <Search className="h-4 w-4 shrink-0 text-[#F05832]" strokeWidth={2} />
          <input
            ref={inputRef}
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Type a command or interface… (e.g. UART, DFU, Reset, Timeline)"
            className="w-full bg-transparent text-[13.5px] text-[#1C1F1B] outline-none placeholder:text-[#8B8F87]"
          />
          <button
            type="button"
            onClick={onClose}
            className="inline-flex h-6 w-6 items-center justify-center rounded-md text-[#6E726A] transition hover:bg-[#1C1F1B]/[0.06] hover:text-[#1C1F1B]"
            aria-label="Close command palette"
          >
            <X className="h-3.5 w-3.5" />
          </button>
        </div>

        {/* Results */}
        <div ref={listRef} className="max-h-[340px] overflow-y-auto p-1.5">
          {filtered.length === 0 ? (
            <div className="px-4 py-8 text-center text-[12.5px] text-[#8B8F87]">
              No commands match &ldquo;{query}&rdquo;
            </div>
          ) : (
            filtered.map((cmd, idx) => {
              const Icon = cmd.icon;
              const active = idx === activeIndex;
              return (
                <button
                  key={cmd.id}
                  type="button"
                  onMouseEnter={() => setActiveIndex(idx)}
                  onClick={() => {
                    cmd.run();
                    onClose();
                  }}
                  className={`flex w-full items-center justify-between gap-3 rounded-xl px-3 py-2.5 text-left transition ${
                    active
                      ? 'bg-[#FCECE7]/90 text-[#1C1F1B]'
                      : 'text-[#2B2E2A] hover:bg-white/60'
                  }`}
                >
                  <div className="flex min-w-0 items-center gap-2.5">
                    {Icon && (
                      <span
                        className={`flex h-7 w-7 shrink-0 items-center justify-center rounded-lg ${
                          active
                            ? 'bg-[#F05832] text-white'
                            : 'bg-white/80 text-[#5E625B]'
                        }`}
                      >
                        <Icon className="h-3.5 w-3.5" strokeWidth={1.9} />
                      </span>
                    )}
                    <div className="min-w-0">
                      <div className="truncate text-[13px] font-medium">
                        {cmd.label}
                      </div>
                      {cmd.category && (
                        <div className="truncate text-[10.5px] text-[#7A7E76]">
                          {cmd.category}
                        </div>
                      )}
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-2">
                    {cmd.meta && (
                      <span className="rounded-full bg-white/80 px-2 py-0.5 font-mono text-[10px] text-[#5E625B]">
                        {cmd.meta}
                      </span>
                    )}
                    {active && (
                      <CornerDownLeft className="h-3.5 w-3.5 text-[#F05832]" />
                    )}
                  </div>
                </button>
              );
            })
          )}
        </div>

        {/* Footer Hints */}
        <div className="flex items-center justify-between border-t border-[#1C1F1B]/[0.06] bg-white/45 px-4 py-2 font-mono text-[10px] text-[#7A7E76]">
          <div className="flex items-center gap-3">
            <span>↑↓ navigate</span>
            <span>↵ run</span>
            <span>esc close</span>
          </div>
          <span>Ctrl+K · Ctrl+Shift+P</span>
        </div>
      </div>
    </div>
  );
}
