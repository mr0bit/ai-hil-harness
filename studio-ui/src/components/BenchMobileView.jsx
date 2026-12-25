import React, { useEffect, useState } from 'react';
import { Power, RotateCcw, Terminal } from 'lucide-react';
import BenchTwinCanvas from './BenchTwinCanvas';

export default function BenchMobileView({
  boardInfo,
  ports = [],
  activeSignal,
  activeCores = [],
  dfuState,
  helloState,
  confirmColdReset = true,
  onTriggerPin,
  onInspectBlock,
  onSelectPort,
}) {
  const [coldArmed, setColdArmed] = useState(false);

  useEffect(() => {
    if (!coldArmed) return undefined;
    const t = setTimeout(() => setColdArmed(false), 3500);
    return () => clearTimeout(t);
  }, [coldArmed]);

  const isWarm = activeSignal === 'warm';
  const isCold = activeSignal === 'cold';

  const handleColdClick = () => {
    if (confirmColdReset && !coldArmed) {
      setColdArmed(true);
      return;
    }
    setColdArmed(false);
    onTriggerPin?.('cold');
  };

  return (
    <div className="flex min-w-0 flex-col gap-3 animate-fade-in">
      {/* Aspect-locked PCB SVG, zero theme tinting */}
      <div className="stage-card max-h-[240px] w-full overflow-hidden rounded-[20px] p-1.5">
        <div className="aspect-[800/440] max-h-[228px] w-full">
          <BenchTwinCanvas
            embedded
            activeSignal={activeSignal}
            activeCores={activeCores}
            dfuState={dfuState}
            helloState={helloState}
            confirmColdReset={confirmColdReset}
            onTriggerPin={onTriggerPin}
            onInspectBlock={onInspectBlock}
          />
        </div>
      </div>

      {/* Warm (RESETz) / Cold (PORz) touch tiles (min-h-[76px]) */}
      <div className="grid grid-cols-2 gap-2.5">
        <button
          type="button"
          disabled={isWarm}
          onClick={() => onTriggerPin?.('warm')}
          className="flex min-h-[76px] min-w-0 flex-col justify-between rounded-[18px] p-3.5 text-left transition active:scale-[0.98] disabled:opacity-75"
          style={{
            backgroundColor: isWarm ? 'var(--ok-bg)' : 'var(--surface-card)',
            border: `1px solid ${isWarm ? 'var(--ok-bar)' : 'var(--border-subtle)'}`,
            color: 'var(--ink-primary)',
          }}
        >
          <RotateCcw
            className={`h-4 w-4 ${isWarm ? 'animate-spin' : ''}`}
            style={{ color: isWarm ? 'var(--ok-ink)' : 'var(--ink-secondary)' }}
            strokeWidth={1.85}
          />
          <div className="mt-2 min-w-0">
            <div className="truncate text-[13px] font-semibold">Warm (RESETz)</div>
            <div
              className="mt-0.5 truncate font-mono text-[10.5px]"
              style={{ color: isWarm ? 'var(--ok-ink)' : 'var(--ink-muted)' }}
            >
              {isWarm ? 'Pulsing D2…' : 'D2 · Safe reset'}
            </div>
          </div>
        </button>

        <button
          type="button"
          disabled={isCold}
          onClick={handleColdClick}
          className="flex min-h-[76px] min-w-0 flex-col justify-between rounded-[18px] p-3.5 text-left transition active:scale-[0.98] disabled:opacity-75"
          style={{
            backgroundColor: coldArmed || isCold ? 'var(--accent)' : 'var(--surface-card)',
            border: `1px solid ${coldArmed || isCold ? 'var(--accent)' : 'var(--border-subtle)'}`,
            color: coldArmed || isCold ? '#ffffff' : 'var(--ink-primary)',
          }}
        >
          <Power
            className="h-4 w-4"
            style={{ color: coldArmed || isCold ? '#ffffff' : 'var(--ink-secondary)' }}
            strokeWidth={1.85}
          />
          <div className="mt-2 min-w-0">
            <div className="truncate text-[13px] font-semibold">
              {coldArmed ? 'Confirm PORz' : 'Cold (PORz)'}
            </div>
            <div
              className="mt-0.5 truncate font-mono text-[10.5px]"
              style={{
                color: coldArmed || isCold ? 'rgba(255,255,255,0.88)' : 'var(--ink-muted)',
              }}
            >
              {isCold ? 'Pulsing D3…' : coldArmed ? 'Tap again to fire' : 'D3 · Power cycle'}
            </div>
          </div>
        </button>
      </div>

      {/* Port rows: tapping a port switches to UART on that port */}
      <section className="glass-card rounded-[20px] p-3">
        <div className="mb-2 flex items-center justify-between px-0.5">
          <span
            className="font-mono text-[10px] font-semibold uppercase tracking-wider"
            style={{ color: 'var(--ink-muted)' }}
          >
            UART Ports · {boardInfo?.shortName || 'EVM'}
          </span>
          <span
            className="font-mono text-[10px]"
            style={{ color: 'var(--ink-muted)' }}
          >
            Tap to open
          </span>
        </div>

        <div className="flex flex-col gap-1.5">
          {ports.length === 0 ? (
            <div
              className="rounded-xl px-3 py-3 text-center font-mono text-[11px]"
              style={{
                backgroundColor: 'var(--surface-subtle)',
                color: 'var(--ink-muted)',
              }}
            >
              No UART interfaces reported
            </div>
          ) : (
            ports.map((p) => (
              <button
                key={p.id}
                type="button"
                onClick={() => onSelectPort?.(p.id)}
                className="flex min-h-[48px] w-full items-center justify-between gap-2.5 rounded-2xl px-3 py-2 text-left transition active:scale-[0.99]"
                style={{
                  backgroundColor: p.attached ? 'var(--accent-soft)' : 'var(--surface-subtle)',
                  border: `1px solid ${p.attached ? 'var(--accent)' : 'var(--border-subtle)'}`,
                  color: 'var(--ink-primary)',
                }}
              >
                <div className="flex min-w-0 items-center gap-2.5">
                  <span
                    className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl"
                    style={{
                      backgroundColor: p.attached ? 'var(--accent)' : 'var(--surface-card)',
                      color: p.attached ? '#ffffff' : 'var(--ink-primary)',
                    }}
                  >
                    <Terminal className="h-3.5 w-3.5" strokeWidth={1.9} />
                  </span>
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5">
                      <span className="truncate font-mono text-[12.5px] font-semibold">
                        {p.name}
                      </span>
                      <span
                        className="h-1.5 w-1.5 shrink-0 rounded-full"
                        style={{
                          backgroundColor: p.attached ? 'var(--accent)' : 'var(--ok-bar)',
                        }}
                      />
                    </div>
                    <div
                      className="truncate text-[11px]"
                      style={{ color: 'var(--ink-muted)' }}
                    >
                      {p.role} · {p.baud}
                    </div>
                  </div>
                </div>

                <span
                  className="shrink-0 rounded-full px-2 py-0.5 text-[10px] font-semibold"
                  style={{
                    backgroundColor: p.attached ? 'var(--accent)' : 'var(--ok-bg)',
                    color: p.attached ? '#ffffff' : 'var(--ok-ink)',
                  }}
                >
                  {p.attached ? 'Attached' : 'Observer'}
                </span>
              </button>
            ))
          )}
        </div>
      </section>
    </div>
  );
}
