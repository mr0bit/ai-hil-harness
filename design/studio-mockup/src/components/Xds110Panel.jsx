import React, { useState } from 'react';
import { Cpu, Pause, Play, RotateCcw } from 'lucide-react';
import { BOARD_INFO, XDS110_CORES } from '../data/mockBench';

export default function Xds110Panel({ onAction }) {
  const [cores, setCores] = useState(XDS110_CORES);

  const updateCore = (coreId, action) => {
    setCores((prev) =>
      prev.map((c) => {
        if (c.id !== coreId) return c;
        if (action === 'halt') return { ...c, state: 'Halted' };
        if (action === 'resume') return { ...c, state: 'Running' };
        return { ...c, state: 'Running', pc: '0x00000000' };
      })
    );
    onAction?.(coreId, action);
  };

  return (
    <div className="@container flex min-w-0 flex-col gap-3 overflow-x-hidden">
      {/* Probe Summary Header */}
      <div className="flex min-w-0 flex-wrap items-center justify-between gap-2 rounded-2xl border border-white/90 bg-white/75 px-3.5 py-2.5">
        <div className="flex min-w-0 items-center gap-2.5">
          <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-[#E5EFFC] text-[#0B6BC4]">
            <Cpu className="h-4 w-4" strokeWidth={1.9} />
          </span>
          <div className="min-w-0">
            <div className="truncate font-mono text-[12px] font-semibold text-[#1C1F1B]">
              XDS110 · {BOARD_INFO.xdsSerial}
            </div>
            <div className="truncate font-mono text-[10.5px] text-[#686C64]">
              cJTAG · 2.5 MHz · Target 3.30V
            </div>
          </div>
        </div>
        <span className="shrink-0 rounded-full bg-[#E6F3E4] px-2.5 py-0.5 font-mono text-[10px] font-semibold text-[#157A3D]">
          Connected
        </span>
      </div>

      {/* Cores List */}
      <div className="min-w-0 space-y-2">
        {cores.map((core) => {
          const running = core.state === 'Running';
          return (
            <div
              key={core.id}
              className="flex min-w-0 flex-wrap items-center justify-between gap-2 rounded-2xl border border-white/90 bg-white/75 p-3"
            >
              <div className="min-w-0 flex-1">
                <div className="flex min-w-0 flex-wrap items-center gap-1.5">
                  <span
                    className={`h-2 w-2 shrink-0 rounded-full ${
                      running ? 'bg-[#157A3D]' : 'bg-[#C2560A]'
                    }`}
                  />
                  <span className="truncate font-mono text-[12px] font-semibold text-[#1C1F1B]">
                    {core.name}
                  </span>
                  <span
                    className={`shrink-0 rounded-full px-2 py-0.5 font-mono text-[9.5px] font-semibold ${
                      running
                        ? 'bg-[#E6F3E4] text-[#157A3D]'
                        : 'bg-[#FCECE7] text-[#C2560A]'
                    }`}
                  >
                    {core.state}
                  </span>
                </div>
                <div className="mt-1 truncate font-mono text-[10px] text-[#7A7E76]">
                  {core.arch} · {core.freq} · PC {core.pc}
                </div>
              </div>

              <div className="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  onClick={() => updateCore(core.id, 'halt')}
                  disabled={!running}
                  title={`Halt ${core.id}`}
                  className="inline-flex h-7 items-center gap-1 rounded-full bg-white/90 px-2.5 text-[10.5px] font-medium text-[#1C1F1B] transition hover:bg-[#FCECE7] hover:text-[#C83D1A] disabled:opacity-40"
                >
                  <Pause className="h-3 w-3" />
                  Halt
                </button>
                <button
                  type="button"
                  onClick={() => updateCore(core.id, 'resume')}
                  disabled={running}
                  title={`Resume ${core.id}`}
                  className="inline-flex h-7 items-center gap-1 rounded-full bg-white/90 px-2.5 text-[10.5px] font-medium text-[#1C1F1B] transition hover:bg-[#E6F3E4] hover:text-[#157A3D] disabled:opacity-40"
                >
                  <Play className="h-3 w-3" />
                  Run
                </button>
                <button
                  type="button"
                  onClick={() => updateCore(core.id, 'reset')}
                  title={`Reset ${core.id}`}
                  className="inline-flex h-7 w-7 items-center justify-center rounded-full bg-white/90 text-[#5E625B] transition hover:bg-[#1C1F1B] hover:text-white"
                >
                  <RotateCcw className="h-3 w-3" />
                </button>
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}
