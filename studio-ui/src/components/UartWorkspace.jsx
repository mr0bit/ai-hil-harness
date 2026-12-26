import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Group, Panel, Separator } from 'react-resizable-panels';
import {
  ArrowDown,
  Clock,
  Eraser,
  OctagonX,
  Pin,
  PinOff,
  Plug,
  RotateCcw,
  Trash2,
  Unplug,
} from 'lucide-react';
import useViewportMode from '../hooks/useViewportMode';
import {
  UART_DROP_LABELS,
  buildDefaultUartTree,
  collectUartLeaves,
  collectUartTabs,
  computeUartDropZone,
  filterTreeToPorts,
  groupTabIntoLeaf,
  isValidUartTree,
  removeTabFromTree,
  setLeafActiveTab,
  splitLeafWithTab,
} from '../utils/uartTree';

const UART_TREE_STORAGE_KEY = 'ai-hil:uart-tree';
const UART_SPLITS_STORAGE_KEY = 'ai-hil:uart-split-sizes';

const BAUD_RATES = [9600, 115200, 921600];
const FLOW_MODES = ['None', 'RTS/CTS', 'XON/XOFF'];
const EOL_MODES = ['LF', 'CR', 'CRLF'];

const DEFAULT_CHANNELS = [
  { id: 'COM4', name: 'COM4', role: 'main', subtitle: 'main', baud: 115200, attached: false, eol: 'CRLF', logs: [] },
  { id: 'COM5', name: 'COM5', role: 'wkup', subtitle: 'wkup', baud: 115200, attached: false, eol: 'CRLF', logs: [] },
  { id: 'COM6', name: 'COM6', role: 'mcu', subtitle: 'mcu', baud: 115200, attached: false, eol: 'CRLF', logs: [] },
  { id: 'COM7', name: 'COM7', role: 'm4f', subtitle: 'm4f', baud: 115200, attached: false, eol: 'CRLF', logs: [] },
];

const INITIAL_MOCK_LOGS = {
  main: [
    { ts: '00:00:00.012', text: 'U-Boot SPL 2024.04-ti-g9d23d7a (Jan 12 2026 - 10:14:22 +0000)', type: 'info' },
    { ts: '00:00:00.048', text: "SYSFW ABI: 3.1 (firmware rev 0x000a '10.1.6--v10.01.06 (Fiery Fox)')", type: 'rx' },
    { ts: '00:00:00.119', text: 'SPL initial stack usage: 13408 bytes', type: 'info' },
    { ts: '00:00:00.164', text: 'Trying to boot from DFU', type: 'rx' },
    { ts: '00:00:00.402', text: '\x1b[32mStarting ATF on ARM64 core...\x1b[0m', type: 'pass' },
    { ts: '00:00:00.511', text: 'U-Boot 2024.04-ti-g9d23d7a (Jan 12 2026 - 10:14:22 +0000)', type: 'info' },
    { ts: '00:00:00.588', text: 'SoC:   AM62X SR1.0 GP', type: 'rx' },
    { ts: '00:00:00.601', text: 'Model: Texas Instruments AM625 LP SK', type: 'rx' },
    { ts: '00:00:00.625', text: 'DRAM:  2 GiB (effective 2 GiB)', type: 'rx' },
    { ts: '00:00:00.892', text: 'MMC:   mmc@fa10000: 0, mmc@fa00000: 1', type: 'rx' },
    { ts: '00:00:01.044', text: '\x1b[33mHit any key to stop autoboot:  0\x1b[0m', type: 'warn' },
    { ts: '00:00:01.050', text: '=> ', type: 'prompt' },
  ],
  wkup: [
    { ts: '00:00:00.008', text: '[TIFS] DM Firmware Version: 10.01.06 (WKUP R5F)', type: 'info' },
    { ts: '00:00:00.094', text: '[SCICLIENT] RM/PM init complete — 184 resources ready', type: 'pass' },
    { ts: '00:00:00.210', text: '[WKUP] LPM mailbox listening on IPC ch 0x04', type: 'rx' },
  ],
  mcu: [
    { ts: '00:00:00.015', text: '[MCU_R5F] FreeRTOS V10.5.1 starting (400 MHz)', type: 'info' },
    { ts: '00:00:00.122', text: '[MCU_R5F] CAN0 / I2C0 heartbeat OK', type: 'pass' },
  ],
  m4f: [
    { ts: '00:00:00.021', text: '[M4FSS0_0] Safety island online (400 MHz)', type: 'info' },
    { ts: '00:00:00.105', text: '[M4FSS0_0] ESM error monitor armed', type: 'pass' },
  ],
};

const MOCK_COMMANDS = {
  help: [
    'bdinfo    - print Board Info structure',
    'printenv  - print environment variables',
    'version   - print monitor, compiler and linker version',
    'unlz4     - lz4 uncompress a memory region',
    'reset     - Perform RESET of the CPU',
    'clear     - clear screen (Ctrl+L)',
  ],
  version: [
    'U-Boot 2024.04-ti-g9d23d7a (Jan 12 2026 - 10:14:22 +0000)',
    'aarch64-oe-linux-gcc (GCC) 13.3.0',
    'GNU ld (GNU Binutils) 2.42.0',
  ],
  bdinfo: [
    'boot_params = 0x0000000000000000',
    'DRAM bank   = 0x0000000000000000',
    '-> start    = 0x0000000080000000',
    '-> size     = 0x0000000080000000',
    'fdt_blob    = 0x00000000fded4b70',
  ],
  printenv: [
    'arch=arm',
    'baudrate=115200',
    'board=am62x',
    'board_name=am62x_lp_skevm',
    'bootdelay=2',
    'console=ttyS2,115200n8',
    'loadaddr=0x82000000',
  ],
  unlz4: [
    'unlz4 - lz4 uncompress a memory region',
    'Usage: unlz4 srcaddr dstaddr [dstsize]',
  ],
  reset: [
    'resetting ...',
    '\x1b[32mU-Boot SPL 2024.04-ti-g9d23d7a\x1b[0m',
    'SoC:   AM62X SR1.0 GP',
  ],
};

const ANSI_FG = {
  30: '#484f58',
  31: '#ff7b72',
  32: '#3fb950',
  33: '#d29922',
  34: '#58a6ff',
  35: '#bc8cff',
  36: '#39c5cf',
  37: '#e6edf3',
  90: '#6e7681',
  91: '#ffa198',
  92: '#56d364',
  93: '#e3b341',
  94: '#79c0ff',
  95: '#d2a8ff',
  96: '#56d4dd',
  97: '#ffffff',
};

function nowTs() {
  const d = new Date();
  const p = (n, l = 2) => String(n).padStart(l, '0');
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`;
}

function isCoarsePointer() {
  if (typeof window === 'undefined' || !window.matchMedia) return false;
  return window.matchMedia('(pointer: coarse)').matches;
}

function shortChannelRole(port) {
  const sub = String(port.subtitle || '').trim().toLowerCase();
  if (sub && ['main', 'wkup', 'mcu', 'm4f'].includes(sub)) return sub;
  const r = String(port.role || '').toLowerCase();
  if (r.includes('wkup')) return 'wkup';
  if (r.includes('mcu')) return 'mcu';
  if (r.includes('m4f') || r.includes('main1')) return 'm4f';
  if (r.includes('main')) return 'main';
  return (port.role || 'uart').split(/\s+/)[0].toLowerCase();
}

function formatBytes(n) {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / (1024 * 1024)).toFixed(2)} MB`;
}

