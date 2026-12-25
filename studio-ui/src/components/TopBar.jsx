import React, { useEffect, useRef, useState } from 'react';
import {
  Check,
  ChevronDown,
  Copy,
  Rocket,
  Search,
  Settings,
  Unplug,
} from 'lucide-react';
import { BOARD_INFO as DEFAULT_BOARD_INFO } from '../data/mockBench';

export function HilHarnessLogo({ className = '' }) {
  return (
    <svg
      width="44"
      height="44"
      viewBox="0 0 512 512"
      fill="none"
      aria-hidden="true"
      className={`topbar-logo-badge topbar-logo-mark block h-[44px] w-[44px] shrink-0 transition-transform duration-200 hover:scale-[1.05] ${className}`}
    >
      <g fill="var(--accent, #F05832)">
        <path d="M132.7,28.5 C111.2,46.2 88.1,62.2 68.3,81.7 C65.4,84.5 62.6,87.5 60.4,90.9 C58.9,93.4 57.3,96.0 56.8,98.9 C55.9,103.9 55.9,109.3 57.8,113.9 C59.5,118.0 62.8,121.5 66.4,124.0 C69.7,126.2 73.7,127.2 77.6,128.0 C87.0,129.7 96.7,128.5 106.3,128.8 C82.9,215.5 56.9,301.6 36.1,388.9 C34.1,397.1 32.0,405.3 31.0,413.6 C30.3,419.5 30.5,425.6 30.3,431.5 C27.8,426.3 24.6,421.4 22.8,415.8 C20.9,410.2 20.1,404.3 19.6,398.4 C11.0,302.4 12.1,205.2 19.7,109.1 C20.2,102.6 21.0,96.1 22.7,89.9 C24.2,84.3 26.4,79.0 29.1,73.9 C31.9,68.5 35.3,63.5 39.1,58.8 C42.4,54.7 46.1,50.9 50.2,47.5 C53.7,44.4 57.6,41.7 61.7,39.3 C65.3,37.2 69.1,35.3 73.1,33.7 C79.1,31.4 85.4,29.5 91.8,28.4 C97.4,27.4 103.0,27.2 108.7,27.2 C116.7,27.1 124.7,28.1 132.7,28.5 Z" />
        <path d="M210.7,27.6 C273.7,27.5 337.0,21.6 399.7,27.2 C407.4,27.8 415.2,28.9 422.5,31.3 C429.9,33.6 436.4,37.8 443.4,41.0 C437.8,41.7 432.1,41.9 426.5,43.1 C422.1,44.0 417.6,45.3 413.4,47.1 C410.4,48.4 407.5,50.1 404.8,51.9 C400.9,54.7 397.1,57.9 393.8,61.5 C388.4,67.7 384.1,74.7 380.1,81.8 C368.8,101.4 363.3,124.2 350.9,143.1 C347.5,148.2 343.4,153.0 338.8,157.0 C333.9,161.2 328.3,164.7 322.5,167.5 C318.2,169.5 313.6,170.9 309.1,172.0 C303.8,173.2 298.5,174.1 293.2,174.1 C281.3,174.2 269.4,172.5 257.9,169.9 C252.4,168.7 247.0,166.7 241.8,164.5 C236.3,162.2 230.8,159.7 225.8,156.3 C222.5,154.1 219.1,151.6 216.7,148.4 C214.8,145.8 214.1,142.5 212.8,139.6 C221.7,141.1 230.5,144.0 239.5,144.2 C244.5,144.3 249.6,144.0 254.4,142.4 C256.6,141.6 258.7,140.2 260.5,138.7 C262.5,136.9 264.5,134.8 265.7,132.3 C267.8,127.9 268.8,122.9 268.8,118.1 C268.8,114.7 267.9,111.4 266.7,108.3 C265.2,104.4 262.7,101.0 260.4,97.5 C244.9,73.5 227.3,50.9 210.7,27.6 Z" />
        <path d="M477.1,74.2 C479.1,77.0 481.4,79.7 483.0,82.8 C485.2,87.0 487.0,91.6 488.3,96.3 C489.9,102.5 490.7,109.0 491.3,115.4 C498.5,208.5 497.3,302.5 491.3,395.7 C490.8,403.1 490.1,410.5 488.4,417.7 C487.2,422.7 485.5,427.6 483.3,432.3 C481.0,437.2 478.3,442.0 475.1,446.4 C471.5,451.4 467.4,456.0 462.9,460.2 C458.5,464.3 453.8,468.0 448.7,471.1 C443.4,474.4 437.6,477.0 431.7,479.1 C426.6,480.9 421.2,482.3 415.8,483.0 C403.2,484.6 390.5,483.3 377.8,483.5 C399.7,464.2 424.6,447.8 443.4,425.5 C446.9,421.4 450.7,417.0 451.9,411.7 C452.9,407.3 452.0,402.5 450.5,398.3 C449.6,395.9 447.9,393.8 446.1,391.9 C444.6,390.4 442.8,389.1 440.9,388.2 C437.3,386.4 433.2,385.4 429.3,384.8 C419.8,383.3 410.2,384.3 400.6,384.1 C425.8,291.1 456.4,199.5 476.0,105.3 C476.9,100.9 477.7,96.5 478.0,92.1 C478.3,86.1 477.4,80.2 477.1,74.2 Z" />
        <path d="M251.1,191.5 C254.9,201.2 257.5,211.6 262.7,220.7 C264.6,224.0 266.9,227.1 269.6,229.8 C272.9,233.2 276.6,236.2 280.7,238.5 C286.4,241.6 292.7,243.6 299.0,245.2 C317.5,250.0 337.8,247.4 355.8,253.8 C357.2,254.3 358.3,255.3 359.6,256.0 C359.0,256.8 358.8,257.9 358.0,258.5 C357.0,259.3 355.7,259.3 354.5,259.6 C335.9,263.7 316.2,262.3 297.8,267.4 C291.0,269.2 284.3,272.0 278.3,275.6 C275.4,277.3 272.7,279.6 270.4,282.0 C267.7,284.7 265.2,287.7 263.2,291.0 C257.8,300.2 255.1,310.7 251.1,320.6 C250.2,319.8 249.2,319.2 248.5,318.2 C245.0,312.6 244.8,305.4 242.2,299.3 C240.7,295.6 238.9,292.0 236.7,288.7 C235.0,286.0 233.0,283.5 230.7,281.3 C227.9,278.6 224.8,276.2 221.5,274.4 C216.1,271.3 210.3,269.1 204.3,267.5 C186.3,262.8 166.8,265.4 149.0,259.9 C146.9,259.2 145.0,257.9 143.0,256.9 C144.4,255.9 145.7,254.7 147.3,254.0 C164.5,247.3 184.3,250.0 202.1,245.1 C209.2,243.2 216.3,240.6 222.7,237.0 C225.8,235.2 228.7,232.9 231.3,230.4 C234.0,227.7 236.5,224.7 238.4,221.4 C243.9,212.1 246.9,201.5 251.1,191.5 Z" />
        <path d="M299.4,372.4 C290.1,371.3 281.0,368.8 271.7,369.0 C266.6,369.1 261.4,369.4 256.8,371.4 C252.5,373.3 248.4,376.3 245.8,380.1 C243.1,384.1 242.0,389.1 241.7,393.9 C241.5,396.8 242.3,399.6 243.2,402.3 C245.0,407.5 248.0,412.3 250.9,417.0 C259.8,431.3 270.3,444.6 280.7,457.9 C287.4,466.7 294.6,475.0 301.6,483.5 C237.9,483.7 174.0,489.0 110.5,484.0 C103.2,483.4 95.8,482.7 88.9,480.5 C82.3,478.5 76.4,474.8 70.2,471.9 C76.8,470.6 83.9,470.7 90.1,468.0 C97.6,464.8 104.2,459.7 110.0,454.0 C115.7,448.4 120.0,441.6 124.0,434.8 C137.1,412.9 142.7,386.8 156.9,365.5 C159.9,361.0 163.7,356.8 167.9,353.3 C172.9,349.1 178.5,345.7 184.4,343.0 C188.5,341.1 192.9,339.7 197.3,338.8 C202.9,337.6 208.7,337.2 214.4,337.0 C219.0,336.8 223.8,336.9 228.4,337.5 C235.5,338.2 242.5,339.7 249.3,341.5 C256.4,343.3 263.4,345.6 270.2,348.4 C274.5,350.2 278.9,352.1 282.8,354.6 C286.6,356.9 290.5,359.4 293.4,362.8 C296.0,365.6 297.4,369.2 299.4,372.4 Z" />
      </g>
    </svg>
  );
}

