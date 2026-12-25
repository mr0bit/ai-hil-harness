import React from 'react';
import { Cpu, Pause, Play, RotateCcw } from 'lucide-react';
import { BOARD_INFO as DEFAULT_BOARD_INFO } from '../data/mockBench';

export default function Xds110Panel({
  boardInfo = DEFAULT_BOARD_INFO,
  coreStates = {},
  probeOnline = false,
  onAction,
}) {
  const cores = [
    {
      id: 'R5F0_0',
      name: 'WKUP R5F0_0',
      arch: 'Cortex-R5F',
      freq: '400 MHz',
      state: coreStates.r5f === 'running' ? 'Running' : coreStates.r5f === 'error' ? 'Error' : 'Idle',
    },
    {
      id: 'M4F_0',
      name: 'MCU M4F0_0',
      arch: 'Cortex-M4F',
      freq: '400 MHz',
      state: coreStates.m4f === 'running' ? 'Running' : coreStates.m4f === 'error' ? 'Error' : 'Idle',
    },
    {
      id: 'A53_0',
      name: 'MAIN A53_0',
      arch: 'Cortex-A53',
      freq: '1.25 GHz',
      state: coreStates.a53 === 'running' ? 'Running' : coreStates.a53 === 'error' ? 'Error' : 'Idle',
    },
  ];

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
              XDS110 · {boardInfo.xdsSerial || 'Not detected'}
            </div>
            <div className="truncate font-mono text-[10.5px] text-[#686C64]">
              cJTAG · {boardInfo.soc || 'AM62x GP'} · {boardInfo.shortName}
            </div>
          </div>
        </div>
        <span
          className={`shrink-0 rounded-full px-2.5 py-0.5 font-mono text-[10px] font-semibold ${
            probeOnline
              ? 'bg-[#E6F3E4] text-[#157A3D]'
              : 'bg-[#EFEEE7] text-[#5E625B]'
          }`}
        >
          {probeOnline ? 'Detected' : 'Offline'}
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
                      running ? 'bg-[#157A3D]' : core.state === 'Error' ? 'bg-[#C82829]' : 'bg-[#8B8F87]'
                    }`}
                  />
                  <span className="truncate font-mono text-[12px] font-semibold text-[#1C1F1B]">
                    {core.name}
                  </span>
                  <span
                    className={`shrink-0 rounded-full px-2 py-0.5 font-mono text-[9.5px] font-semibold ${
                      running
                        ? 'bg-[#E6F3E4] text-[#157A3D]'
                        : core.state === 'Error'
                          ? 'bg-[#FEE2E2] text-[#C82829]'
                          : 'bg-[#EFEEE7] text-[#5E625B]'
                    }`}
                  >
                    {core.state}
                  </span>
                </div>
                <div className="mt-1 truncate font-mono text-[10px] text-[#7A7E76]">
                  {core.arch} · {core.freq}
                </div>
              </div>

              <div className="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  onClick={() => onAction?.(core.id, 'halt')}
                  title={`Halt ${core.id}`}
                  className="inline-flex h-7 items-center gap-1 rounded-full bg-white/90 px-2.5 text-[10.5px] font-medium text-[#1C1F1B] transition hover:bg-[#FCECE7] hover:text-[#C83D1A]"
                >
                  <Pause className="h-3 w-3" />
                  Halt
                </button>
                <button
                  type="button"
                  onClick={() => onAction?.(core.id, 'resume')}
                  title={`Resume ${core.id}`}
                  className="inline-flex h-7 items-center gap-1 rounded-full bg-white/90 px-2.5 text-[10.5px] font-medium text-[#1C1F1B] transition hover:bg-[#E6F3E4] hover:text-[#157A3D]"
                >
                  <Play className="h-3 w-3" />
                  Run
                </button>
                <button
                  type="button"
                  onClick={() => onAction?.(core.id, 'reset')}
                  title={`Reset target`}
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