function renderAnsiText(text, defaultColor = '#e6edf3') {
  if (!text) return null;
  if (!text.includes('\x1b[')) return text;
  const segments = [];
  const regex = /\x1b\[([0-9;]*)m/g;
  let lastIndex = 0;
  let color = defaultColor;
  let bold = false;
  let dim = false;
  let match;
  while ((match = regex.exec(text)) !== null) {
    if (match.index > lastIndex) {
      segments.push(
        <span
          key={`${lastIndex}-${match.index}`}
          style={{
            color,
            fontWeight: bold ? 600 : undefined,
            opacity: dim ? 0.65 : undefined,
          }}
        >
          {text.slice(lastIndex, match.index)}
        </span>
      );
    }
    const codes = (match[1] || '0').split(';').map((c) => Number(c || 0));
    for (const code of codes) {
      if (code === 0) {
        color = defaultColor;
        bold = false;
        dim = false;
      } else if (code === 1) {
        bold = true;
      } else if (code === 2) {
        dim = true;
      } else if (code === 22) {
        bold = false;
        dim = false;
      } else if (code === 39) {
        color = defaultColor;
      } else if (ANSI_FG[code]) {
        color = ANSI_FG[code];
      }
    }
    lastIndex = regex.lastIndex;
  }
  if (lastIndex < text.length) {
    segments.push(
      <span
        key={`tail-${lastIndex}`}
        style={{
          color,
          fontWeight: bold ? 600 : undefined,
          opacity: dim ? 0.65 : undefined,
        }}
      >
        {text.slice(lastIndex)}
      </span>
    );
  }
  return segments;
}

function getLineColor(type) {
  if (type === 'tx') return '#79c0ff';
  if (type === 'pass') return '#3fb950';
  if (type === 'warn') return '#d29922';
  if (type === 'info') return '#8b949e';
  return '#e6edf3';
}

function readSavedSplitSizes() {
  try {
    const raw = window.localStorage.getItem(UART_SPLITS_STORAGE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === 'object' ? parsed : {};
  } catch {
    return {};
  }
}

function readSavedUartTree() {
  try {
    const raw = window.localStorage.getItem(UART_TREE_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    return isValidUartTree(parsed) ? parsed : null;
  } catch {
    return null;
  }
}

function DropZoneOverlay({ zone }) {
  if (!zone) return null;
  const posClass =
    zone === 'left'
      ? 'inset-y-0 left-0 w-1/2'
      : zone === 'right'
        ? 'inset-y-0 right-0 w-1/2'
        : zone === 'top'
          ? 'inset-x-0 top-0 h-1/2'
          : zone === 'bottom'
            ? 'inset-x-0 bottom-0 h-1/2'
            : 'inset-2';
  return (
    <div
      aria-hidden="true"
      className={`pointer-events-none absolute z-30 flex items-center justify-center border-2 border-dashed border-[#2f81f7] bg-[#2f81f7]/15 ${posClass}`}
    >
      <span className="rounded-[2px] bg-[#2f81f7] px-2 py-0.5 font-mono text-[10.5px] font-semibold text-white">
        {UART_DROP_LABELS[zone] || 'Drop'}
      </span>
    </div>
  );
}

function Vt100Canvas({
  port,
  logs,
  currentLine,
  showTimestamps,
  isFocused,
  onFocusChange,
  onKeyDown,
  onProxyInput,
  onPaste,
  onJumpToLiveRef,
  onInterrupt,
  onTabKey,
  onHistoryNav,
  onEnterKey,
  onAccessoryPaste,
}) {
  const termRef = useRef(null);
  const proxyRef = useRef(null);
  const endRef = useRef(null);
  const stickyBottomRef = useRef(true);
  const [isScrolledUp, setIsScrolledUp] = useState(false);

  const focusTerminal = useCallback(() => {
    if (isCoarsePointer() && proxyRef.current) {
      proxyRef.current.focus({ preventScroll: true });
    } else {
      termRef.current?.focus();
    }
  }, []);

  useEffect(() => {
    if (onJumpToLiveRef) onJumpToLiveRef.current = focusTerminal;
  }, [focusTerminal, onJumpToLiveRef]);

  useEffect(() => {
    stickyBottomRef.current = true;
    setIsScrolledUp(false);
  }, [port.id]);

  useEffect(() => {
    if (stickyBottomRef.current) {
      endRef.current?.scrollIntoView({ behavior: 'auto', block: 'end' });
    }
  }, [logs.length, currentLine, port.id]);

  const handleScroll = () => {
    const el = termRef.current;
    if (!el) return;
    const distance = el.scrollHeight - el.scrollTop - el.clientHeight;
    const atBottom = distance < 28;
    stickyBottomRef.current = atBottom;
    setIsScrolledUp(!atBottom);
  };

  const handleJumpToLive = () => {
    stickyBottomRef.current = true;
    setIsScrolledUp(false);
    endRef.current?.scrollIntoView({ behavior: 'smooth', block: 'end' });
  };

  const lastIdx = logs.length - 1;
  const lastEntry = lastIdx >= 0 ? logs[lastIdx] : null;
  const lastIsPrompt = Boolean(
    lastEntry &&
      (lastEntry.type === 'prompt' || String(lastEntry.text || '').trimEnd().endsWith('=>'))
  );

  return (
    <div className="relative flex min-h-0 flex-1 flex-col overflow-hidden bg-[#0d1117]">
      <div
        ref={termRef}
        tabIndex={0}
        role="textbox"
        aria-label={`${port.name} interactive serial terminal`}
        onFocus={() => onFocusChange?.(true)}
        onBlur={() => onFocusChange?.(false)}
        onClick={focusTerminal}
        onScroll={handleScroll}
        onKeyDown={onKeyDown}
        onPaste={onPaste}
        className="vt100-canvas relative min-h-0 flex-1 cursor-text overflow-y-auto bg-[#0d1117] px-2.5 py-1.5 font-mono text-[13px] leading-[1.35] text-[#e6edf3] outline-none"
      >
        <textarea
          ref={proxyRef}
          value={currentLine}
          onChange={onProxyInput}
          onKeyDown={onKeyDown}
          onPaste={onPaste}
          onFocus={() => onFocusChange?.(true)}
          onBlur={() => onFocusChange?.(false)}
          autoCapitalize="off"
          autoCorrect="off"
          autoComplete="off"
          spellCheck={false}
          aria-label={`${port.name} keyboard input proxy`}
          className="pointer-events-none fixed left-0 top-0 h-[1px] w-[1px] opacity-0"
        />

        {logs.length === 0 ? (
          <div className="flex items-start whitespace-pre-wrap break-all">
            {showTimestamps && (
              <span className="mr-2.5 hidden shrink-0 select-none text-[11.5px] tabular-nums text-[#6e7681] @md:inline">
                {nowTs()}
              </span>
            )}
            <span className="text-[#e6edf3]">
              {currentLine}
              <span
                aria-hidden="true"
                className={`vt100-cursor ${isFocused ? 'vt100-cursor-active' : 'vt100-cursor-idle'}`}
              >
                █
              </span>
            </span>
          </div>
        ) : (
          <div>
            {logs.map((entry, idx) => {
              const isLast = idx === lastIdx;
              const isInlineCursorHere = isLast && lastIsPrompt;
              const baseColor = getLineColor(entry.type);
              const rawText = String(entry.text ?? '');
              const displayText =
                isInlineCursorHere && rawText === '=> '
                  ? '=> '
                  : entry.type === 'tx' && !rawText.startsWith('=>')
                    ? `=> ${rawText}`
                    : rawText;

              return (
                <div
                  key={idx}
                  className="flex min-w-0 items-baseline whitespace-pre-wrap break-all"
                >
                  {showTimestamps && (
                    <span className="mr-2.5 hidden shrink-0 select-none text-[11.5px] tabular-nums text-[#6e7681] @md:inline">
                      {entry.ts}
                    </span>
                  )}
                  <span className="min-w-0 flex-1" style={{ color: baseColor }}>
                    {renderAnsiText(displayText, baseColor)}
                    {isInlineCursorHere && (
                      <>
                        <span style={{ color: '#e6edf3' }}>{currentLine}</span>
                        <span
                          aria-hidden="true"
                          className={`vt100-cursor ${isFocused ? 'vt100-cursor-active' : 'vt100-cursor-idle'}`}
                        >
                          █
                        </span>
                      </>
                    )}
                  </span>
                </div>
              );
            })}

            {!lastIsPrompt && (
              <div className="flex min-w-0 items-baseline whitespace-pre-wrap break-all">
                {showTimestamps && (
                  <span className="mr-2.5 hidden shrink-0 select-none text-[11.5px] tabular-nums text-[#6e7681] @md:inline">
                    {nowTs()}
                  </span>
                )}
                <span className="min-w-0 flex-1 text-[#e6edf3]">
                  {currentLine}
                  <span
                    aria-hidden="true"
                    className={`vt100-cursor ${isFocused ? 'vt100-cursor-active' : 'vt100-cursor-idle'}`}
                  >
                    █
                  </span>
                </span>
              </div>
            )}
          </div>
        )}

        <div ref={endRef} />

        {isScrolledUp && (
          <div className="sticky bottom-2 flex justify-center pt-1">
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                handleJumpToLive();
              }}
              className="inline-flex h-[26px] items-center gap-1 rounded-[2px] border border-[#2f81f7] bg-[#161b22] px-2.5 font-mono text-[11px] font-medium text-[#e6edf3] transition hover:bg-[#1f6feb]"
            >
              <ArrowDown className="h-3 w-3" />
              <span>Jump to Live</span>
            </button>
          </div>
        )}
      </div>

      {/* 38px Touch Accessory Bar (coarse pointer / mobile only) */}
      <div className="uart-touch-bar hidden h-[38px] shrink-0 items-center gap-1 overflow-x-auto border-t border-[#30363d] bg-[#161b22] px-2">
        {[
          { label: 'Ctrl+C', onClick: onInterrupt },
          { label: 'Tab', onClick: onTabKey },
          { label: 'Up', onClick: () => onHistoryNav?.('up') },
          { label: 'Down', onClick: () => onHistoryNav?.('down') },
          { label: 'Enter', onClick: onEnterKey },
          { label: 'Paste', onClick: onAccessoryPaste },
        ].map((key) => (
          <button
            key={key.label}
            type="button"
            onClick={() => {
              key.onClick?.();
              if (key.label !== 'Paste') focusTerminal();
            }}
            className="inline-flex h-[28px] shrink-0 items-center justify-center rounded-[2px] border border-[#30363d] bg-[#0d1117] px-2.5 font-mono text-[11px] text-[#e6edf3] active:border-[#2f81f7]"
          >
            {key.label}
          </button>
        ))}
      </div>
    </div>
  );
}

export default function UartWorkspace({
  ports = [],
  onToggleAttach,
  onSendCommand,
  onInterrupt,
  onClear,
  onCycleEol,
  onKillBusy,
  compact = false,
  selectedPortId = null,
}) {
  const { mode: viewportMode } = useViewportMode();
  const isMobile = viewportMode === 'mobile';

  const effectivePorts = useMemo(
    () => (ports && ports.length > 0 ? ports : DEFAULT_CHANNELS),
    [ports]
  );
  const portIds = useMemo(() => effectivePorts.map((p) => p.id), [effectivePorts]);
  const portById = useMemo(
    () => Object.fromEntries(effectivePorts.map((p) => [p.id, p])),
    [effectivePorts]
  );

  // Nested UART split/tab-group tree (separate from Studio dockTree)
  const [uartTree, setUartTree] = useState(() => {
    const saved = readSavedUartTree();
    if (saved) {
      const filtered = filterTreeToPorts(saved, portIds);
      if (filtered) return filtered;
    }
    return buildDefaultUartTree(portIds);
  });

  const [splitSizes, setSplitSizes] = useState(() => readSavedSplitSizes());
  const [focusedPortId, setFocusedPortId] = useState(
    selectedPortId || effectivePorts[0]?.id || 'COM4'
  );
  const [focusedLeafId, setFocusedLeafId] = useState(() => {
    const leaves = collectUartLeaves(uartTree);
    return leaves[0]?.id || null;
  });

  // Per-port terminal state
  const [lineByPort, setLineByPort] = useState({});
  const [historyByPort, setHistoryByPort] = useState({});
  const [histIdxByPort, setHistIdxByPort] = useState({});
  const [localLogsByPort, setLocalLogsByPort] = useState({});
  const [screenOffsetByPort, setScreenOffsetByPort] = useState({});
  const [showTimestamps, setShowTimestamps] = useState(true);
  const [baudByPort, setBaudByPort] = useState({});
  const [flowByPort, setFlowByPort] = useState({});
  const [eolByPort, setEolByPort] = useState({});
  const [echoByPort, setEchoByPort] = useState({});
  const [txBytesByPort, setTxBytesByPort] = useState({});
  const [confirmClearPort, setConfirmClearPort] = useState(null);
  const [killArmedPort, setKillArmedPort] = useState(null);
  const [cursorFocusedPort, setCursorFocusedPort] = useState(null);

  // Drag & drop state
  const [dragTabId, setDragTabId] = useState(null);
  const [dropTarget, setDropTarget] = useState(null); // { leafId, zone } | null

  const focusFnByPortRef = useRef({});

  // Sync tree when configured port list changes (keep user's layout when ports overlap)
  useEffect(() => {
    setUartTree((prev) => {
      if (!prev) return buildDefaultUartTree(portIds);
      const filtered = filterTreeToPorts(prev, portIds);
      if (filtered) return filtered;
      return buildDefaultUartTree(portIds);
    });
  }, [portIds]);

  // Persist UART tree & split sizes ONLY on desktop/tablet (never overwrite from <768px mobile)
  useEffect(() => {
    if (isMobile) return;
    try {
      if (uartTree) {
        window.localStorage.setItem(UART_TREE_STORAGE_KEY, JSON.stringify(uartTree));
      } else {
        window.localStorage.removeItem(UART_TREE_STORAGE_KEY);
      }
    } catch {
      // ignore storage errors
    }
  }, [uartTree, isMobile]);

  useEffect(() => {
    if (isMobile) return;
    try {
      window.localStorage.setItem(UART_SPLITS_STORAGE_KEY, JSON.stringify(splitSizes));
    } catch {
      // ignore storage errors
    }
  }, [splitSizes, isMobile]);

  useEffect(() => {
    if (!selectedPortId || !portById[selectedPortId]) return;
    setFocusedPortId(selectedPortId);
    setUartTree((prev) => {
      if (!prev) return buildDefaultUartTree([selectedPortId]);
      const leaves = collectUartLeaves(prev);
      const containing = leaves.find((l) => l.tabs.includes(selectedPortId));
      if (containing) {
        setFocusedLeafId(containing.id);
        return setLeafActiveTab(prev, containing.id, selectedPortId);
      }
      if (leaves[0]) {
        setFocusedLeafId(leaves[0].id);
        return groupTabIntoLeaf(prev, leaves[0].id, selectedPortId);
      }
      return buildDefaultUartTree([selectedPortId]);
    });
  }, [selectedPortId, portById]);

  useEffect(() => {
    if (!killArmedPort) return undefined;
    const t = setTimeout(() => setKillArmedPort(null), 3500);
    return () => clearTimeout(t);
  }, [killArmedPort]);

  useEffect(() => {
    if (!confirmClearPort) return undefined;
    const onKey = (e) => {
      if (e.key === 'Escape') setConfirmClearPort(null);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [confirmClearPort]);

  const pinnedTabIds = useMemo(() => collectUartTabs(uartTree), [uartTree]);
  const unpinnedPorts = useMemo(
    () => effectivePorts.filter((p) => !pinnedTabIds.includes(p.id)),
    [effectivePorts, pinnedTabIds]
  );

  const getLogsForPort = useCallback(
    (p) => {
      const liveLogs = p.logs || [];
      if (liveLogs.length > 0) return liveLogs;
      const roleKey = shortChannelRole(p);
      return localLogsByPort[p.id] ?? INITIAL_MOCK_LOGS[roleKey] ?? [];
    },
    [localLogsByPort]
  );

  const appendLocalLines = useCallback(
    (p, entries) => {
      const roleKey = shortChannelRole(p);
      setLocalLogsByPort((prev) => {
        const existing = prev[p.id] ?? INITIAL_MOCK_LOGS[roleKey] ?? [];
        return { ...prev, [p.id]: [...existing, ...entries].slice(-500) };
      });
    },
    []
  );

  const handleClearScreen = useCallback(
    (p) => {
      const base = getLogsForPort(p);
      setScreenOffsetByPort((prev) => ({ ...prev, [p.id]: base.length }));
      focusFnByPortRef.current[p.id]?.();
    },
    [getLogsForPort]
  );

  const handleClearScrollback = useCallback(
    (p) => {
      setLocalLogsByPort((prev) => ({ ...prev, [p.id]: [] }));
      setScreenOffsetByPort((prev) => ({ ...prev, [p.id]: 0 }));
      if (ports.length > 0 && onClear) onClear(p.id);
      setConfirmClearPort(null);
      focusFnByPortRef.current[p.id]?.();
    },
    [onClear, ports.length]
  );

  const handleCommitLine = useCallback(
    (p, raw) => {
      const trimmed = raw.trim();
      const activeEol = eolByPort[p.id] ?? p.eol ?? 'CRLF';
      const eolBytes = activeEol === 'CRLF' ? 2 : 1;
      setTxBytesByPort((prev) => ({
        ...prev,
        [p.id]: (prev[p.id] ?? 0) + raw.length + eolBytes,
      }));
      if (trimmed) {
        setHistoryByPort((prev) => {
          const existing = prev[p.id] ?? [];
          if (existing[existing.length - 1] === trimmed) return prev;
          return { ...prev, [p.id]: [...existing.slice(-49), trimmed] };
        });
      }
      if (trimmed.toLowerCase() === 'clear') {
        handleClearScreen(p);
        setLineByPort((prev) => ({ ...prev, [p.id]: '' }));
        setHistIdxByPort((prev) => ({ ...prev, [p.id]: -1 }));
        return;
      }
      const liveLogs = p.logs || [];
      if (p.attached && ports.length > 0 && onSendCommand) {
        onSendCommand(p.id, trimmed);
        if (echoByPort[p.id] && trimmed) {
          appendLocalLines(p, [{ ts: nowTs(), text: `=> ${trimmed}`, type: 'tx' }]);
        }
      } else {
        const ts = nowTs();
        const lower = trimmed.toLowerCase().split(/\s+/)[0];
        const echoEntry = { ts, text: `=> ${raw}`, type: 'tx' };
        const respLines = [];
        if (trimmed) {
          if (MOCK_COMMANDS[lower]) {
            for (const l of MOCK_COMMANDS[lower]) {
              respLines.push({ ts, text: l, type: 'rx' });
            }
          } else {
            respLines.push({
              ts,
              text: `Unknown command '${lower}' - try 'help'`,
              type: 'warn',
            });
          }
        }
        if (liveLogs.length === 0) {
          appendLocalLines(p, [
            echoEntry,
            ...respLines,
            { ts: nowTs(), text: '=> ', type: 'prompt' },
          ]);
        }
      }
      setLineByPort((prev) => ({ ...prev, [p.id]: '' }));
      setHistIdxByPort((prev) => ({ ...prev, [p.id]: -1 }));
    },
    [appendLocalLines, echoByPort, eolByPort, handleClearScreen, onSendCommand, ports.length]
  );

  const handleInterruptPort = useCallback(
    (p) => {
      const cur = lineByPort[p.id] ?? '';
      setTxBytesByPort((prev) => ({ ...prev, [p.id]: (prev[p.id] ?? 0) + 1 }));
      if (p.attached && ports.length > 0 && onInterrupt) {
        onInterrupt(p.id, cur);
      } else if ((p.logs || []).length === 0) {
        appendLocalLines(p, [
          { ts: nowTs(), text: `${cur}^C`, type: 'warn' },
          { ts: nowTs(), text: '=> ', type: 'prompt' },
        ]);
      }
      setLineByPort((prev) => ({ ...prev, [p.id]: '' }));
      setHistIdxByPort((prev) => ({ ...prev, [p.id]: -1 }));
    },
    [appendLocalLines, lineByPort, onInterrupt, ports.length]
  );

  const handleHistoryNavPort = useCallback(
    (p, direction) => {
      const hist = historyByPort[p.id] ?? [];
      if (hist.length === 0) return;
      const curIdx = histIdxByPort[p.id] ?? -1;
      if (direction === 'up') {
        const nextIdx = curIdx === -1 ? hist.length - 1 : Math.max(0, curIdx - 1);
        setHistIdxByPort((prev) => ({ ...prev, [p.id]: nextIdx }));
        setLineByPort((prev) => ({ ...prev, [p.id]: hist[nextIdx] }));
      } else if (curIdx !== -1) {
        const nextIdx = curIdx + 1;
        if (nextIdx >= hist.length) {
          setHistIdxByPort((prev) => ({ ...prev, [p.id]: -1 }));
          setLineByPort((prev) => ({ ...prev, [p.id]: '' }));
        } else {
          setHistIdxByPort((prev) => ({ ...prev, [p.id]: nextIdx }));
          setLineByPort((prev) => ({ ...prev, [p.id]: hist[nextIdx] }));
        }
      }
    },
    [histIdxByPort, historyByPort]
  );

  const makeKeyHandler = (p) => (e) => {
    const cur = lineByPort[p.id] ?? '';
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'l') {
      e.preventDefault();
      handleClearScreen(p);
      return;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'c') {
      const hasSel = window.getSelection()?.toString();
      if (!hasSel) {
        e.preventDefault();
        handleInterruptPort(p);
      }
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === 'Enter') {
      e.preventDefault();
      handleCommitLine(p, cur);
    } else if (e.key === 'Backspace') {
      e.preventDefault();
      setLineByPort((prev) => ({ ...prev, [p.id]: cur.slice(0, -1) }));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      handleHistoryNavPort(p, 'up');
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      handleHistoryNavPort(p, 'down');
    } else if (e.key === 'Tab') {
      e.preventDefault();
      setLineByPort((prev) => ({ ...prev, [p.id]: `${cur}  ` }));
    } else if (e.key.length === 1) {
      e.preventDefault();
      setLineByPort((prev) => ({ ...prev, [p.id]: cur + e.key }));
    }
  };

  const makePasteText = (p, text) => {
    if (!text) return;
    const cur = lineByPort[p.id] ?? '';
    const lines = text.replace(/\r\n/g, '\n').replace(/\r/g, '\n').split('\n');
    if (lines.length === 1) {
      setLineByPort((prev) => ({ ...prev, [p.id]: cur + lines[0] }));
      return;
    }
    const first = cur + lines[0];
    if (first.trim()) handleCommitLine(p, first);
    for (let i = 1; i < lines.length - 1; i += 1) {
      handleCommitLine(p, lines[i]);
    }
    setLineByPort((prev) => ({ ...prev, [p.id]: lines[lines.length - 1] }));
  };

  const handleUnpinTab = (tabId) => {
    setUartTree((prev) => removeTabFromTree(prev, tabId));
    if (focusedPortId === tabId) {
      const remaining = pinnedTabIds.filter((t) => t !== tabId);
      setFocusedPortId(remaining[0] || effectivePorts[0]?.id || 'COM4');
    }
  };

  const handlePinTab = (tabId, targetLeafId = null, side = 'center') => {
    setFocusedPortId(tabId);
    setUartTree((prev) => {
      if (!prev) return buildDefaultUartTree([tabId]);
      const leaves = collectUartLeaves(prev);
      const target =
        targetLeafId && leaves.some((l) => l.id === targetLeafId)
          ? targetLeafId
          : focusedLeafId && leaves.some((l) => l.id === focusedLeafId)
            ? focusedLeafId
            : leaves[0]?.id;
      if (!target) return buildDefaultUartTree([tabId]);
      return side === 'center'
        ? groupTabIntoLeaf(prev, target, tabId)
        : splitLeafWithTab(prev, target, tabId, side);
    });
  };

  const handleResetLayout = () => {
    const def = buildDefaultUartTree(portIds);
    setUartTree(def);
    setSplitSizes({});
    if (!isMobile) {
      try {
        window.localStorage.removeItem(UART_SPLITS_STORAGE_KEY);
      } catch {
        // ignore
      }
    }
    if (portIds[0]) setFocusedPortId(portIds[0]);
    if (def?.id) setFocusedLeafId(def.id);
  };

  const handleDragStartTab = (tabId) => (e) => {
    setDragTabId(tabId);
    try {
      e.dataTransfer.setData('text/plain', tabId);
      e.dataTransfer.effectAllowed = 'move';
    } catch {
      // ignore
    }
  };

  const handleDragEnd = () => {
    setDragTabId(null);
    setDropTarget(null);
  };

  const handlePaneDragOver = (leafId) => (e) => {
    e.preventDefault();
    if (!dragTabId) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const zone = computeUartDropZone(e.clientX, e.clientY, rect);
    setDropTarget((prev) =>
      prev && prev.leafId === leafId && prev.zone === zone ? prev : { leafId, zone }
    );
  };

  const handlePaneDrop = (leafId) => (e) => {
    e.preventDefault();
    const tabId = dragTabId || e.dataTransfer?.getData('text/plain');
    if (tabId && portById[tabId]) {
      const rect = e.currentTarget.getBoundingClientRect();
      const zone = computeUartDropZone(e.clientX, e.clientY, rect);
      setUartTree((prev) =>
        zone === 'center'
          ? groupTabIntoLeaf(prev, leafId, tabId)
          : splitLeafWithTab(prev, leafId, tabId, zone)
      );
      setFocusedPortId(tabId);
      setFocusedLeafId(leafId);
    }
    setDragTabId(null);
    setDropTarget(null);
  };

  const handleSplitLayoutChanged = useCallback((splitId, layout) => {
    setSplitSizes((prev) => ({ ...prev, [splitId]: layout }));
  }, []);

  const handleKillClick = (p) => {
    if (isCoarsePointer() && killArmedPort !== p.id) {
      setKillArmedPort(p.id);
      return;
    }
    setKillArmedPort(null);
    onKillBusy?.(p.id);
  };

  // Telemetry for the currently focused UART pane
  const focusedPort = portById[focusedPortId] ?? effectivePorts[0];
  const focusedBaud = baudByPort[focusedPort.id] ?? focusedPort.baud ?? 115200;
  const focusedFlow = flowByPort[focusedPort.id] ?? 'None';
  const focusedEol = eolByPort[focusedPort.id] ?? focusedPort.eol ?? 'CRLF';
  const focusedEcho = Boolean(echoByPort[focusedPort.id]);
  const focusedLogs = getLogsForPort(focusedPort);
  const focusedRxBytes = useMemo(
    () =>
      focusedLogs.reduce(
        (acc, entry) => acc + (entry.type === 'tx' ? 0 : String(entry.text || '').length + 1),
        0
      ),
    [focusedLogs]
  );
  const focusedTxBytes = txBytesByPort[focusedPort.id] ?? 0;

  const renderStatusBar = () => (
    <div className="vt100-statusbar flex h-[24px] shrink-0 items-center justify-between gap-2 overflow-x-auto border-t border-[#30363d] bg-[#161b22] px-2.5 font-mono text-[11px] leading-none text-[#8b949e]">
      <div className="flex shrink-0 items-center gap-2">
        <span className="inline-flex items-center gap-1.5 text-[#e6edf3]">
          <span
            className="h-[6px] w-[6px] shrink-0 rounded-full"
            style={{ backgroundColor: focusedPort.attached ? '#3fb950' : '#6e7681' }}
          />
          <button
            type="button"
            onClick={() => {
              const next = BAUD_RATES[(BAUD_RATES.indexOf(focusedBaud) + 1) % BAUD_RATES.length];
              setBaudByPort((prev) => ({ ...prev, [focusedPort.id]: next }));
            }}
            title="Click to cycle baud rate (9600 / 115200 / 921600)"
            className="rounded-[2px] px-1 py-0.5 tabular-nums transition-colors hover:bg-[#30363d] hover:text-[#e6edf3]"
          >
            {focusedPort.name} | {focusedBaud} 8-N-1
          </button>
        </span>
        <span className="text-[#30363d]">|</span>
        <button
          type="button"
          onClick={() => {
            const next = FLOW_MODES[(FLOW_MODES.indexOf(focusedFlow) + 1) % FLOW_MODES.length];
            setFlowByPort((prev) => ({ ...prev, [focusedPort.id]: next }));
          }}
          title="Click to cycle flow control (None / RTS/CTS / XON/XOFF)"
          className="rounded-[2px] px-1 py-0.5 transition-colors hover:bg-[#30363d] hover:text-[#e6edf3]"
        >
          Flow: {focusedFlow}
        </button>
        <span className="text-[#30363d]">|</span>
        <button
          type="button"
          onClick={() => {
            const next = EOL_MODES[(EOL_MODES.indexOf(focusedEol) + 1) % EOL_MODES.length];
            setEolByPort((prev) => ({ ...prev, [focusedPort.id]: next }));
            onCycleEol?.(focusedPort.id);
          }}
          title="Click to cycle line ending (LF / CR / CRLF)"
          className="rounded-[2px] px-1 py-0.5 text-[#e6edf3] transition-colors hover:bg-[#30363d]"
        >
          {focusedEol}
        </button>
        <span className="text-[#30363d]">|</span>
        <button
          type="button"
          onClick={() => setEchoByPort((prev) => ({ ...prev, [focusedPort.id]: !focusedEcho }))}
          title="Toggle local echo"
          className="rounded-[2px] px-1 py-0.5 transition-colors hover:bg-[#30363d] hover:text-[#e6edf3]"
          style={{ color: focusedEcho ? '#2f81f7' : undefined }}
        >
          Echo: {focusedEcho ? 'On' : 'Off'}
        </button>
      </div>
      <div className="flex shrink-0 items-center gap-2.5 tabular-nums">
        <span>
          TX: <span className="text-[#e6edf3]">{formatBytes(focusedTxBytes)}</span>
        </span>
        <span>
          RX: <span className="text-[#e6edf3]">{formatBytes(focusedRxBytes)}</span>
        </span>
      </div>
    </div>
  );

  // =========================================================================
  // MOBILE (<768px): Single-pane tab switcher (no cramped splits on phone)
  // =========================================================================
  if (isMobile) {
    const mobilePort = focusedPort;
    const baseLogs = getLogsForPort(mobilePort);
    const offset = Math.min(screenOffsetByPort[mobilePort.id] ?? 0, baseLogs.length);
    const visibleLogs = baseLogs.slice(offset);

    return (
      <div
        className="vt100-terminal @container flex h-full min-h-[200px] min-w-0 flex-1 flex-col overflow-hidden"
        data-compact={compact ? 'true' : 'false'}
      >
        <div className="vt100-tabbar flex h-[36px] shrink-0 items-center justify-between border-b border-[#30363d] bg-[#161b22]">
          <div className="flex h-full min-w-0 flex-1 items-center overflow-x-auto">
            {effectivePorts.map((p) => {
              const active = p.id === mobilePort.id;
              return (
                <button
                  key={p.id}
                  type="button"
                  onClick={() => setFocusedPortId(p.id)}
                  className={`relative flex h-full shrink-0 items-center gap-1.5 rounded-[2px] border-r border-[#30363d] px-2.5 font-mono text-[11.5px] leading-none ${
                    active ? 'bg-[#0d1117] text-[#e6edf3]' : 'bg-[#161b22] text-[#8b949e]'
                  }`}
                >
                  {active && (
                    <span className="absolute inset-x-0 top-0 h-[2px] bg-[#2f81f7]" />
                  )}
                  <span
                    className="h-[6px] w-[6px] shrink-0 rounded-full"
                    style={{ backgroundColor: p.attached ? '#3fb950' : '#6e7681' }}
                  />
                  <span className="font-semibold">{p.name}</span>
                  <span className="text-[#6e7681]">{shortChannelRole(p)}</span>
                </button>
              );
            })}
          </div>
          <div className="flex shrink-0 items-center gap-0.5 px-1">
            <button
              type="button"
              onClick={() => onToggleAttach?.(mobilePort.id)}
              title={mobilePort.attached ? 'Disconnect' : 'Connect'}
              className="vt100-icon-btn inline-flex h-[32px] w-[32px] items-center justify-center rounded-[2px]"
              style={{ color: mobilePort.attached ? '#3fb950' : '#8b949e' }}
            >
              {mobilePort.attached ? <Unplug className="h-3.5 w-3.5" /> : <Plug className="h-3.5 w-3.5" />}
            </button>
            <button
              type="button"
              onClick={() => handleKillClick(mobilePort)}
              title="Force-release port (kill external process holding COM lock, e.g. TeraTerm)"
              className="vt100-icon-btn inline-flex h-[32px] w-[32px] items-center justify-center rounded-[2px]"
              style={{ color: killArmedPort === mobilePort.id ? '#ff7b72' : '#8b949e' }}
            >
              <OctagonX className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={() => handleClearScreen(mobilePort)}
              title="Clear Screen (Ctrl+L)"
              className="vt100-icon-btn inline-flex h-[32px] w-[32px] items-center justify-center rounded-[2px] text-[#8b949e]"
            >
              <Eraser className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <Vt100Canvas
          port={mobilePort}
          logs={visibleLogs}
          currentLine={lineByPort[mobilePort.id] ?? ''}
          showTimestamps={showTimestamps}
          isFocused={cursorFocusedPort === mobilePort.id}
          onFocusChange={(v) => setCursorFocusedPort(v ? mobilePort.id : null)}
          onKeyDown={makeKeyHandler(mobilePort)}
          onProxyInput={(e) => {
            const val = e.target.value;
            if (val.includes('\n')) {
              const parts = val.replace(/\r\n/g, '\n').replace(/\r/g, '\n').split('\n');
              for (let i = 0; i < parts.length - 1; i += 1) handleCommitLine(mobilePort, parts[i]);
              setLineByPort((prev) => ({ ...prev, [mobilePort.id]: parts[parts.length - 1] }));
            } else {
              setLineByPort((prev) => ({ ...prev, [mobilePort.id]: val }));
            }
          }}
          onPaste={(e) => {
            const text = e.clipboardData?.getData('text');
            if (text) {
              e.preventDefault();
              makePasteText(mobilePort, text);
            }
          }}
          onJumpToLiveRef={{ current: null }}
          onInterrupt={() => handleInterruptPort(mobilePort)}
          onTabKey={() =>
            setLineByPort((prev) => ({ ...prev, [mobilePort.id]: `${prev[mobilePort.id] ?? ''}  ` }))
          }
          onHistoryNav={(dir) => handleHistoryNavPort(mobilePort, dir)}
          onEnterKey={() => handleCommitLine(mobilePort, lineByPort[mobilePort.id] ?? '')}
          onAccessoryPaste={async () => {
            try {
              const text = await navigator.clipboard?.readText?.();
              if (text) makePasteText(mobilePort, text);
            } catch {
              // ignore
            }
          }}
        />
        {renderStatusBar()}
      </div>
    );
  }

  // =========================================================================
  // DESKTOP / TABLET: Recursive Split Tree + Tab Groups + Unpinned Bar
  // =========================================================================
  const renderLeafPane = (node) => {
    const activePort = portById[node.activeTab] ?? portById[node.tabs[0]] ?? effectivePorts[0];
    const isPaneFocused = focusedPortId === activePort.id && focusedLeafId === node.id;
    const baseLogs = getLogsForPort(activePort);
    const offset = Math.min(screenOffsetByPort[activePort.id] ?? 0, baseLogs.length);
    const visibleLogs = baseLogs.slice(offset);
    const isDropHere = dropTarget?.leafId === node.id;

    return (
      <div
        className="vt100-leaf relative flex h-full min-h-[96px] min-w-[140px] flex-1 flex-col overflow-hidden bg-[#0d1117]"
        onMouseDown={() => {
          setFocusedPortId(activePort.id);
          setFocusedLeafId(node.id);
        }}
        onDragOver={handlePaneDragOver(node.id)}
        onDragLeave={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget)) {
            setDropTarget((prev) => (prev?.leafId === node.id ? null : prev));
          }
        }}
        onDrop={handlePaneDrop(node.id)}
      >
        {/* 24px Per-Pane Draggable Header */}
        <div
          className="vt100-pane-header relative flex h-[24px] shrink-0 items-center justify-between border-b border-[#30363d] bg-[#161b22]"
        >
          {isPaneFocused && (
            <span
              aria-hidden="true"
              className="pointer-events-none absolute inset-x-0 top-0 z-10 h-[2px] bg-[#2f81f7]"
            />
          )}

          <div className="flex h-full min-w-0 flex-1 items-center overflow-x-auto">
            {node.tabs.map((tabId) => {
              const p = portById[tabId];
              if (!p) return null;
              const isTabActive = tabId === activePort.id;
              return (
                <button
                  key={tabId}
                  type="button"
                  draggable
                  onDragStart={handleDragStartTab(tabId)}
                  onDragEnd={handleDragEnd}
                  onClick={() => {
                    setUartTree((prev) => setLeafActiveTab(prev, node.id, tabId));
                    setFocusedPortId(tabId);
                    setFocusedLeafId(node.id);
                  }}
                  title={`Drag ${p.name} to split or group into another pane`}
                  className={`flex h-full shrink-0 cursor-grab items-center gap-1.5 rounded-[2px] border-r border-[#30363d] px-2 font-mono text-[11px] leading-none transition-colors active:cursor-grabbing ${
                    isTabActive
                      ? 'bg-[#0d1117] text-[#e6edf3]'
                      : 'bg-[#161b22] text-[#8b949e] hover:bg-[#1c2128] hover:text-[#e6edf3]'
                  }`}
                >
                  <span
                    className="h-[6px] w-[6px] shrink-0 rounded-full"
                    style={{ backgroundColor: p.attached ? '#3fb950' : '#6e7681' }}
                  />
                  <span className="font-semibold">{p.name}</span>
                  <span className={isTabActive ? 'text-[#8b949e]' : 'text-[#6e7681]'}>
                    {shortChannelRole(p)}
                  </span>
                </button>
              );
            })}
          </div>

          <div className="flex shrink-0 items-center gap-0.5 px-1">
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                onToggleAttach?.(activePort.id);
              }}
              title={activePort.attached ? `Disconnect ${activePort.name}` : `Connect ${activePort.name}`}
              className="inline-flex h-[20px] w-[20px] items-center justify-center rounded-[2px] hover:bg-[#30363d]"
              style={{ color: activePort.attached ? '#3fb950' : '#8b949e' }}
            >
              {activePort.attached ? <Unplug className="h-3 w-3" /> : <Plug className="h-3 w-3" />}
            </button>

            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                handleKillClick(activePort);
              }}
              title="Force-release port (kill external process holding COM lock, e.g. TeraTerm)"
              className="inline-flex h-[20px] w-[20px] items-center justify-center rounded-[2px] hover:bg-[#30363d]"
              style={{ color: killArmedPort === activePort.id ? '#ff7b72' : '#8b949e' }}
            >
              <OctagonX className="h-3 w-3" />
            </button>

            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                handleClearScreen(activePort);
              }}
              title="Clear Screen (Ctrl+L)"
              className="inline-flex h-[20px] w-[20px] items-center justify-center rounded-[2px] text-[#8b949e] hover:bg-[#30363d] hover:text-[#e6edf3]"
            >
              <Eraser className="h-3 w-3" />
            </button>

            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                setConfirmClearPort((prev) => (prev === activePort.id ? null : activePort.id));
              }}
              title="Clear Scrollback Buffer"
              className="inline-flex h-[20px] w-[20px] items-center justify-center rounded-[2px] hover:bg-[#30363d]"
              style={{ color: confirmClearPort === activePort.id ? '#ff7b72' : '#8b949e' }}
            >
              <Trash2 className="h-3 w-3" />
            </button>

            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                handleUnpinTab(activePort.id);
              }}
              title={`Unpin ${activePort.name} to top bar`}
              aria-label={`Unpin ${activePort.name}`}
              className="inline-flex h-[20px] w-[20px] items-center justify-center rounded-[2px] text-[#8b949e] hover:bg-[#30363d] hover:text-[#e6edf3]"
            >
              <PinOff className="h-3 w-3" />
            </button>
          </div>
        </div>

        {confirmClearPort === activePort.id && (
          <div
            role="alertdialog"
            className="flex shrink-0 items-center justify-between gap-2 border-b border-[#30363d] bg-[#161b22] px-2.5 py-1 font-mono text-[11px] text-[#e6edf3]"
          >
            <span>Clear {activePort.name} scrollback?</span>
            <div className="flex items-center gap-1">
              <button
                type="button"
                onClick={() => setConfirmClearPort(null)}
                className="rounded-[2px] border border-[#30363d] bg-[#0d1117] px-2 py-0.5 text-[10.5px] text-[#8b949e] hover:text-[#e6edf3]"
              >
                Cancel
              </button>
              <button
                type="button"
                onClick={() => handleClearScrollback(activePort)}
                className="rounded-[2px] bg-[#da3633] px-2 py-0.5 text-[10.5px] font-semibold text-white"
              >
                Clear
              </button>
            </div>
          </div>
        )}

        <Vt100Canvas
          port={activePort}
          logs={visibleLogs}
          currentLine={lineByPort[activePort.id] ?? ''}
          showTimestamps={showTimestamps}
          isFocused={cursorFocusedPort === activePort.id}
          onFocusChange={(v) => {
            setCursorFocusedPort(v ? activePort.id : null);
            if (v) {
              setFocusedPortId(activePort.id);
              setFocusedLeafId(node.id);
            }
          }}
          onKeyDown={makeKeyHandler(activePort)}
          onProxyInput={(e) => {
            const val = e.target.value;
            if (val.includes('\n')) {
              const parts = val.replace(/\r\n/g, '\n').replace(/\r/g, '\n').split('\n');
              for (let i = 0; i < parts.length - 1; i += 1) handleCommitLine(activePort, parts[i]);
              setLineByPort((prev) => ({ ...prev, [activePort.id]: parts[parts.length - 1] }));
            } else {
              setLineByPort((prev) => ({ ...prev, [activePort.id]: val }));
            }
          }}
          onPaste={(e) => {
            const text = e.clipboardData?.getData('text');
            if (text) {
              e.preventDefault();
              makePasteText(activePort, text);
            }
          }}
          onJumpToLiveRef={
            focusFnByPortRef.current[activePort.id]
              ? { current: focusFnByPortRef.current[activePort.id] }
              : {
                  set current(fn) {
                    focusFnByPortRef.current[activePort.id] = fn;
                  },
                }
          }
          onInterrupt={() => handleInterruptPort(activePort)}
          onTabKey={() =>
            setLineByPort((prev) => ({ ...prev, [activePort.id]: `${prev[activePort.id] ?? ''}  ` }))
          }
          onHistoryNav={(dir) => handleHistoryNavPort(activePort, dir)}
          onEnterKey={() => handleCommitLine(activePort, lineByPort[activePort.id] ?? '')}
          onAccessoryPaste={async () => {
            try {
              const text = await navigator.clipboard?.readText?.();
              if (text) makePasteText(activePort, text);
            } catch {
              // ignore
            }
          }}
        />

        {isDropHere && <DropZoneOverlay zone={dropTarget.zone} />}
      </div>
    );
  };

  const renderTree = (node) => {
    if (!node) return null;
    if (node.type === 'leaf') return renderLeafPane(node);

    const isHorizontal = node.orientation === 'horizontal';
    return (
      <Group
        key={node.id}
        id={node.id}
        orientation={node.orientation}
        defaultLayout={splitSizes[node.id]}
        onLayoutChanged={(layout) => handleSplitLayoutChanged(node.id, layout)}
        className="h-full min-h-0 w-full"
      >
        <Panel
          id={`${node.id}-a`}
          defaultSize="50%"
          minSize={15}
          className="flex min-h-0 min-w-0 flex-col overflow-hidden"
        >
          {renderTree(node.children[0])}
        </Panel>
        <Separator
          id={`sep-${node.id}`}
          className={`vt100-sep ${isHorizontal ? 'vt100-sep-v' : 'vt100-sep-h'}`}
        />
        <Panel
          id={`${node.id}-b`}
          defaultSize="50%"
          minSize={15}
          className="flex min-h-0 min-w-0 flex-col overflow-hidden"
        >
          {renderTree(node.children[1])}
        </Panel>
      </Group>
    );
  };

  return (
    <div
      className="vt100-terminal @container flex h-full min-h-[200px] min-w-0 flex-1 flex-col overflow-hidden"
      data-compact={compact ? 'true' : 'false'}
    >
      {/* 28px Top Unpinned Channel Strip + Global Controls */}
      <div className="vt100-tabbar flex h-[28px] shrink-0 items-center justify-between gap-2 border-b border-[#30363d] bg-[#161b22] px-2">
        <div className="flex h-full min-w-0 flex-1 items-center gap-1 overflow-x-auto">
          {unpinnedPorts.length === 0 ? (
            <span className="truncate font-mono text-[10.5px] text-[#6e7681]">
              Drag any tab to split (L/R/T/B) or group (Center)
            </span>
          ) : (
            unpinnedPorts.map((p) => (
              <button
                key={p.id}
                type="button"
                draggable
                onDragStart={handleDragStartTab(p.id)}
                onDragEnd={handleDragEnd}
                onClick={() => handlePinTab(p.id)}
                title={`Click to pin ${p.name} or drag onto a pane`}
                className="inline-flex h-[20px] shrink-0 cursor-pointer items-center gap-1.5 rounded-[2px] border border-[#30363d] bg-[#0d1117] px-2 font-mono text-[11px] leading-none text-[#e6edf3] hover:border-[#2f81f7]"
              >
                <span
                  className="h-[6px] w-[6px] shrink-0 rounded-full"
                  style={{ backgroundColor: p.attached ? '#3fb950' : '#6e7681' }}
                />
                <Pin className="h-2.5 w-2.5 text-[#8b949e]" />
                <span>{p.name}</span>
                <span className="text-[#6e7681]">{shortChannelRole(p)}</span>
              </button>
            ))
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1">
          <button
            type="button"
            onClick={() => setShowTimestamps((v) => !v)}
            title={showTimestamps ? 'Hide timestamps' : 'Show timestamps'}
            aria-label="Toggle timestamps"
            aria-pressed={showTimestamps}
            className="vt100-icon-btn inline-flex h-[20px] w-[20px] items-center justify-center rounded-[2px] hover:bg-[#30363d]"
            style={{ color: showTimestamps ? '#2f81f7' : '#8b949e' }}
          >
            <Clock className="h-3.5 w-3.5" strokeWidth={1.75} />
          </button>
          <button
            type="button"
            onClick={handleResetLayout}
            title="Reset UART Layout"
            aria-label="Reset UART layout"
            className="vt100-icon-btn inline-flex h-[20px] items-center gap-1 rounded-[2px] px-1.5 font-mono text-[10.5px] text-[#8b949e] hover:bg-[#30363d] hover:text-[#e6edf3]"
          >
            <RotateCcw className="h-3 w-3" strokeWidth={1.75} />
            <span className="hidden @md:inline">Reset</span>
          </button>
        </div>
      </div>

      {/* Main Nested Resizable Split Area */}
      <div
        className="relative flex min-h-0 flex-1 flex-col overflow-hidden bg-[#0d1117]"
        onDragOver={(e) => {
          if (!uartTree && dragTabId) e.preventDefault();
        }}
        onDrop={(e) => {
          if (!uartTree && dragTabId) {
            e.preventDefault();
            handlePinTab(dragTabId);
            setDragTabId(null);
            setDropTarget(null);
          }
        }}
      >
        {uartTree ? (
          renderTree(uartTree)
        ) : (
          <div className="flex h-full flex-col items-center justify-center gap-2 font-mono text-[12px] text-[#6e7681]">
            <span>All UART channels are unpinned.</span>
            <button
              type="button"
              onClick={handleResetLayout}
              className="rounded-[2px] border border-[#30363d] bg-[#161b22] px-3 py-1 text-[11.5px] text-[#e6edf3] hover:border-[#2f81f7]"
            >
              Restore All Channels
            </button>
          </div>
        )}
      </div>

      {/* Shared 24px Bottom Telemetry Bar tracking focused UART pane */}
      {renderStatusBar()}
    </div>
  );
}
