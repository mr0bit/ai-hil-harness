import React, { useEffect, useState } from 'react';
import {
  AlertCircle,
  CheckCircle2,
  FolderOpen,
  Loader2,
  Play,
  Rocket,
  RotateCcw,
  Sparkles,
  Usb,
} from 'lucide-react';
import { BOARD_INFO as DEFAULT_BOARD_INFO, DFU_STAGES, HELLO_WORLD_STEPS } from '../data/mockBench';

const RESET_MODES = ['Auto', 'Cold (PORz)', 'Warm (RESETz)', 'None'];
const DFU_DIR_STORAGE_KEY = 'ai-hil:dfu-dir';
const DEFAULT_DFU_DIR = 'D:\\p\\ai-hil-harness\\texas-instruments\\boards\\am62x-lp-evm\\binaries\\';

function SegmentedProgress({ value, done = false, failed = false, count = 24 }) {
  const filled = Math.round((Math.max(0, Math.min(100, value)) / 100) * count);
  const color = failed ? '#C82829' : done ? '#157A3D' : 'var(--accent, #F05832)';
  return (
    <div className="flex w-full min-w-0 items-center gap-[3px]" aria-hidden="true">
      {Array.from({ length: count }).map((_, i) => (
        <span
          key={i}
          className="h-3.5 min-w-0 flex-1 rounded-full transition-all duration-300"
          style={{
            backgroundColor: i < filled ? color : 'rgba(128, 128, 128, 0.14)',
            opacity: i < filled ? 0.55 + (i / count) * 0.45 : 1,
          }}
        />
      ))}
    </div>
  );
}