export default function TopBar({
  boardInfo = DEFAULT_BOARD_INFO,
  onOpenPalette,
  onCopyMcp,
  onOpenWindow,
  attachedCount,
  onYieldAll,
  settingsOpen = false,
  settingsPinned = false,
  onToggleSettings,
}) {
  const [mcpCopied, setMcpCopied] = useState(false);
  const [boardMenuOpen, setBoardMenuOpen] = useState(false);
  const boardRef = useRef(null);

  useEffect(() => {
    const onDocClick = (e) => {
      if (boardRef.current && !boardRef.current.contains(e.target)) {
        setBoardMenuOpen(false);
      }
    };
    document.addEventListener('mousedown', onDocClick);
    return () => document.removeEventListener('mousedown', onDocClick);
  }, []);

  const handleCopy = () => {
    onCopyMcp();
    setMcpCopied(true);
    setTimeout(() => setMcpCopied(false), 1800);
  };

  return (
    <header className="topbar relative z-40 shrink-0 px-5 pt-3 lg:px-6">
      <div className="topbar-inner flex h-[52px] w-full items-center justify-between gap-3">
        {/* Left: Bold #111EC5 Squircle Badge + Space Grotesk Wordmark */}
        <div className="flex items-center gap-3">
          <HilHarnessLogo />
          <div className="flex flex-col leading-none">
            <span
              className="topbar-logo text-[19px] font-bold tracking-[-0.025em] text-[#1C1F1B]"
              style={{ fontFamily: "var(--font-display, 'Space Grotesk', sans-serif)" }}
            >
              HIL <span style={{ color: 'var(--accent, #F05832)' }}>HARNESS</span>
            </span>
            <span className="topbar-logo-sub mt-[3px] text-[9.5px] font-semibold uppercase tracking-[0.18em] text-[#7A7E76]">
              STUDIO
            </span>
          </div>
        </div>

        {/* Right: Ctrl+K Pill + Board Selector Pill + Compact MCP Copy Pill */}
        <div className="flex items-center gap-2">
          {attachedCount > 0 && (
            <button
              type="button"
              onClick={onYieldAll}
              className="topbar-pill inline-flex h-9 items-center gap-1.5 rounded-full bg-[#E5EFFC] px-3 text-[11.5px] font-medium text-[#2F5FA3] transition hover:bg-[#D7E7FA]"
            >
              <Unplug className="h-3.5 w-3.5" />
              <span>Yield ({attachedCount})</span>
            </button>
          )}

          {/* Subtle clickable Ctrl+K Command Palette pill */}
          <button
            type="button"
            onClick={onOpenPalette}
            title="Open Command Palette (Ctrl+K or Ctrl+Shift+P)"
            className="topbar-pill inline-flex h-9 items-center gap-2 rounded-full px-3 text-[11.5px] font-medium text-[#5E625B] glass-pill transition hover:bg-white/90 hover:text-[#1C1F1B]"
          >
            <Search className="h-3.5 w-3.5" strokeWidth={1.9} />
            <span className="hidden sm:inline">Commands</span>
            <kbd className="rounded-md bg-[#EFEFE8]/95 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-[#4D514B]">
              Ctrl+K
            </kbd>
          </button>

          {/* Board Selector Dropdown Pill */}
          <div ref={boardRef} className="relative hidden sm:block">
            <button
              type="button"
              onClick={() => setBoardMenuOpen((o) => !o)}
              className="topbar-pill inline-flex h-9 items-center gap-2 rounded-full px-3.5 text-[12px] font-medium text-[#1C1F1B] glass-pill transition hover:bg-white/85"
            >
              <span className="h-2 w-2 rounded-full bg-[#157A3D]" />
              <span>{boardInfo.shortName} · Bench A</span>
              <ChevronDown className="h-3.5 w-3.5 text-[#5E625B]" />
            </button>

            {boardMenuOpen && (
              <div className="absolute right-0 top-[calc(100%+8px)] z-50 w-60 rounded-[20px] p-2 liquid-glass animate-fade-in">
                <div className="px-3 py-1 text-[10px] font-semibold uppercase tracking-wider text-[#8B8F87]">
                  Active Target
                </div>
                <div className="rounded-xl bg-white/75 px-3 py-2">
                  <div className="text-[12.5px] font-semibold text-[#1C1F1B]">
                    {boardInfo.name}
                  </div>
                  <div className="mt-0.5 font-mono text-[10.5px] text-[#5E625B]">
                    {boardInfo.swConfig}
                  </div>
                  <div className="mt-1 font-mono text-[10px] text-[#8B8F87]">
                    XDS110 · {boardInfo.xdsSerial}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => {
                    setBoardMenuOpen(false);
                    onOpenWindow?.('dfu');
                  }}
                  className="mt-1 flex w-full items-center gap-2 rounded-xl px-3 py-2 text-[12px] font-medium text-[#1C1F1B] transition hover:bg-white/75"
                >
                  <Rocket className="h-3.5 w-3.5 text-[#F05832]" />
                  Open USB DFU Boot
                </button>
              </div>
            )}
          </div>

          {/* Compact MCP Copy Pill */}
          <button
            type="button"
            onClick={handleCopy}
            title="Copy MCP endpoint configuration JSON"
            className="topbar-pill inline-flex h-9 items-center gap-1.5 rounded-full px-3 text-[11.5px] font-medium text-[#5E625B] glass-pill transition hover:bg-white/90 hover:text-[#1C1F1B]"
          >
            {mcpCopied ? (
              <>
                <Check className="h-3.5 w-3.5 text-[#157A3D]" />
                <span className="text-[#157A3D]">Copied</span>
              </>
            ) : (
              <>
                <Copy className="h-3.5 w-3.5" />
                <span className="hidden sm:inline">MCP</span>
              </>
            )}
          </button>

          {/* Settings Gear Button */}
          <button
            type="button"
            onClick={onToggleSettings}
            title={
              settingsPinned
                ? 'Settings sidebar pinned (click to unpin/close)'
                : settingsOpen
                  ? 'Close Settings'
                  : 'Open Settings'
            }
            aria-label="Toggle Settings"
            aria-pressed={settingsOpen || settingsPinned}
            className="topbar-settings-btn inline-flex h-9 w-9 items-center justify-center rounded-full glass-pill transition"
            style={
              settingsOpen || settingsPinned
                ? {
                    backgroundColor: 'var(--accent-soft)',
                    borderColor: 'var(--accent)',
                    color: 'var(--accent)',
                  }
                : { color: 'var(--ink-secondary)' }
            }
          >
            <Settings
              className={`h-4 w-4 transition-transform duration-200 ${
                settingsOpen || settingsPinned ? 'rotate-45' : ''
              }`}
              strokeWidth={1.9}
            />
          </button>
        </div>
      </div>
    </header>
  );
}
