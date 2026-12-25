import React, { useEffect, useState } from 'react';
import { BOARD_INFO } from '../data/mockBench';

export default function BenchTwinCanvas({
  activeSignal,
  activeCores = [],
  dfuState,
  helloState,
  onTriggerPin,
  onInspectBlock,
  embedded = false,
  confirmColdReset = true,
}) {
  const [selectedNode, setSelectedNode] = useState('soc');
  const [coldArmed, setColdArmed] = useState(false);

  useEffect(() => {
    if (!coldArmed) return;
    const t = setTimeout(() => setColdArmed(false), 3500);
    return () => clearTimeout(t);
  }, [coldArmed]);

  const isWarm = activeSignal === 'warm';
  const isCold = activeSignal === 'cold';
  const isDfuRunning = Boolean(dfuState?.running);
  const isHelloRunning = Boolean(helloState?.running);
  const isBooting = isDfuRunning || isHelloRunning;

  const handleColdClick = () => {
    if (confirmColdReset && !coldArmed) {
      setColdArmed(true);
      return;
    }
    setColdArmed(false);
    setSelectedNode('soc');
    onTriggerPin?.('cold');
  };

  // Exact Fritzing pin coordinates for pixel-perfect wire endpoints
  const dueWireY = { d2: 186, d3: 222, gnd: 258 };
  const evmWireY = { p25: 178, p28: 220, p27: 262 };

  return (
          <div
            className={`relative flex h-full min-h-0 min-w-0 flex-1 items-center justify-center overflow-hidden ${
              embedded ? 'rounded-[14px]' : 'rounded-[26px] stage-card'
            }`}
            style={{ contain: 'paint' }}
          >
        {/* Subtle top studio sheen */}
        <div
          className="pointer-events-none absolute inset-x-0 top-0 h-20"
          style={{
            background:
              'linear-gradient(180deg, var(--bg-canvas-glow-1) 0%, transparent 100%)',
          }}
        />

        <svg
          viewBox="0 0 800 440"
          preserveAspectRatio="xMidYMid meet"
          className="h-full w-full select-none"
          role="img"
          aria-label="Realistic Arduino Due and TI SK-AM62 Hardware Bench Digital Twin"
        >
          <defs>
            {/* Theme-aware studio dot-grid floor */}
            <pattern id="bench-dots" x="0" y="0" width="22" height="22" patternUnits="userSpaceOnUse">
              <circle cx="1.5" cy="1.5" r="1" style={{ fill: 'var(--dot-grid)' }} />
            </pattern>

            {/* Studio floor depth gradient */}
            <linearGradient id="stage-bg" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0%" style={{ stopColor: 'var(--stage-bg-1)' }} />
              <stop offset="55%" style={{ stopColor: 'var(--stage-bg-2)' }} />
              <stop offset="100%" style={{ stopColor: 'var(--stage-bg-3)' }} />
            </linearGradient>

            {/* Authentic Arduino Due Teal-Blue PCB */}
            <linearGradient id="due-pcb" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0%" stopColor="#00929A" />
              <stop offset="55%" stopColor="#008088" />
              <stop offset="100%" stopColor="#006A72" />
            </linearGradient>

            {/* Authentic TI SK-AM62 Matte Deep-Green PCB */}
            <linearGradient id="ti-pcb" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0%" stopColor="#226841" />
              <stop offset="50%" stopColor="#1C5837" />
              <stop offset="100%" stopColor="#144228" />
            </linearGradient>

            {/* Brushed metal gradient for USB / barrel / SD cages */}
            <linearGradient id="metal-brushed" x1="0" y1="0" x2="0" y2="1">
              <stop offset="0%" stopColor="#F4F5F2" />
              <stop offset="45%" stopColor="#D1D5D1" />
              <stop offset="100%" stopColor="#9FA5A0" />
            </linearGradient>

            {/* Dark matte IC epoxy */}
            <linearGradient id="ic-epoxy" x1="0" y1="0" x2="1" y2="1">
              <stop offset="0%" stopColor="#31363B" />
              <stop offset="55%" stopColor="#22262A" />
              <stop offset="100%" stopColor="#171A1D" />
            </linearGradient>
          </defs>

          {/* Background paper floor + subtle dot-grid */}
          <rect width="800" height="440" fill="url(#stage-bg)" />
          <rect width="800" height="440" fill="url(#bench-dots)" opacity="0.72" />

          {/* Subtle COM6 USB cable stub coming down from Due PROG port */}
          <g>
            <path
              d="M 136 80 L 136 30 Q 136 10 156 10 L 182 10"
              fill="none"
              stroke="#2C302D"
              strokeWidth="8"
              strokeLinecap="round"
            />
            <path
              d="M 136 80 L 136 30 Q 136 10 156 10 L 182 10"
              fill="none"
              stroke="#454B46"
              strokeWidth="2.5"
              strokeLinecap="round"
              strokeDasharray="1 0"
              opacity="0.6"
            />
            <rect x="180" y="2" width="46" height="17" rx="8.5" fill="rgba(255,255,255,0.88)" stroke="rgba(28,31,27,0.10)" />
            <text
              x="203"
              y="13.5"
              textAnchor="middle"
              fontSize="8.5"
              fontWeight="600"
              fontFamily="JetBrains Mono, monospace"
              fill="#3F443E"
            >
              COM6
            </text>
          </g>

          {/* Subtle USB-C cable stubs for SK-AM62 PWR & DFU */}
          <g>
            <path d="M 484 56 L 484 22" stroke="#2D312E" strokeWidth="7" strokeLinecap="round" />
            <rect x="462" y="8" width="44" height="16" rx="8" fill="rgba(255,255,255,0.86)" stroke="rgba(28,31,27,0.1)" />
            <text x="484" y="19" textAnchor="middle" fontSize="8" fontWeight="600" fontFamily="JetBrains Mono, monospace" fill="#3F443E">
              5V PWR
            </text>

            <path d="M 556 56 L 556 22" stroke={isDfuRunning ? '#F05832' : '#2D312E'} strokeWidth="7" strokeLinecap="round" />
            <rect
              x="534"
              y="8"
              width="44"
              height="16"
              rx="8"
              fill={isDfuRunning ? '#FCECE7' : 'rgba(255,255,255,0.86)'}
              stroke={isDfuRunning ? 'rgba(240,88,50,0.45)' : 'rgba(28,31,27,0.1)'}
            />
            <text
              x="556"
              y="19"
              textAnchor="middle"
              fontSize="8"
              fontWeight="600"
              fontFamily="JetBrains Mono, monospace"
              fill={isDfuRunning ? '#C83D1A' : '#3F443E'}
            >
              DFU
            </text>
          </g>

          {/* ================================================================= */}
          {/* BOARD 1: REALISTIC ARDUINO DUE (LEFT)                             */}
          {/* ================================================================= */}
          <g
            onClick={() => setSelectedNode('due')}
            style={{ cursor: 'pointer' }}
          >
            {/* Layered flat soft-shadow (0 Gaussian blur cost) */}
            <rect x="34" y="84" width="226" height="310" rx="18" fill="#1C2018" fillOpacity="0.06" />
            <rect x="38" y="81" width="218" height="306" rx="15" fill="#1C2018" fillOpacity="0.09" />
            <rect x="40" y="77" width="214" height="304" rx="14" fill="#1C2018" fillOpacity="0.11" />
            {/* PCB Board Silhouette */}
            <rect
              x="40"
              y="74"
              width="214"
              height="304"
              rx="14"
              fill="url(#due-pcb)"
              stroke={selectedNode === 'due' ? '#F05832' : '#005A60'}
              strokeWidth={selectedNode === 'due' ? '2.2' : '1.4'}
            />
            {/* Inner subtle white silkscreen border */}
            <rect
              x="48"
              y="82"
              width="198"
              height="288"
              rx="9"
              fill="none"
              stroke="rgba(255,255,255,0.34)"
              strokeWidth="1"
            />
            {/* Subtle copper trace texture lines */}
            <g stroke="rgba(255,255,255,0.08)" strokeWidth="1" fill="none">
              <path d="M 86 156 L 116 186 L 182 186" />
              <path d="M 86 192 L 108 214 L 182 214" />
              <path d="M 86 228 L 114 256 L 182 256" />
              <path d="M 146 286 L 146 320 L 210 320" />
            </g>

            {/* 4 Silver/Gold Mounting Holes */}
            {[
              [56, 90],
              [238, 90],
              [56, 362],
              [238, 362],
            ].map(([cx, cy], i) => (
              <g key={i}>
                <circle cx={cx} cy={cy} r="7.5" fill="#D5B975" stroke="#B69952" strokeWidth="0.8" />
                <circle cx={cx} cy={cy} r="4.2" fill="#EAEAE2" />
              </g>
            ))}

            {/* DC Barrel Jack (Top-Left brushed metal) */}
            <g>
              <rect x="64" y="64" width="38" height="44" rx="4" fill="#23272A" stroke="#111315" strokeWidth="0.8" />
              <rect x="68" y="68" width="30" height="22" rx="2" fill="url(#metal-brushed)" />
              <circle cx="83" cy="96" r="4" fill="#131618" />
              <text x="83" y="118" textAnchor="middle" fontSize="6.5" fontWeight="600" fontFamily="JetBrains Mono, monospace" fill="rgba(255,255,255,0.8)">
                9-12V
              </text>
            </g>

            {/* Micro-USB PROG Port */}
            <g>
              <rect x="122" y="66" width="28" height="22" rx="3" fill="url(#metal-brushed)" stroke="#6E7470" strokeWidth="0.8" />
              <rect x="126" y="70" width="20" height="6" rx="1.5" fill="#2A2E31" />
              <text x="136" y="98" textAnchor="middle" fontSize="6" fontWeight="600" fontFamily="JetBrains Mono, monospace" fill="rgba(255,255,255,0.86)">
                PROG
              </text>
            </g>

            {/* Micro-USB NATIVE Port */}
            <g>
              <rect x="170" y="66" width="28" height="22" rx="3" fill="url(#metal-brushed)" stroke="#6E7470" strokeWidth="0.8" />
              <rect x="174" y="70" width="20" height="6" rx="1.5" fill="#2A2E31" />
              <text x="184" y="98" textAnchor="middle" fontSize="6" fontWeight="600" fontFamily="JetBrains Mono, monospace" fill="rgba(255,255,255,0.86)">
                NATIVE
              </text>
            </g>

            {/* Metallic Oval Crystal Oscillator (12.000 MHz) */}
            <g>
              <rect x="124" y="114" width="44" height="17" rx="8.5" fill="url(#metal-brushed)" stroke="#7A807C" strokeWidth="0.8" />
              <text x="146" y="125" textAnchor="middle" fontSize="5.8" fontWeight="600" fontFamily="JetBrains Mono, monospace" fill="#323734">
                12.000M
              </text>
            </g>

            {/* White/Red RESET Tactile Pushbutton */}
            <g>
              <rect x="186" y="110" width="24" height="22" rx="3" fill="#E8E9E4" stroke="#8C928E" strokeWidth="0.8" />
              <circle cx="198" cy="121" r="6.5" fill="#D94141" stroke="#A62B2B" strokeWidth="0.8" />
              <text x="198" y="141" textAnchor="middle" fontSize="5.8" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="rgba(255,255,255,0.86)">
                RESET
              </text>
            </g>

            {/* ATMEL SAM3X8E QFP-144 IC Package in Center */}
            <g>
              {/* Silver gull-wing pins along all 4 sides */}
              {Array.from({ length: 14 }).map((_, i) => {
                const offset = 111 + i * 5.2;
                return (
                  <g key={i} fill="#D5DAD6">
                    <rect x={offset} y="160" width="2.2" height="7" rx="0.5" />
                    <rect x={offset} y="249" width="2.2" height="7" rx="0.5" />
                    <rect x="100" y={171 + i * 5.2} width="7" height="2.2" rx="0.5" />
                    <rect x="187" y={171 + i * 5.2} width="7" height="2.2" rx="0.5" />
                  </g>
                );
              })}
              {/* Matte epoxy body */}
              <rect x="106" y="166" width="82" height="84" rx="4" fill="url(#ic-epoxy)" stroke="#484E54" strokeWidth="0.9" />
              <circle cx="115" cy="175" r="2.2" fill="#8C9399" opacity="0.7" />
              <text x="147" y="198" textAnchor="middle" fontSize="8.5" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="#E3E7EA">
                ATMEL
              </text>
              <text x="147" y="211" textAnchor="middle" fontSize="8.2" fontWeight="600" fontFamily="JetBrains Mono, monospace" fill="#B9C0C6">
                SAM3X8E
              </text>
              <text x="147" y="223" textAnchor="middle" fontSize="6.2" fontFamily="JetBrains Mono, monospace" fill="#879097">
                ARM Cortex-M3
              </text>
              <text x="147" y="234" textAnchor="middle" fontSize="5.8" fontFamily="JetBrains Mono, monospace" fill="#70787E">
                QFP-144
              </text>
            </g>

            {/* Silkscreen Branding */}
            <text x="147" y="290" textAnchor="middle" fontSize="11.5" fontWeight="700" letterSpacing="0.08em" fill="rgba(255,255,255,0.95)">
              ARDUINO DUE
            </text>
            <text x="147" y="304" textAnchor="middle" fontSize="6.8" fontFamily="JetBrains Mono, monospace" fill="rgba(255,255,255,0.72)">
              FIRMATA v2.5 · 3.3V LOGIC
            </text>

            {/* Tiny SMD LEDs (ON, L, TX, RX) */}
            {[
              { label: 'ON', x: 108, color: '#4ADE80', glow: true },
              { label: 'L', x: 132, color: isWarm || isCold ? '#F97316' : '#FBBF24', glow: isWarm || isCold },
              { label: 'TX', x: 156, color: isWarm ? '#F97316' : '#94A3B8', glow: isWarm },
              { label: 'RX', x: 180, color: isCold ? '#F97316' : '#94A3B8', glow: isCold },
            ].map((led) => (
              <g key={led.label}>
                <rect x={led.x - 4} y="324" width="8" height="4.5" rx="1" fill="#F1F5F9" />
                {led.glow && (
                  <rect
                    x={led.x - 4.5}
                    y="322.6"
                    width="9"
                    height="7.2"
                    rx="2.4"
                    fill={led.color}
                    fillOpacity="0.34"
                  />
                )}
                <rect
                  x={led.x - 2.5}
                  y="324.6"
                  width="5"
                  height="3.2"
                  rx="0.8"
                  fill={led.color}
                />
                <text x={led.x} y="338" textAnchor="middle" fontSize="6" fontWeight="600" fontFamily="JetBrains Mono, monospace" fill="rgba(255,255,255,0.8)">
                  {led.label}
                </text>
              </g>
            ))}

            {/* Left Header Strip: POWER / ANALOG */}
            <g>
              <rect x="46" y="156" width="16" height="176" rx="2.5" fill="#1F2426" stroke="#111416" strokeWidth="0.6" />
              {Array.from({ length: 10 }).map((_, i) => (
                <g key={i}>
                  <rect x="50" y={163 + i * 16.5} width="8" height="8" rx="1.2" fill="#2B3135" />
                  <circle cx="54" cy={167 + i * 16.5} r="2.2" fill="#E3C16F" />
                </g>
              ))}
              <text
                x="69"
                y="246"
                transform="rotate(-90 69 246)"
                textAnchor="middle"
                fontSize="6.2"
                fontWeight="600"
                fontFamily="JetBrains Mono, monospace"
                fill="rgba(255,255,255,0.7)"
              >
                POWER · ANALOG
              </text>
            </g>

            {/* Right Header Strip: DIGITAL / PWM 2–13 (facing SK-AM62!) */}
            <g>
              <rect x="230" y="140" width="18" height="202" rx="2.5" fill="#1E2326" stroke="#111416" strokeWidth="0.6" />
              {[
                { label: 'D0', y: 150 },
                { label: 'D1', y: 168 },
                { label: 'D2', y: dueWireY.d2, hi: '#F05832' },
                { label: 'D3', y: dueWireY.d3, hi: '#D94141' },
                { label: 'GND', y: dueWireY.gnd, hi: '#9CA3AF' },
                { label: 'D4', y: 276 },
                { label: 'D5', y: 294 },
                { label: 'D6', y: 312 },
                { label: 'D7', y: 330 },
              ].map((pin) => (
                <g key={pin.label}>
                  <rect
                    x="234"
                    y={pin.y - 4.5}
                    width="10"
                    height="9"
                    rx="1.5"
                    fill={pin.hi ? pin.hi : '#2B3135'}
                    fillOpacity={pin.hi ? 0.35 : 1}
                    stroke={pin.hi ? pin.hi : 'none'}
                    strokeWidth="0.9"
                  />
                  <circle cx="239" cy={pin.y} r="2.6" fill={pin.hi ? '#FDE68A' : '#E3C16F'} />
                  <text
                    x="224"
                    y={pin.y + 2.5}
                    textAnchor="end"
                    fontSize={pin.hi ? '7.2' : '6.2'}
                    fontWeight={pin.hi ? '700' : '500'}
                    fontFamily="JetBrains Mono, monospace"
                    fill={pin.hi ? '#FFFFFF' : 'rgba(255,255,255,0.72)'}
                  >
                    {pin.label}
                  </text>
                </g>
              ))}
            </g>

            {/* Bottom Pin Strip label */}
            <text x="147" y="366" textAnchor="middle" fontSize="6" fontWeight="600" fontFamily="JetBrains Mono, monospace" fill="rgba(255,255,255,0.68)">
              DIGITAL 22–53
            </text>
          </g>

          {/* ================================================================= */}
          {/* BOARD 2: REALISTIC TI SK-AM62 (PROC114E3) EVM (CENTER-RIGHT)      */}
          {/* ================================================================= */}
          <g
            onClick={() => setSelectedNode('soc')}
            style={{ cursor: 'pointer' }}
          >
            {/* Layered flat soft-shadow (0 Gaussian blur cost) */}
            <rect x="378" y="66" width="386" height="338" rx="18" fill="#1C2018" fillOpacity="0.06" />
            <rect x="382" y="63" width="378" height="334" rx="15" fill="#1C2018" fillOpacity="0.09" />
            <rect x="384" y="59" width="374" height="332" rx="14" fill="#1C2018" fillOpacity="0.11" />
            {/* PCB Silhouette */}
            <rect
              x="384"
              y="56"
              width="374"
              height="332"
              rx="14"
              fill="url(#ti-pcb)"
              stroke={selectedNode === 'soc' ? '#F05832' : '#0F331F'}
              strokeWidth={selectedNode === 'soc' ? '2.2' : '1.4'}
            />
            {/* Inner white silkscreen frame */}
            <rect
              x="394"
              y="66"
              width="354"
              height="312"
              rx="9"
              fill="none"
              stroke="rgba(255,255,255,0.28)"
              strokeWidth="1"
            />

            {/* Subtle PCB routing traces */}
            <g stroke="rgba(255,255,255,0.07)" strokeWidth="1" fill="none">
              <path d="M 434 178 L 494 178 L 520 198" />
              <path d="M 434 220 L 494 220 L 520 220" />
              <path d="M 434 262 L 498 262 L 520 242" />
              <path d="M 608 190 L 648 190 L 664 166" />
              <path d="M 608 248 L 656 248 L 672 280" />
            </g>

            {/* 4 Brass/Gold Mounting Holes */}
            {[
              [404, 76],
              [738, 76],
              [404, 368],
              [738, 368],
            ].map(([cx, cy], i) => (
              <g key={i}>
                <circle cx={cx} cy={cy} r="7.5" fill="#D5B975" stroke="#A78A44" strokeWidth="0.8" />
                <circle cx={cx} cy={cy} r="4.1" fill="#EAEAE2" />
              </g>
            ))}

            {/* TI Silkscreen Header */}
            <text x="412" y="96" fontSize="9" fontWeight="700" letterSpacing="0.06em" fill="rgba(255,255,255,0.92)">
              TEXAS INSTRUMENTS · SK-AM62
            </text>
            <text x="412" y="109" fontSize="6.8" fontFamily="JetBrains Mono, monospace" fill="rgba(255,255,255,0.7)">
              PROC114E3 · REV E3 · AM62x GP
            </text>

            {/* 2x Metallic USB-C Ports (PWR & DFU) */}
            <g>
              <rect x="466" y="48" width="36" height="20" rx="4" fill="url(#metal-brushed)" stroke="#6E7470" strokeWidth="0.8" />
              <rect x="472" y="52" width="24" height="5" rx="2" fill="#2A2E31" />
              <text x="484" y="79" textAnchor="middle" fontSize="5.8" fontWeight="600" fontFamily="JetBrains Mono, monospace" fill="rgba(255,255,255,0.8)">
                USB-C PWR
              </text>

              <rect x="538" y="48" width="36" height="20" rx="4" fill="url(#metal-brushed)" stroke={isDfuRunning ? '#F05832' : '#6E7470'} strokeWidth="0.9" />
              <rect x="544" y="52" width="24" height="5" rx="2" fill="#2A2E31" />
              <text x="556" y="79" textAnchor="middle" fontSize="5.8" fontWeight="600" fontFamily="JetBrains Mono, monospace" fill={isDfuRunning ? '#FDBA74' : 'rgba(255,255,255,0.8)'}>
                USB-C DFU
              </text>
            </g>

            {/* microSD Metal Cage (Top-Right) */}
            <g>
              <rect x="648" y="64" width="66" height="46" rx="4" fill="url(#metal-brushed)" stroke="#757C78" strokeWidth="0.9" />
              <rect x="656" y="72" width="48" height="30" rx="2" fill="rgba(255,255,255,0.22)" />
              <text x="681" y="90" textAnchor="middle" fontSize="7" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="#2F3431">
                microSD
              </text>
            </g>

            {/* Realistic 40-pin J9 Expansion Header (Left edge) */}
            <g>
              <rect x="394" y="130" width="30" height="196" rx="3" fill="#1C2023" stroke="#0D1012" strokeWidth="0.8" />
              {/* Shroud notch */}
              <rect x="421" y="216" width="4" height="24" fill="#1C5837" />
              {/* 2x20 Gold Pins */}
              {Array.from({ length: 12 }).map((_, row) => {
                const y = 142 + row * 15.6;
                return (
                  <g key={row}>
                    <circle cx="403" cy={y} r="2.2" fill="#E3C16F" />
                    <circle cx="415" cy={y} r="2.2" fill="#E3C16F" />
                  </g>
                );
              })}

              {/* Highlighted wired pins: P25, P28, P27 */}
              {[
                { label: 'P25', sub: 'RESETz', y: evmWireY.p25, color: '#F05832' },
                { label: 'P28', sub: 'PORz', y: evmWireY.p28, color: '#D94141' },
                { label: 'P27', sub: 'GND', y: evmWireY.p27, color: '#9CA3AF' },
              ].map((pin) => (
                <g key={pin.label}>
                  <rect
                    x="396"
                    y={pin.y - 6}
                    width="26"
                    height="12"
                    rx="2"
                    fill={pin.color}
                    fillOpacity="0.28"
                    stroke={pin.color}
                    strokeWidth="1"
                  />
                  <circle cx="403" cy={pin.y} r="2.6" fill="#FDE68A" />
                  <circle cx="415" cy={pin.y} r="2.6" fill="#FDE68A" />
                  <text
                    x="430"
                    y={pin.y + 1.5}
                    fontSize="6.8"
                    fontWeight="700"
                    fontFamily="JetBrains Mono, monospace"
                    fill="#FFFFFF"
                  >
                    {pin.label}
                  </text>
                  <text
                    x="430"
                    y={pin.y + 8.5}
                    fontSize="5.4"
                    fontFamily="JetBrains Mono, monospace"
                    fill="rgba(255,255,255,0.72)"
                  >
                    {pin.sub}
                  </text>
                </g>
              ))}
              <text x="409" y="124" textAnchor="middle" fontSize="6.5" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="rgba(255,255,255,0.88)">
                J9 (40P)
              </text>
            </g>

            {/* BGA AM62x GP SoC Package (Center) */}
            <g>
              {/* Thin white silkscreen alignment corner marks */}
              <path d="M 508 164 L 508 156 L 516 156" fill="none" stroke="rgba(255,255,255,0.6)" strokeWidth="1" />
              <path d="M 622 156 L 630 156 L 630 164" fill="none" stroke="rgba(255,255,255,0.6)" strokeWidth="1" />
              <path d="M 508 264 L 508 272 L 516 272" fill="none" stroke="rgba(255,255,255,0.6)" strokeWidth="1" />
              <path d="M 622 272 L 630 272 L 630 264" fill="none" stroke="rgba(255,255,255,0.6)" strokeWidth="1" />

              {/* Epoxy substrate */}
              <rect x="512" y="160" width="114" height="108" rx="5" fill="#1F2428" stroke="#3D444A" strokeWidth="1" />
              {/* Inner dark die cap */}
              <rect x="520" y="168" width="98" height="92" rx="3" fill="url(#ic-epoxy)" stroke="#485057" strokeWidth="0.8" />
              {/* Pin-1 chamfer dot */}
              <circle cx="529" cy="177" r="2.8" fill="#E3C16F" opacity="0.85" />

              <text x="569" y="198" textAnchor="middle" fontSize="11.5" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="#F1F5F9">
                AM62x GP
              </text>
              <text x="569" y="212" textAnchor="middle" fontSize="6.8" fontWeight="600" fontFamily="JetBrains Mono, monospace" fill="#A5B0B8">
                PROC114E3 · TI
              </text>

              {/* Micro core tiles illuminated when active */}
              <g>
                {[
                  { id: 'RBL', x: 527 },
                  { id: 'R5F', x: 549 },
                  { id: 'M4F', x: 571 },
                  { id: 'A53', x: 593 },
                ].map((c) => {
                  const lit = activeCores?.includes(c.id);
                  return (
                    <g key={c.id}>
                      <rect
                        x={c.x}
                        y="228"
                        width="19"
                        height="16"
                        rx="2"
                        fill={lit ? '#F05832' : '#2C3338'}
                        stroke={lit ? '#FDBA74' : '#4E575E'}
                        strokeWidth="0.8"
                      />
                      <text
                        x={c.x + 9.5}
                        y="238.5"
                        textAnchor="middle"
                        fontSize="5.4"
                        fontWeight="700"
                        fontFamily="JetBrains Mono, monospace"
                        fill={lit ? '#FFFFFF' : '#CBD5E1'}
                      >
                        {c.id}
                      </text>
                    </g>
                  );
                })}
              </g>
            </g>

            {/* LPDDR4 Memory IC */}
            <g>
              <rect x="530" y="106" width="76" height="36" rx="3" fill="url(#ic-epoxy)" stroke="#485057" strokeWidth="0.8" />
              <text x="568" y="123" textAnchor="middle" fontSize="7" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="#E2E8F0">
                LPDDR4
              </text>
              <text x="568" y="133" textAnchor="middle" fontSize="5.5" fontFamily="JetBrains Mono, monospace" fill="#94A3B8">
                2 GiB
              </text>
            </g>

            {/* PMIC TPS65219 + inductors/MLCC caps */}
            <g>
              <rect x="652" y="128" width="54" height="44" rx="3" fill="url(#ic-epoxy)" stroke="#485057" strokeWidth="0.8" />
              <text x="679" y="148" textAnchor="middle" fontSize="6.6" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="#E2E8F0">
                PMIC
              </text>
              <text x="679" y="159" textAnchor="middle" fontSize="5.2" fontFamily="JetBrains Mono, monospace" fill="#94A3B8">
                TPS65219
              </text>
              {/* Tiny power inductors */}
              <rect x="712" y="130" width="12" height="12" rx="1.5" fill="#464C52" stroke="#9AA3AA" strokeWidth="0.6" />
              <rect x="712" y="146" width="12" height="12" rx="1.5" fill="#464C52" stroke="#9AA3AA" strokeWidth="0.6" />
              <rect x="712" y="162" width="10" height="8" rx="1" fill="#C49A52" />
            </g>

            {/* DIP Boot Mode Switch Block (SW1/SW2 UART BOOT) */}
            <g>
              <rect x="478" y="294" width="60" height="30" rx="3" fill="#2A5B9A" stroke="#1E4373" strokeWidth="0.9" />
              {[0, 1, 2, 3].map((i) => (
                <g key={i}>
                  <rect x={485 + i * 12} y="300" width="7" height="18" rx="1" fill="#18365E" />
                  <rect
                    x={485.5 + i * 12}
                    y={i % 2 === 0 ? 301.5 : 309}
                    width="6"
                    height="7.5"
                    rx="1"
                    fill="#F8FAFC"
                  />
                </g>
              ))}
              <text x="508" y="336" textAnchor="middle" fontSize="6" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="rgba(255,255,255,0.88)">
                SW1/SW2 · UART BOOT
              </text>
            </g>

            {/* FT4232H Quad UART Chip (Clickable!) */}
            <g
              onClick={(e) => {
                e.stopPropagation();
                setSelectedNode('ft4232h');
                onInspectBlock?.('ft4232h');
              }}
              style={{ cursor: 'pointer' }}
            >
              <rect
                x="648"
                y="196"
                width="74"
                height="50"
                rx="4"
                fill="url(#metal-brushed)"
                stroke={selectedNode === 'ft4232h' ? '#F05832' : '#6F7672'}
                strokeWidth={selectedNode === 'ft4232h' ? '2' : '0.9'}
              />
              <text x="685" y="218" textAnchor="middle" fontSize="7.4" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="#1E2321">
                FT4232H
              </text>
              <text x="685" y="229" textAnchor="middle" fontSize="5.8" fontWeight="600" fontFamily="JetBrains Mono, monospace" fill="#464D49">
                COM9–COM12
              </text>
              <text x="685" y="239" textAnchor="middle" fontSize="5.2" fontFamily="JetBrains Mono, monospace" fill="#5A635E">
                Quad UART
              </text>
            </g>

            {/* XDS110 JTAG Header (Clickable!) */}
            <g
              onClick={(e) => {
                e.stopPropagation();
                setSelectedNode('xds110');
                onInspectBlock?.('xds110');
              }}
              style={{ cursor: 'pointer' }}
            >
              <rect
                x="648"
                y="262"
                width="74"
                height="32"
                rx="3.5"
                fill="#1E2326"
                stroke={selectedNode === 'xds110' ? '#F05832' : '#4E555B'}
                strokeWidth={selectedNode === 'xds110' ? '1.8' : '0.9'}
              />
              {[0, 1, 2, 3, 4].map((c) => (
                <g key={c}>
                  <circle cx={660 + c * 12} cy="273" r="2.2" fill="#E3C16F" />
                  <circle cx={660 + c * 12} cy="283" r="2.2" fill="#E3C16F" />
                </g>
              ))}
              <text x="685" y="305" textAnchor="middle" fontSize="6" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="rgba(255,255,255,0.88)">
                XDS110 · {BOARD_INFO.xdsSerial}
              </text>
            </g>

            {/* Tactile PWR & RESETSTATz SMD LEDs */}
            <g>
              <circle cx="468" cy="356" r="8" fill="#4ADE80" fillOpacity="0.28" />
              <circle cx="468" cy="356" r="4.5" fill="#4ADE80" />
              <text x="478" y="359" fontSize="6" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="rgba(255,255,255,0.85)">
                PWR
              </text>

              <circle
                cx="516"
                cy="356"
                r="8"
                fill={isWarm || isCold ? '#F97316' : '#86EFAC'}
                fillOpacity={isWarm || isCold ? 0.34 : 0.24}
              />
              <circle
                cx="516"
                cy="356"
                r="4.5"
                fill={isWarm || isCold ? '#F97316' : '#86EFAC'}
              />
              <text x="526" y="359" fontSize="6" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="rgba(255,255,255,0.85)">
                RESETSTATz
              </text>
            </g>

            {/* Physical Tactile On-Board SW_WARM & SW_COLD Buttons (Directly Clickable!) */}
            <g
              onClick={(e) => {
                e.stopPropagation();
                setSelectedNode('soc');
                onTriggerPin('warm');
              }}
              style={{ cursor: 'pointer' }}
            >
              <rect
                x="622"
                y="324"
                width="54"
                height="44"
                rx="5"
                fill="#E8EAE5"
                stroke={isWarm ? '#F05832' : '#8A918C'}
                strokeWidth={isWarm ? '2' : '0.9'}
              />
              <circle cx="649" cy="342" r="9.5" fill={isWarm ? '#F05832' : '#F97316'} stroke="#C2410C" strokeWidth="0.9" />
              <text x="649" y="362" textAnchor="middle" fontSize="5.8" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="#1E2320">
                SW_WARM
              </text>
            </g>

            <g
              onClick={(e) => {
                e.stopPropagation();
                handleColdClick();
              }}
              style={{ cursor: 'pointer' }}
            >
              <rect
                x="686"
                y="324"
                width="54"
                height="44"
                rx="5"
                fill="#E8EAE5"
                stroke={coldArmed || isCold ? '#D94141' : '#8A918C'}
                strokeWidth={coldArmed || isCold ? '2' : '0.9'}
              />
              <circle
                cx="713"
                cy="342"
                r="9.5"
                fill={coldArmed || isCold ? '#DC2626' : '#374151'}
                stroke="#111827"
                strokeWidth="0.9"
              />
              <text x="713" y="362" textAnchor="middle" fontSize="5.8" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="#1E2320">
                {coldArmed ? 'CONFIRM' : 'SW_COLD'}
              </text>
            </g>
          </g>

          {/* ================================================================= */}
          {/* REALISTIC FRITZING CURVED INSULATED JUMPER WIRES                  */}
          {/* ================================================================= */}
          <g>
            {/* Flat soft-shadow layer behind jumper wires (0 Gaussian blur cost) */}
            <g fill="none" stroke="#1C2018" strokeOpacity="0.16" strokeLinecap="round" transform="translate(0, 5)">
              <path
                d={`M 244 ${dueWireY.d2} C 296 ${dueWireY.d2 - 22}, 340 ${evmWireY.p25 - 22}, 398 ${evmWireY.p25}`}
                strokeWidth={isWarm ? '6' : '5'}
              />
              <path
                d={`M 244 ${dueWireY.d3} C 294 ${dueWireY.d3}, 340 ${evmWireY.p28}, 398 ${evmWireY.p28}`}
                strokeWidth={isCold ? '6' : '5'}
              />
              <path
                d={`M 244 ${dueWireY.gnd} C 296 ${dueWireY.gnd + 22}, 340 ${evmWireY.p27 + 22}, 398 ${evmWireY.p27}`}
                strokeWidth="5"
              />
            </g>
            {/* D2 → J9.25 (RESETz) Signal Orange */}
            <g
              onClick={() => {
                setSelectedNode('d2');
                onTriggerPin('warm');
              }}
              style={{ cursor: 'pointer' }}
            >
              <path
                d={`M 244 ${dueWireY.d2} C 296 ${dueWireY.d2 - 22}, 340 ${evmWireY.p25 - 22}, 398 ${evmWireY.p25}`}
                fill="none"
                stroke="#F05832"
                strokeWidth={isWarm ? '5' : '4'}
                strokeLinecap="round"
              />
              {/* Animated highlight pulse only during active reset/boot */}
              <path
                d={`M 244 ${dueWireY.d2} C 296 ${dueWireY.d2 - 22}, 340 ${evmWireY.p25 - 22}, 398 ${evmWireY.p25}`}
                fill="none"
                stroke="#FDE68A"
                strokeWidth="2.4"
                strokeLinecap="round"
                strokeDasharray={isWarm || isBooting ? undefined : '5 7'}
                strokeOpacity={isWarm || isBooting ? 1 : 0.65}
                className={isWarm || isBooting ? 'animate-signal-dash' : undefined}
              />
              {/* Dupont boots */}
              <rect x="240" y={dueWireY.d2 - 5} width="12" height="10" rx="2" fill="#1C2023" />
              <rect x="388" y={evmWireY.p25 - 5} width="12" height="10" rx="2" fill="#1C2023" />
              {/* Wire label pill */}
              <rect x="282" y="148" width="76" height="17" rx="8.5" fill="rgba(255,255,255,0.92)" stroke="rgba(240,88,50,0.4)" />
              <text x="320" y="159.5" textAnchor="middle" fontSize="7.2" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="#C83D1A">
                D2 · RESETz
              </text>
            </g>

            {/* D3 → J9.28 (MCU_PORz) Deep Coral/Red */}
            <g
              onClick={() => {
                setSelectedNode('d3');
                handleColdClick();
              }}
              style={{ cursor: 'pointer' }}
            >
              <path
                d={`M 244 ${dueWireY.d3} C 294 ${dueWireY.d3}, 340 ${evmWireY.p28}, 398 ${evmWireY.p28}`}
                fill="none"
                stroke="#D94141"
                strokeWidth={isCold ? '5' : '4'}
                strokeLinecap="round"
              />
              <path
                d={`M 244 ${dueWireY.d3} C 294 ${dueWireY.d3}, 340 ${evmWireY.p28}, 398 ${evmWireY.p28}`}
                fill="none"
                stroke="#FECACA"
                strokeWidth="2.4"
                strokeLinecap="round"
                strokeDasharray={isCold || isBooting ? undefined : '5 7'}
                strokeOpacity={isCold || isBooting ? 1 : 0.65}
                className={isCold || isBooting ? 'animate-signal-dash' : undefined}
              />
              {/* Dupont boots */}
              <rect x="240" y={dueWireY.d3 - 5} width="12" height="10" rx="2" fill="#1C2023" />
              <rect x="388" y={evmWireY.p28 - 5} width="12" height="10" rx="2" fill="#1C2023" />
              {/* Wire label pill */}
              <rect x="282" y="198" width="76" height="17" rx="8.5" fill="rgba(255,255,255,0.92)" stroke="rgba(217,65,65,0.38)" />
              <text x="320" y="209.5" textAnchor="middle" fontSize="7.2" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="#B91C1C">
                D3 · PORz
              </text>
            </g>

            {/* GND → J9.27 Charcoal */}
            <g>
              <path
                d={`M 244 ${dueWireY.gnd} C 296 ${dueWireY.gnd + 22}, 340 ${evmWireY.p27 + 22}, 398 ${evmWireY.p27}`}
                fill="none"
                stroke="#2F332E"
                strokeWidth="4"
                strokeLinecap="round"
              />
              {/* Dupont boots */}
              <rect x="240" y={dueWireY.gnd - 5} width="12" height="10" rx="2" fill="#1C2023" />
              <rect x="388" y={evmWireY.p27 - 5} width="12" height="10" rx="2" fill="#1C2023" />
              {/* Wire label pill */}
              <rect x="286" y="274" width="68" height="17" rx="8.5" fill="rgba(255,255,255,0.92)" stroke="rgba(47,51,46,0.28)" />
              <text x="320" y="285.5" textAnchor="middle" fontSize="7.2" fontWeight="700" fontFamily="JetBrains Mono, monospace" fill="#2F332E">
                GND · P27
              </text>
            </g>
          </g>
        </svg>
          </div>
  );
}