export default function BootStudio({
  boardInfo = DEFAULT_BOARD_INFO,
  mainPort = 'COM4',
  dfuState,
  onRunDfu,
  helloState,
  onRunHello,
}) {
  const [mode, setMode] = useState('dfu');
  const [dirPath, setDirPath] = useState(() => {
    try {
      const saved = window.localStorage.getItem(DFU_DIR_STORAGE_KEY);
      if (saved) return saved;
    } catch {
      // ignore storage errors
    }
    return dfuState?.imageDirectory || DEFAULT_DFU_DIR;
  });
  const [resetMode, setResetMode] = useState('Auto');

  useEffect(() => {
    if (dfuState?.imageDirectory && !dirPath) {
      setDirPath(dfuState.imageDirectory);
    }
  }, [dfuState?.imageDirectory, dirPath]);

  const handleDirChange = (val) => {
    setDirPath(val);
    try {
      window.localStorage.setItem(DFU_DIR_STORAGE_KEY, val);
    } catch {
      // ignore storage errors
    }
  };

  const isRunning = Boolean(dfuState?.running || helloState?.running);

  const helloSteps = helloState?.steps?.length ? helloState.steps : HELLO_WORLD_STEPS;
  const helloProgress = helloState?.progress ?? (
    helloState?.completed
      ? 100
      : helloState?.stepIndex >= 0
        ? Math.round(((helloState.stepIndex + 0.5) / helloSteps.length) * 100)
        : 0
  );

  const activeCompleted = mode === 'dfu' ? Boolean(dfuState?.completed) : Boolean(helloState?.completed);
  const activeFailed = mode === 'dfu' ? Boolean(dfuState?.failed) : Boolean(helloState?.error);
  const activeRunning = mode === 'dfu' ? Boolean(dfuState?.running) : Boolean(helloState?.running);
  const activeElapsed = mode === 'dfu' ? dfuState?.elapsedMs ?? 0 : helloState?.elapsedMs ?? 0;
  const activePct = mode === 'dfu' ? dfuState?.progress ?? 0 : helloProgress;

  return (
    <div className="grid min-w-0 grid-cols-1 gap-3.5 @2xl:grid-cols-12 @2xl:gap-4 animate-fade-in">
      {/* Main Configuration & Pipeline Card */}
      <section className="glass-card flex min-w-0 flex-col rounded-[22px] p-3.5 @lg:p-5 @2xl:col-span-8 @2xl:rounded-[26px]">
        {/* Header + Segmented Pill Switch */}
        <div className="flex flex-col gap-3 pb-4 @lg:flex-row @lg:items-center @lg:justify-between">
          <div className="flex min-w-0 items-center gap-2.5">
            <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-xl bg-[#2B2E2A] text-white shadow-sm">
              <Rocket className="h-4 w-4" strokeWidth={1.85} />
            </div>
            <div className="min-w-0">
              <h2 className="truncate text-[14.5px] font-semibold tracking-[-0.015em] text-[#1C1F1B] @lg:text-[15.5px]">
                Boot Pipeline
              </h2>
              <p className="truncate text-[11px] text-[#7A7E76] @lg:text-[12px]">
                USB DFU RAM transfer or UART Hello World loop
              </p>
            </div>
          </div>

          <div className="glass-pill grid w-full shrink-0 grid-cols-2 rounded-full p-1 @lg:inline-flex @lg:w-auto">
            <button
              type="button"
              onClick={() => setMode('dfu')}
              className={`inline-flex min-w-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-full px-3 py-1.5 text-[11.5px] font-medium transition ${
                mode === 'dfu'
                  ? 'bg-white text-[#1C1F1B] shadow-sm ring-1 ring-[#1C1F1B]/8'
                  : 'text-[#5E625B] hover:text-[#1C1F1B]'
              }`}
            >
              <Usb className="h-3.5 w-3.5 shrink-0" />
              <span className="truncate">USB DFU</span>
            </button>
            <button
              type="button"
              onClick={() => setMode('hello')}
              className={`inline-flex min-w-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-full px-3 py-1.5 text-[11.5px] font-medium transition ${
                mode === 'hello'
                  ? 'bg-white text-[#1C1F1B] shadow-sm ring-1 ring-[#1C1F1B]/8'
                  : 'text-[#5E625B] hover:text-[#1C1F1B]'
              }`}
            >
              <Sparkles className="h-3.5 w-3.5 shrink-0" />
              <span className="truncate">UART Hello</span>
            </button>
          </div>
        </div>

        {mode === 'dfu' ? (
          <div className="flex min-w-0 flex-1 flex-col gap-3.5 @lg:gap-4 animate-fade-in">
            {/* Artifact Folder (below Pipeline & CTA on narrow/mobile) */}
            <div className="order-3 min-w-0 @2xl:order-1">
              <label
                htmlFor="dfu-dir"
                className="mb-1.5 block text-[11.5px] font-medium text-[#5E625B]"
              >
                Artifact Directory (RAM-only, zero eMMC writes)
              </label>
              <div className="relative flex min-w-0 items-center">
                <FolderOpen className="pointer-events-none absolute left-3.5 h-4 w-4 shrink-0 text-[#7A7E76]" />
                <input
                  id="dfu-dir"
                  type="text"
                  value={dirPath}
                  onChange={(e) => handleDirChange(e.target.value)}
                  spellCheck={false}
                  className="h-11 w-full min-w-0 truncate rounded-full border border-white/90 bg-white/75 pl-10 pr-3.5 font-mono text-[16px] text-[#1C1F1B] shadow-xs outline-none transition placeholder:text-[#8B8F87] focus:border-[#F05832]/40 focus:bg-white focus:ring-4 focus:ring-[#F05832]/10 md:h-10 md:text-[11.5px]"
                />
              </div>
              <p className="mt-1.5 truncate pl-1.5 font-mono text-[10.5px] text-[#7A7E76]">
                tiboot3.bin → tispl.bin → u-boot.img
              </p>
            </div>

            {/* Reset Mode Pills (below Pipeline & CTA on narrow/mobile) */}
            <div className="order-4 min-w-0 @2xl:order-2">
              <label className="mb-1.5 block text-[11.5px] font-medium text-[#5E625B]">
                Pre-Boot Reset Mode
              </label>
              <div className="grid grid-cols-2 gap-1.5 @lg:grid-cols-4">
                {RESET_MODES.map((rm) => {
                  const selected = resetMode === rm;
                  return (
                    <button
                      key={rm}
                      type="button"
                      onClick={() => setResetMode(rm)}
                      className={`h-11 min-w-0 truncate rounded-full px-2.5 text-[11.5px] font-medium transition md:h-9 md:text-[11px] ${
                        selected
                          ? 'bg-[#1C1F1B] text-white shadow-sm'
                          : 'border border-white/90 bg-white/70 text-[#4D514B] hover:bg-white hover:text-[#1C1F1B]'
                      }`}
                    >
                      {rm}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* 4-Stage Pipeline (primary above-the-fold on mobile) */}
            <div className="order-1 min-w-0 rounded-[18px] border border-white/85 bg-[#F6F6F0]/80 p-3 @lg:p-4 @2xl:order-3">
              <div className="mb-2.5 flex min-w-0 flex-wrap items-center justify-between gap-2 text-[11.5px]">
                <span className="min-w-0 truncate font-medium text-[#1C1F1B]">
                  {dfuState?.message || (
                    dfuState?.running
                      ? `Streaming ${DFU_STAGES[dfuState.stageIndex]?.file ?? ''}…`
                      : dfuState?.completed
                        ? 'DFU RAM boot complete'
                        : '3-Stage DFU Pipeline'
                  )}
                </span>
                <span className="shrink-0 font-mono text-[11px] text-[#7A7E76]">
                  {(activeElapsed / 1000).toFixed(1)}s
                </span>
              </div>

              <SegmentedProgress
                value={activePct}
                done={Boolean(dfuState?.completed)}
                failed={Boolean(dfuState?.failed)}
              />

              <div className="mt-3 space-y-1.5">
                {DFU_STAGES.map((stage, idx) => {
                  const stageIdx = dfuState?.stageIndex ?? -1;
                  const done = Boolean(dfuState?.completed) || (idx < stageIdx && !dfuState?.failed);
                  const active = Boolean(dfuState?.running) && idx === stageIdx;
                  const errored = Boolean(dfuState?.failed) && idx === Math.max(0, stageIdx);
                  return (
                    <div
                      key={stage.id}
                      className={`flex min-w-0 items-center justify-between gap-2 rounded-xl px-2.5 py-2 text-[11.5px] transition ${
                        errored
                          ? 'bg-[#FEE2E2] text-[#C82829]'
                          : active
                            ? 'bg-[#FCECE7] text-[#C83D1A]'
                            : done
                              ? 'bg-white/85 text-[#1C1F1B]'
                              : 'bg-white/45 text-[#7A7E76]'
                      }`}
                    >
                      <div className="flex min-w-0 items-center gap-2">
                        {errored ? (
                          <AlertCircle className="h-3.5 w-3.5 shrink-0 text-[#C82829]" />
                        ) : done ? (
                          <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-[#157A3D]" />
                        ) : active ? (
                          <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-[#F05832]" />
                        ) : (
                          <span className="h-3.5 w-3.5 shrink-0 rounded-full border border-[#C6C9C2]" />
                        )}
                        <span className="truncate font-mono font-medium">
                          {stage.file}
                        </span>
                        <span className="hidden truncate text-[11px] opacity-75 @lg:inline">
                          {stage.label}
                        </span>
                      </div>
                      <span className="shrink-0 font-mono text-[10.5px] opacity-75">
                        {stage.alt}
                      </span>
                    </div>
                  );
                })}
              </div>
            </div>

            <div className="order-2 pt-0.5 @2xl:order-4 @2xl:mt-auto">
              <button
                type="button"
                disabled={isRunning}
                onClick={() => onRunDfu?.({ dirPath, resetMode })}
                className="btn-signal inline-flex h-12 w-full items-center justify-center gap-2 rounded-full px-4 text-[13px] font-medium disabled:cursor-not-allowed disabled:opacity-60 md:h-11 md:text-[12.5px]"
              >
                {dfuState?.running ? (
                  <>
                    <Loader2 className="h-4 w-4 shrink-0 animate-spin" />
                    <span className="truncate">Sending Firmware…</span>
                  </>
                ) : (
                  <>
                    <Play className="h-3.5 w-3.5 shrink-0 fill-current" />
                    <span className="truncate">Send U-Boot RAM Firmware</span>
                  </>
                )}
              </button>
            </div>
          </div>
        ) : (
          <div className="flex min-w-0 flex-1 flex-col gap-3.5 @lg:gap-4 animate-fade-in">
            <p className="text-[12px] leading-relaxed text-[#5E625B]">
              Runs the MCU+ SDK{' '}
              <span className="rounded-md bg-white/80 px-1.5 py-0.5 font-mono text-[11px] text-[#1C1F1B]">
                UART BOOT
              </span>{' '}
              loop over{' '}
              <span className="rounded-md bg-white/80 px-1.5 py-0.5 font-mono text-[11px] text-[#1C1F1B]">
                {mainPort}
              </span>{' '}
              with reset on{' '}
              <span className="rounded-md bg-white/80 px-1.5 py-0.5 font-mono text-[11px] text-[#1C1F1B]">
                {boardInfo.firmataPort || 'Firmata'}
              </span>
              .
            </p>

            <div className="min-w-0 rounded-[18px] border border-white/85 bg-[#F6F6F0]/80 p-3 @lg:p-4">
              <div className="mb-2.5 flex min-w-0 flex-wrap items-center justify-between gap-2 text-[11.5px]">
                <span className="min-w-0 truncate font-medium text-[#1C1F1B]">
                  {helloState?.error
                    ? `Error: ${helloState.error}`
                    : helloState?.currentFile
                      ? `Loading ${helloState.currentFile}`
                      : '5-Step Verification'}
                </span>
                <span className="shrink-0 font-mono text-[11px] text-[#7A7E76]">
                  {activePct}%
                </span>
              </div>

              <SegmentedProgress
                value={helloProgress}
                done={Boolean(helloState?.completed)}
                failed={Boolean(helloState?.error)}
              />

              <div className="mt-3 space-y-1.5">
                {helloSteps.map((step, idx) => {
                  const status = step.status || (
                    helloState?.completed || idx < (helloState?.stepIndex ?? -1)
                      ? 'done'
                      : helloState?.running && idx === (helloState?.stepIndex ?? -1)
                        ? 'active'
                        : 'idle'
                  );
                  const done = status === 'done';
                  const active = status === 'active';
                  const errored = status === 'error';
                  return (
                    <div
                      key={step.id}
                      className={`flex min-w-0 items-center justify-between gap-2 rounded-xl px-2.5 py-2 transition ${
                        errored
                          ? 'bg-[#FEE2E2]'
                          : active
                            ? 'bg-[#FCECE7]'
                            : done
                              ? 'bg-white/90'
                              : 'bg-white/45'
                      }`}
                    >
                      <div className="flex min-w-0 items-center gap-2.5">
                        {errored ? (
                          <AlertCircle className="h-3.5 w-3.5 shrink-0 text-[#C82829]" />
                        ) : done ? (
                          <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-[#157A3D]" />
                        ) : active ? (
                          <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-[#F05832]" />
                        ) : (
                          <span className="flex h-3.5 w-3.5 shrink-0 items-center justify-center rounded-full border border-[#C6C9C2] font-mono text-[9px] font-semibold text-[#5E625B]">
                            {idx + 1}
                          </span>
                        )}
                        <div className="min-w-0">
                          <div className="truncate text-[11.5px] font-medium text-[#1C1F1B]">
                            {step.label}
                          </div>
                          {step.detail && (
                            <div className="truncate font-mono text-[10px] text-[#7A7E76]">
                              {step.detail}
                            </div>
                          )}
                        </div>
                      </div>
                      <span
                        className={`shrink-0 rounded-full px-2 py-0.5 text-[10.5px] font-medium ${
                          errored
                            ? 'bg-[#FEE2E2] text-[#C82829]'
                            : done
                              ? 'bg-[#E6F3E4] text-[#346238]'
                              : active
                                ? 'bg-[#F05832] text-white'
                                : 'bg-[#EFEEE7] text-[#7A7E76]'
                        }`}
                      >
                        {errored ? 'Fail' : done ? 'Pass' : active ? 'Running' : 'Wait'}
                      </span>
                    </div>
                  );
                })}
              </div>
            </div>

            <div className="mt-auto pt-0.5">
              <button
                type="button"
                disabled={isRunning}
                onClick={() => onRunHello?.()}
                className="btn-signal inline-flex h-12 w-full items-center justify-center gap-2 rounded-full px-4 text-[13px] font-medium disabled:cursor-not-allowed disabled:opacity-60 md:h-11 md:text-[12.5px]"
              >
                {helloState?.running ? (
                  <>
                    <Loader2 className="h-4 w-4 shrink-0 animate-spin" />
                    <span className="truncate">Running ({activePct}%)…</span>
                  </>
                ) : (
                  <>
                    <RotateCcw className="h-3.5 w-3.5 shrink-0" />
                    <span className="truncate">Boot Hello World</span>
                  </>
                )}
              </button>
            </div>
          </div>
        )}
      </section>

      {/* Right Telemetry Summary Card (stacks cleanly below in narrow panes) */}
      <aside className="flex min-w-0 flex-col gap-3.5 @2xl:col-span-4">
        <div className="glass-card min-w-0 rounded-[22px] p-3.5 @lg:p-5 @2xl:rounded-[26px]">
          <div className="flex min-w-0 items-center justify-between gap-2">
            <span className="min-w-0 truncate text-[12.5px] font-medium text-[#5E625B]">
              {mode === 'dfu' ? 'DFU Transfer' : 'UART Verification'}
            </span>
            <span
              className={`shrink-0 whitespace-nowrap rounded-full px-2.5 py-0.5 text-[10.5px] font-medium ${
                activeRunning
                  ? 'bg-[#FCECE7] text-[#C83D1A]'
                  : activeFailed
                    ? 'bg-[#FEE2E2] text-[#C82829]'
                    : activeCompleted
                      ? 'bg-[#E6F3E4] text-[#346238]'
                      : 'bg-[#E5EFFC] text-[#2F5FA3]'
              }`}
            >
              {activeRunning ? 'Active' : activeFailed ? 'Failed' : activeCompleted ? 'Complete' : 'Ready'}
            </span>
          </div>

          <div className="mt-3 font-doto text-[44px] font-semibold leading-none text-[#1C1F1B] @lg:text-[54px] @2xl:text-[60px]">
            {activeRunning ? `${activePct}%` : activeCompleted ? 'OK' : activeFailed ? 'ERR' : 'IDLE'}
          </div>

          <div className="mt-4 flex flex-wrap gap-2.5">
            <div className="min-w-[100px] flex-1 rounded-2xl bg-white/75 px-3 py-2.5">
              <div className="text-[10.5px] text-[#7A7E76]">Elapsed</div>
              <div className="mt-0.5 whitespace-nowrap font-mono text-[14px] font-semibold text-[#1C1F1B]">
                {(activeElapsed / 1000).toFixed(1)}s
              </div>
            </div>
            <div className="min-w-[100px] flex-1 rounded-2xl bg-white/75 px-3 py-2.5">
              <div className="text-[10.5px] text-[#7A7E76]">UART</div>
              <div className="mt-0.5 whitespace-nowrap font-mono text-[14px] font-semibold text-[#1C1F1B]">
                {dfuState?.uartPort || mainPort}
              </div>
            </div>
          </div>
        </div>

        <div className="glass-card min-w-0 rounded-[22px] p-3.5 @lg:p-5 @2xl:rounded-[26px]">
          <h3 className="text-[13px] font-semibold text-[#1C1F1B]">Target Profile</h3>
          <div className="mt-2.5 space-y-2 text-[11.5px]">
            {[
              ['Board', boardInfo.name],
              ['Mode', boardInfo.swConfig],
              ['Console', `${mainPort} · 115200 8N1`],
              ['Reset Rail', `${boardInfo.firmataPort || 'N/A'} (${resetMode})`],
            ].map(([k, v]) => (
              <div
                key={k}
                className="flex min-w-0 items-center justify-between gap-2 border-b border-[#1C1F1B]/[0.05] pb-1.5 last:border-0 last:pb-0"
              >
                <span className="shrink-0 text-[#7A7E76]">{k}</span>
                <span className="min-w-0 truncate text-right font-mono font-medium text-[#1C1F1B]">
                  {v}
                </span>
              </div>
            ))}
          </div>
        </div>
      </aside>
    </div>
  );
}
