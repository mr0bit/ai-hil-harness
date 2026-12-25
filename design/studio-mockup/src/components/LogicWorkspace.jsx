import React, { useMemo, useState } from 'react';
import {
  Activity,
  Maximize2,
  Play,
  Repeat,
  Square,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import { BOARD_INFO } from '../data/mockBench';

const TOTAL_US = 1700;

function buildStepPath(transitions, yHigh, yLow, scaleX) {
  let d = `M 0 ${transitions[0].val ? yHigh : yLow}`;
  for (let i = 1; i < transitions.length; i++) {
    const x = transitions[i].t * scaleX;
    const prevY = transitions[i - 1].val ? yHigh : yLow;
    const nextY = transitions[i].val ? yHigh : yLow;
    d += ` L ${x.toFixed(1)} ${prevY} L ${x.toFixed(1)} ${nextY}`;
  }
  const endX = TOTAL_US * scaleX;
  const lastY = transitions[transitions.length - 1].val ? yHigh : yLow;
  d += ` L ${endX.toFixed(1)} ${lastY}`;
  return d;
}

function generateI2cWaveforms(transactions, seed = 0) {
  const scl = [{ t: 0, val: 1 }];
  const sda = [{ t: 0, val: 1 }];

  transactions.forEach((tx, idx) => {
    const start = tx.timeUs;
    const end = tx.endUs;
    const span = end - start;
    const pulses = Math.max(8, Math.floor(span / 12));
    const step = span / (pulses * 2);

    sda.push({ t: start - 4, val: 0 });
    scl.push({ t: start, val: 0 });

    for (let i = 0; i < pulses; i++) {
      const tRise = start + (i * 2 + 1) * step;
      const tFall = start + (i * 2 + 2) * step;
      scl.push({ t: tRise, val: 1 });
      scl.push({ t: tFall, val: 0 });

      const bit = (idx * 7 + i * 3 + seed + (tx.addr.charCodeAt(3) || 0)) % 3 !== 0 ? 1 : 0;
      sda.push({ t: tRise - step * 0.45, val: i === pulses - 1 ? (tx.ack ? 0 : 1) : bit });
    }

    scl.push({ t: end + 2, val: 1 });
    sda.push({ t: end + 6, val: 1 });
  });

  return { scl, sda };
}

export default function LogicWorkspace({
  transactions,
  onCapture,
  onReadI2c,
}) {
  const [mode, setMode] = useState('Timer');
  const [rate, setRate] = useState('25 MS/s');
  const [duration, setDuration] = useState('2.0 ms');
  const [trigger, setTrigger] = useState('CH0 ↓');
  const [autoBurst, setAutoBurst] = useState(false);
  const [zoom, setZoom] = useState(1);
  const [cursorUs, setCursorUs] = useState(540.0);
  const [selectedTxId, setSelectedTxId] = useState(null);
  const [capturing, setCapturing] = useState(false);
  const [seed, setSeed] = useState(0);

  const canvasWidth = Math.round(980 * zoom);
  const scaleX = canvasWidth / TOTAL_US;

  const { scl, sda } = useMemo(
    () => generateI2cWaveforms(transactions, seed),
    [transactions, seed]
  );

  const sclPath = useMemo(() => buildStepPath(scl, 28, 72, scaleX), [scl, scaleX]);
  const sdaPath = useMemo(() => buildStepPath(sda, 112, 156, scaleX), [sda, scaleX]);

  const handleCapture = () => {
    setCapturing(true);
    setTimeout(() => {
      setSeed((s) => s + 1);
      setCapturing(false);
      onCapture({ mode, rate, duration, trigger });
    }, 550);
  };

  const handleSvgClick = (e) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const us = Math.max(0, Math.min(TOTAL_US, x / scaleX));
    setCursorUs(Number(us.toFixed(1)));
  };

  const ticks = [];
  for (let t = 0; t <= TOTAL_US; t += 200) ticks.push(t);

  return (
    <div className="@container flex min-w-0 flex-col gap-3.5 overflow-x-hidden @lg:gap-4 animate-fade-in">
      {/* Capture Control Pill Bar */}
      <section className="glass-card flex min-w-0 flex-wrap items-center justify-between gap-2.5 rounded-[22px] px-3.5 py-2.5 @lg:px-5 @lg:py-3">
        <div className="flex min-w-0 flex-wrap items-center gap-1.5 @lg:gap-2">
          <span className="inline-flex min-w-0 items-center gap-2 pr-1 font-mono text-[11px] font-semibold text-[#1C1F1B] @lg:text-[11.5px]">
            <span className="h-2.5 w-2.5 shrink-0 rounded-full bg-[#6D9470]" />
            <span className="truncate">Saleae Logic 2</span>
            <span className="hidden truncate font-normal text-[#8B8F87] @md:inline">
              {BOARD_INFO.logicHost}
            </span>
          </span>

          {[
            { label: 'Mode', value: mode, onChange: setMode, opts: ['Timer', 'Trigger', 'Loop'] },
            { label: 'Rate', value: rate, onChange: setRate, opts: ['10 MS/s', '25 MS/s', '50 MS/s'] },
            { label: 'Dur', value: duration, onChange: setDuration, opts: ['1.0 ms', '2.0 ms', '5.0 ms'] },
            { label: 'Trig', value: trigger, onChange: setTrigger, opts: ['CH0 ↓', 'CH1 ↓', 'Any'] },
          ].map((ctrl) => (
            <label
              key={ctrl.label}
              className="inline-flex items-center gap-1.5 rounded-full border border-white/85 bg-white/75 px-3 py-1.5 text-[11px]"
            >
              <span className="text-[#7A7E76]">{ctrl.label}</span>
              <select
                value={ctrl.value}
                onChange={(e) => ctrl.onChange(e.target.value)}
                className="bg-transparent font-mono text-[11px] font-medium text-[#1C1F1B] outline-none"
              >
                {ctrl.opts.map((o) => (
                  <option key={o} value={o} className="bg-white text-[#1C1F1B]">
                    {o}
                  </option>
                ))}
              </select>
            </label>
          ))}
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            onClick={handleCapture}
            disabled={capturing}
            className="inline-flex h-9 items-center gap-1.5 rounded-full px-4 text-[12px] font-medium disabled:opacity-60 btn-signal"
          >
            <Play className="h-3.5 w-3.5 fill-current" />
            {capturing ? 'Capturing…' : 'Capture'}
          </button>

          <button
            type="button"
            onClick={() => setCapturing(false)}
            className="inline-flex h-9 items-center gap-1.5 rounded-full border border-white/90 bg-white/75 px-3.5 text-[12px] font-medium text-[#1C1F1B] transition hover:bg-white"
          >
            <Square className="h-3 w-3" />
            Stop
          </button>

          <button
            type="button"
            onClick={() => setAutoBurst((b) => !b)}
            className={`inline-flex h-9 items-center gap-1.5 rounded-full px-3.5 text-[12px] font-medium transition ${
              autoBurst
                ? 'bg-[#1C1F1B] text-white'
                : 'border border-white/90 bg-white/75 text-[#1C1F1B] hover:bg-white'
            }`}
          >
            <Repeat className="h-3.5 w-3.5" />
            Auto-Burst
          </button>

          <button
            type="button"
            onClick={onReadI2c}
            className="inline-flex h-9 items-center gap-1.5 rounded-full bg-[#E6F3E4] px-3.5 text-[12px] font-medium text-[#346238] transition hover:bg-[#D7EBD4]"
          >
            <Activity className="h-3.5 w-3.5" />
            Read I2C
          </button>
        </div>
      </section>

      {/* Waveform Stage Card */}
      <section className="glass-card overflow-hidden rounded-[28px]">
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-[#1C1F1B]/[0.06] px-5 py-3">
          <div className="flex items-center gap-3 font-mono text-[11.5px]">
            <span className="text-[#7A7E76]">
              Cursor:{' '}
              <span className="font-semibold text-[#F05832]">
                {cursorUs.toFixed(1)} µs
              </span>
            </span>
            <span className="text-[#C8CBC3]">·</span>
            <span className="text-[#7A7E76]">
              Window: <span className="text-[#1C1F1B]">0–{TOTAL_US} µs</span>
            </span>
          </div>

          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => setZoom((z) => Math.max(0.75, Number((z - 0.25).toFixed(2))))}
              title="Zoom out"
              className="inline-flex h-7 w-7 items-center justify-center rounded-full bg-white/80 text-[#4D514B] transition hover:bg-white"
            >
              <ZoomOut className="h-3.5 w-3.5" />
            </button>
            <span className="w-12 text-center font-mono text-[11px] font-medium text-[#5E625B]">
              {Math.round(zoom * 100)}%
            </span>
            <button
              type="button"
              onClick={() => setZoom((z) => Math.min(2.5, Number((z + 0.25).toFixed(2))))}
              title="Zoom in"
              className="inline-flex h-7 w-7 items-center justify-center rounded-full bg-white/80 text-[#4D514B] transition hover:bg-white"
            >
              <ZoomIn className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={() => setZoom(1)}
              title="Fit window"
              className="ml-1 inline-flex h-7 items-center gap-1 rounded-full bg-white/80 px-3 text-[11px] font-medium text-[#1C1F1B] transition hover:bg-white"
            >
              <Maximize2 className="h-3 w-3" />
              Fit
            </button>
          </div>
        </div>

        <div className="flex min-w-0">
          {/* Fixed Channel Labels */}
          <div className="w-24 shrink-0 border-r border-[#1C1F1B]/[0.06] bg-[#F5F5EF]/80 @md:w-32">
            <div className="flex h-[90px] flex-col justify-center px-2.5 @md:px-4">
              <div className="flex items-center gap-1.5 @md:gap-2">
                <span className="h-2.5 w-2.5 shrink-0 rounded-full bg-[#F05832]" />
                <span className="truncate font-mono text-[10.5px] font-semibold text-[#1C1F1B] @md:text-[11.5px]">
                  CH0 · SCL
                </span>
              </div>
              <span className="mt-0.5 truncate font-mono text-[9.5px] text-[#7A7E76] @md:text-[10px]">
                Clock · 400 kHz
              </span>
            </div>
            <div className="flex h-[90px] flex-col justify-center border-t border-[#1C1F1B]/[0.06] px-2.5 @md:px-4">
              <div className="flex items-center gap-1.5 @md:gap-2">
                <span className="h-2.5 w-2.5 shrink-0 rounded-full bg-[#6D9470]" />
                <span className="truncate font-mono text-[10.5px] font-semibold text-[#1C1F1B] @md:text-[11.5px]">
                  CH1 · SDA
                </span>
              </div>
              <span className="mt-0.5 truncate font-mono text-[9.5px] text-[#7A7E76] @md:text-[10px]">
                Data · I2C0
              </span>
            </div>
            <div className="h-7 truncate border-t border-[#1C1F1B]/[0.06] bg-[#EFEFE8]/90 px-2.5 py-1 font-mono text-[9.5px] text-[#8B8F87] @md:px-4">
              Time (µs)
            </div>
          </div>

          {/* Scrollable SVG Waveform */}
          <div className="min-w-0 flex-1 overflow-x-auto bg-[#FAF9F5]">
            <svg
              width={canvasWidth}
              height={208}
              onClick={handleSvgClick}
              className="block cursor-crosshair select-none"
            >
              {ticks.map((t) => {
                const x = t * scaleX;
                return (
                  <g key={t}>
                    <line
                      x1={x}
                      y1={0}
                      x2={x}
                      y2={180}
                      stroke="rgba(28,31,27,0.06)"
                      strokeDasharray="2 3"
                    />
                    <text
                      x={x + 4}
                      y={197}
                      fill="#8B8F87"
                      fontSize="9.5"
                      fontFamily="JetBrains Mono, monospace"
                    >
                      {t}
                    </text>
                  </g>
                );
              })}

              {transactions.map((tx) => {
                const x = tx.timeUs * scaleX;
                const w = Math.max(8, (tx.endUs - tx.timeUs) * scaleX);
                const selected = selectedTxId === tx.id;
                return (
                  <rect
                    key={tx.id}
                    x={x}
                    y={0}
                    width={w}
                    height={180}
                    fill={
                      selected
                        ? 'rgba(240,88,50,0.14)'
                        : tx.ack
                          ? 'rgba(109,148,112,0.08)'
                          : 'rgba(240,88,50,0.10)'
                    }
                  />
                );
              })}

              <line x1={0} y1={90} x2={canvasWidth} y2={90} stroke="rgba(28,31,27,0.07)" />
              <line x1={0} y1={180} x2={canvasWidth} y2={180} stroke="rgba(28,31,27,0.09)" />

              {/* Signal Orange SCL & Sage Green SDA */}
              <path d={sclPath} fill="none" stroke="#F05832" strokeWidth="1.8" />
              <path d={sdaPath} fill="none" stroke="#557D58" strokeWidth="1.8" />

              {/* Cursor Line */}
              <line
                x1={cursorUs * scaleX}
                y1={0}
                x2={cursorUs * scaleX}
                y2={180}
                stroke="#1C1F1B"
                strokeWidth="1.25"
                strokeDasharray="3 2"
              />
            </svg>
          </div>
        </div>
      </section>

      {/* Decoded I2C Transactions Table */}
      <section className="glass-card min-w-0 overflow-hidden rounded-[22px] p-3.5 @lg:rounded-[26px] @lg:p-5">
        <div className="mb-3 flex min-w-0 flex-wrap items-center justify-between gap-2">
          <h3 className="truncate text-[14.5px] font-medium tracking-[-0.015em] text-[#1C1F1B] @lg:text-[16px]">
            Decoded I2C Transactions
          </h3>
          <span className="shrink-0 rounded-full bg-[#EFEFE8] px-2.5 py-0.5 font-mono text-[10.5px] text-[#5E625B] @lg:px-3 @lg:py-1 @lg:text-[11px]">
            {transactions.length} frames
          </span>
        </div>

        <div className="min-w-0 overflow-x-auto">
          <table className="w-full min-w-[600px] text-left text-[12.5px]">
            <thead>
              <tr className="text-[11.5px] font-normal text-[#8B8F87]">
                <th className="pb-2.5 pl-2 font-normal">Time</th>
                <th className="pb-2.5 font-normal">Addr</th>
                <th className="pb-2.5 font-normal">R/W</th>
                <th className="pb-2.5 font-normal">Payload</th>
                <th className="pb-2.5 font-normal">Status</th>
                <th className="pb-2.5 pr-2 font-normal">Decode Note</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-[#1C1F1B]/[0.045]">
              {transactions.map((tx) => {
                const selected = selectedTxId === tx.id;
                return (
                  <tr
                    key={tx.id}
                    onClick={() => {
                      setSelectedTxId(tx.id);
                      setCursorUs(tx.timeUs);
                    }}
                    className={`cursor-pointer transition ${
                      selected ? 'bg-[#FCECE7]/70' : 'hover:bg-white/60'
                    }`}
                  >
                    <td className="py-3 pl-2 font-mono text-[11.5px] text-[#5E625B]">
                      {tx.timeUs.toFixed(1)} µs
                    </td>
                    <td className="py-3 font-mono text-[12px] font-semibold text-[#1C1F1B]">
                      {tx.addr}
                    </td>
                    <td className="py-3">
                      <span
                        className={`inline-flex h-6 w-7 items-center justify-center rounded-full font-mono text-[10.5px] font-semibold ${
                          tx.rw === 'W'
                            ? 'bg-[#E5EFFC] text-[#2F5FA3]'
                            : 'bg-[#EFEEE7] text-[#4D514B]'
                        }`}
                      >
                        {tx.rw}
                      </span>
                    </td>
                    <td className="py-3 font-mono text-[11.5px] text-[#2B2E2A]">
                      {tx.payload}
                    </td>
                    <td className="py-3">
                      <span
                        className={`inline-flex items-center rounded-full px-2.5 py-0.5 font-mono text-[10.5px] font-semibold ${
                          tx.ack
                            ? 'bg-[#E6F3E4] text-[#346238]'
                            : 'bg-[#FCECE7] text-[#C83D1A]'
                        }`}
                      >
                        {tx.ack ? 'ACK' : 'NACK'}
                      </span>
                    </td>
                    <td className="py-3 pr-2 text-[12px] text-[#5E625B]">
                      {tx.note}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  );
}
