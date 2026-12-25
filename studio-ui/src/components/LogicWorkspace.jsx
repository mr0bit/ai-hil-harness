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
import { BOARD_INFO as DEFAULT_BOARD_INFO } from '../data/mockBench';

function buildRealTracePath(samples, totalSamples, yHigh, yLow, canvasWidth) {
  if (!samples || samples.length === 0) {
    return `M 0 ${yLow} L ${canvasWidth} ${yLow}`;
  }
  const n = Math.max(1, totalSamples || samples.length);
  const scaleX = canvasWidth / n;
  const step = Math.max(1, Math.floor(samples.length / 800));
  let d = `M 0 ${samples[0] ? yHigh : yLow}`;
  for (let i = step; i < samples.length; i += step) {
    const x = i * scaleX;
    const prevY = samples[i - step] ? yHigh : yLow;
    const nextY = samples[i] ? yHigh : yLow;
    d += ` L ${x.toFixed(1)} ${prevY} L ${x.toFixed(1)} ${nextY}`;
  }
  const lastY = samples[samples.length - 1] ? yHigh : yLow;
  d += ` L ${canvasWidth.toFixed(1)} ${lastY}`;
  return d;
}

export default function LogicWorkspace({
  boardInfo = DEFAULT_BOARD_INFO,
  logicStatus = null,
  waveform = null,
  transactions = [],
  onCapture,
  onStop,
  onToggleBurst,
  onReadI2c,
}) {
  const [mode, setMode] = useState('Timer');
  const [rate, setRate] = useState('25 MS/s');
  const [duration, setDuration] = useState('2.0 ms');
  const [trigger, setTrigger] = useState('CH0 ↓');
  const [zoom, setZoom] = useState(1);
  const [cursorUs, setCursorUs] = useState(0);
  const [selectedTxId, setSelectedTxId] = useState(null);
  const [capturing, setCapturing] = useState(false);

  const connected = Boolean(logicStatus?.connected || logicStatus?.reachable || logicStatus?.ok === true && logicStatus?.automation_server);
  const autoBurst = Boolean(logicStatus?.auto_burst?.enabled);
  const durationMs = parseFloat(duration) || 2.0;
  const totalUs = waveform?.duration_s ? Math.round(waveform.duration_s * 1_000_000) : Math.round(durationMs * 1000);
  const canvasWidth = Math.round(980 * zoom);
  const scaleX = totalUs > 0 ? canvasWidth / totalUs : 1;

  const traces = waveform?.traces ?? [];
  const sclTrace = traces[0] ?? null;
  const sdaTrace = traces[1] ?? null;

  const sclPath = useMemo(
    () => buildRealTracePath(sclTrace?.samples ?? sclTrace?.values ?? [], sclTrace?.samples?.length ?? 1, 28, 72, canvasWidth),
    [sclTrace, canvasWidth]
  );
  const sdaPath = useMemo(
    () => buildRealTracePath(sdaTrace?.samples ?? sdaTrace?.values ?? [], sdaTrace?.samples?.length ?? 1, 112, 156, canvasWidth),
    [sdaTrace, canvasWidth]
  );

  const handleCapture = async () => {
    setCapturing(true);
    try {
      await onCapture?.({ mode, rate, duration, trigger });
    } finally {
      setCapturing(false);
    }
  };

  const handleSvgClick = (e) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const us = Math.max(0, Math.min(totalUs, x / scaleX));
    setCursorUs(Number(us.toFixed(1)));
  };

  const tickStep = Math.max(100, Math.round(totalUs / 8 / 50) * 50 || 200);
  const ticks = [];
  for (let t = 0; t <= totalUs; t += tickStep) ticks.push(t);

  const hostLabel = logicStatus?.url || logicStatus?.host || boardInfo.logicHost || '127.0.0.1:10530';

  return (
    <div className="@container flex min-w-0 flex-col gap-3.5 overflow-x-hidden @lg:gap-4 animate-fade-in">
      {/* Capture Control Pill Bar */}
      <section className="glass-card flex min-w-0 flex-wrap items-center justify-between gap-2.5 rounded-[22px] px-3.5 py-2.5 @lg:px-5 @lg:py-3">
        <div className="flex min-w-0 flex-wrap items-center gap-1.5 @lg:gap-2">
          <span className="inline-flex min-w-0 items-center gap-2 pr-1 font-mono text-[11px] font-semibold text-[#1C1F1B] @lg:text-[11.5px]">
            <span
              className={`h-2.5 w-2.5 shrink-0 rounded-full ${
                connected ? 'bg-[#157A3D]' : 'bg-[#8B8F87]'
              }`}
            />
            <span className="truncate">Saleae Logic 2</span>
            <span className="hidden truncate font-normal text-[#8B8F87] @md:inline">
              {hostLabel}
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
            onClick={() => onStop?.()}
            className="inline-flex h-9 items-center gap-1.5 rounded-full border border-white/90 bg-white/75 px-3.5 text-[12px] font-medium text-[#1C1F1B] transition hover:bg-white"
          >
            <Square className="h-3 w-3" />
            Stop
          </button>

          <button
            type="button"
            onClick={() => onToggleBurst?.(!autoBurst, { mode, rate, duration, trigger })}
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
            onClick={() => onReadI2c?.()}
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
              Window: <span className="text-[#1C1F1B]">0–{totalUs} µs</span>
            </span>
            {waveform?.capture_id && (
              <>
                <span className="text-[#C8CBC3]">·</span>
                <span className="text-[#157A3D]">{waveform.capture_id}</span>
              </>
            )}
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
                {sclTrace ? `${sclTrace.samples?.length ?? 0} pts` : 'Clock'}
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
                {sdaTrace ? `${sdaTrace.samples?.length ?? 0} pts` : 'Data · I2C0'}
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
                      stroke="rgba(128,128,128,0.16)"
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

              <line x1={0} y1={90} x2={canvasWidth} y2={90} stroke="rgba(128,128,128,0.18)" />
              <line x1={0} y1={180} x2={canvasWidth} y2={180} stroke="rgba(128,128,128,0.22)" />

              <path d={sclPath} fill="none" stroke="var(--accent, #F05832)" strokeWidth="1.8" />
              <path d={sdaPath} fill="none" stroke="#157A3D" strokeWidth="1.8" />

              {!waveform?.capture_id && (
                <text
                  x={canvasWidth / 2}
                  y={96}
                  textAnchor="middle"
                  fill="#8B8F87"
                  fontSize="12"
                  fontFamily="JetBrains Mono, monospace"
                >
                  {logicStatus?.error || 'No capture loaded — click Capture to sample Saleae Logic 2'}
                </text>
              )}

              {/* Cursor Line */}
              <line
                x1={cursorUs * scaleX}
                y1={0}
                x2={cursorUs * scaleX}
                y2={180}
                stroke="currentColor"
                strokeWidth="1.25"
                strokeDasharray="3 2"
                opacity="0.65"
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

        {transactions.length === 0 ? (
          <div className="py-6 text-center font-mono text-[11.5px] text-[#8B8F87]">
            No decoded I2C frames yet — click Read I2C after a capture.
          </div>
        ) : (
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
                {transactions.map((tx, idx) => {
                  const id = tx.id ?? idx;
                  const timeUs = Number(tx.timeUs ?? tx.time_us ?? 0);
                  const addr = tx.addr ?? tx.address ?? '0x00';
                  const rw = tx.rw ?? (tx.read ? 'R' : 'W');
                  const payload = tx.payload ?? tx.data ?? '';
                  const ack = tx.ack !== false;
                  const note = tx.note ?? tx.summary ?? '';
                  const selected = selectedTxId === id;
                  return (
                    <tr
                      key={id}
                      onClick={() => {
                        setSelectedTxId(id);
                        setCursorUs(timeUs);
                      }}
                      className={`cursor-pointer transition ${
                        selected ? 'bg-[#FCECE7]/70' : 'hover:bg-white/60'
                      }`}
                    >
                      <td className="py-3 pl-2 font-mono text-[11.5px] text-[#5E625B]">
                        {timeUs.toFixed(1)} µs
                      </td>
                      <td className="py-3 font-mono text-[12px] font-semibold text-[#1C1F1B]">
                        {addr}
                      </td>
                      <td className="py-3">
                        <span
                          className={`inline-flex h-6 w-7 items-center justify-center rounded-full font-mono text-[10.5px] font-semibold ${
                            rw === 'W'
                              ? 'bg-[#E5EFFC] text-[#2F5FA3]'
                              : 'bg-[#EFEEE7] text-[#4D514B]'
                          }`}
                        >
                          {rw}
                        </span>
                      </td>
                      <td className="py-3 font-mono text-[11.5px] text-[#2B2E2A]">
                        {payload}
                      </td>
                      <td className="py-3">
                        <span
                          className={`inline-flex items-center rounded-full px-2.5 py-0.5 font-mono text-[10.5px] font-semibold ${
                            ack
                              ? 'bg-[#E6F3E4] text-[#346238]'
                              : 'bg-[#FCECE7] text-[#C83D1A]'
                          }`}
                        >
                          {ack ? 'ACK' : 'NACK'}
                        </span>
                      </td>
                      <td className="py-3 pr-2 text-[12px] text-[#5E625B]">
                        {note}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </div>
  );
}
