export const BOARD_INFO = {
  id: 'am62x_sk',
  name: 'SK-AM62 (PROC114E3)',
  shortName: 'SK-AM62',
  soc: 'AM62x GP',
  bootMode: 'UART BOOT',
  swConfig: 'SW1/SW2: UART BOOT',
  firmataPort: 'COM6',
  firmataVersion: 'StandardFirmata v2.5 · 3.3V',
  xdsSerial: 'S62A0198',
  logicHost: '127.0.0.1:10530',
  logicChannels: {
    ch0: 'SCL',
    ch1: 'SDA',
  },
};

export const MCP_ENDPOINT_CONFIG = {
  mcpServers: {
    'ai-hil-harness': {
      url: 'http://127.0.0.1:8765/mcp',
      transport: 'streamable-http',
      board: 'am62x_sk',
      profile: 'profiles/boards/am62x_sk.yaml',
      capabilities: ['uart', 'firmata-reset', 'usb-dfu', 'saleae-logic2', 'xds110'],
    },
  },
};

export const HARDWARE_RAILS = [
  {
    id: 'warm',
    label: 'Warm Reset',
    wire: 'D2 → J9.25',
    signal: 'RESETz',
    level: '3.3V · Active Low',
    status: 'IDLE',
    tone: 'amber',
  },
  {
    id: 'cold',
    label: 'Cold Reset',
    wire: 'D3 → J9.28',
    signal: 'MCU_PORz',
    level: '3.3V · Active Low',
    status: 'IDLE',
    tone: 'rose',
  },
  {
    id: 'xds110',
    label: 'XDS110 Probe',
    wire: 'S62A0198',
    signal: 'JTAG / cJTAG',
    level: 'TI Debug Probe',
    status: 'READY',
    tone: 'emerald',
  },
  {
    id: 'firmata',
    label: 'Firmata Pool',
    wire: 'COM6 · 57600',
    signal: 'Arduino Due',
    level: 'v2.5 · 0 clients',
    status: 'ONLINE',
    tone: 'emerald',
  },
];

export const INITIAL_PORTS = [
  {
    id: 'COM9',
    name: 'COM9',
    role: 'Main UART0',
    subtitle: 'RBL / SBL / U-Boot',
    baud: 115200,
    attached: false,
    busy: false,
    eol: 'CRLF',
    logs: [
      { ts: '10:14:02.114', text: '01000000011a0000616d3632780000000000000047502020', type: 'rx' },
      { ts: '10:14:02.118', text: 'C', type: 'info' },
      { ts: '10:14:04.402', text: 'U-Boot SPL 2024.04-ti-g9c5a2b (Nov 18 2024 - 14:22:09 +0000)', type: 'rx' },
      { ts: '10:14:04.519', text: 'SYSFW ABI: 3.1 (firmware rev 0x000a "10.0.8--v10.00.08")', type: 'rx' },
      { ts: '10:14:05.012', text: 'SPL initial stack usage: 13408 bytes', type: 'rx' },
      { ts: '10:14:05.288', text: 'Trying to boot from DFU', type: 'info' },
      { ts: '10:14:06.901', text: '=> ', type: 'prompt' },
    ],
  },
  {
    id: 'COM10',
    name: 'COM10',
    role: 'WKUP UART0',
    subtitle: 'DM / TIFS Trace',
    baud: 115200,
    attached: false,
    busy: false,
    eol: 'LF',
    logs: [
      { ts: '10:14:04.410', text: '[TIFS] Boot notification received (SOC: AM62x GP)', type: 'rx' },
      { ts: '10:14:04.455', text: '[DM] Starting Device Manager v10.00.08', type: 'rx' },
      { ts: '10:14:04.492', text: '[DM] Power domains initialized: MAIN, MCU, WKUP', type: 'info' },
    ],
  },
  {
    id: 'COM11',
    name: 'COM11',
    role: 'MCU UART0',
    subtitle: 'MCU R5F0_0 Console',
    baud: 115200,
    attached: false,
    busy: false,
    eol: 'CRLF',
    logs: [
      { ts: '10:14:03.908', text: '[MCU_R5F] Waiting for SBL image handoff...', type: 'rx' },
      { ts: '10:14:04.880', text: '[MCU_R5F] Heartbeat OK (tick=0x00001a40)', type: 'info' },
    ],
  },
  {
    id: 'COM12',
    name: 'COM12',
    role: 'M4F / Main1',
    subtitle: 'Secondary Core Log',
    baud: 115200,
    attached: false,
    busy: false,
    eol: 'LF',
    logs: [
      { ts: '10:14:05.102', text: '[M4F_0] RemoteProc idle — no firmware loaded', type: 'rx' },
    ],
  },
];

export const DFU_STAGES = [
  {
    id: 'tiboot3',
    file: 'tiboot3.bin',
    label: 'R5F Bootloader',
    size: '312 KB',
    alt: 'bootloader',
    durationMs: 1100,
    logLine: 'DFU alt="bootloader" (tiboot3.bin, 312 KB) -> CRC32 OK, jumping to 0x43c00000',
  },
  {
    id: 'tispl',
    file: 'tispl.bin',
    label: 'ATF / OP-TEE / DM',
    size: '1.14 MB',
    alt: 'tispl.bin',
    durationMs: 1400,
    logLine: 'DFU alt="tispl.bin" (1.14 MB) -> Authentication passed (GP), starting A53 SPL',
  },
  {
    id: 'uboot',
    file: 'u-boot.img',
    label: 'U-Boot Proper',
    size: '1.28 MB',
    alt: 'u-boot.img',
    durationMs: 1300,
    logLine: 'U-Boot 2024.04-ti (Nov 18 2024) · DRAM: 2 GiB · MMC: mmc@fa10000: 0, mmc@fa00000: 1',
  },
  {
    id: 'prompt',
    file: '=> prompt',
    label: 'Interactive Shell',
    size: 'ready',
    alt: 'uart0',
    durationMs: 700,
    logLine: 'Hit any key to stop autoboot: 0\n=> ',
  },
];

export const HELLO_WORLD_STEPS = [
  {
    id: 'reset',
    label: 'Reset (D2)',
    detail: 'Pulse J9.25 low 150ms',
    durationMs: 650,
    logLine: '[Firmata COM6] D2 -> LOW (150ms) -> HIGH (RESETz released)',
  },
  {
    id: 'rbl',
    label: 'RBL Ready',
    detail: 'Detect XMODEM "C" beacon',
    durationMs: 850,
    logLine: '[COM9] ROM Bootloader beacon detected (0x43 "C") · AM62x GP',
  },
  {
    id: 'sbl',
    label: 'SBL UART',
    detail: 'Stream sbl_uart.release.hs_fs',
    durationMs: 1200,
    logLine: '[COM9] XMODEM-1K sent sbl_uart.release.hs_fs.tiimage (248 KB) in 1.18s',
  },
  {
    id: 'app',
    label: 'Appimages',
    detail: 'Load hello_world.appimage',
    durationMs: 1100,
    logLine: '[COM9] Loaded hello_world.am62x-sk.r5fss0-0.appimage -> entry 0x70000000',
  },
  {
    id: 'verified',
    label: 'Verified',
    detail: 'Banner matched on COM9',
    durationMs: 600,
    logLine: 'Hello World! [SK-AM62 PROC114E3 · MCU_R5F0_0 · FREERTOS] PASS',
  },
];

export const INITIAL_I2C_TRANSACTIONS = [
  {
    id: 1,
    timeUs: 120.4,
    endUs: 248.0,
    addr: '0x3B',
    rw: 'W',
    payload: '0x02 0x1F',
    ack: true,
    note: 'TPS65219 PMIC · BUCK1 VOUT config',
  },
  {
    id: 2,
    timeUs: 310.8,
    endUs: 468.2,
    addr: '0x3B',
    rw: 'R',
    payload: '0x00 0x80',
    ack: true,
    note: 'TPS65219 PMIC · Status readback (PWR OK)',
  },
  {
    id: 3,
    timeUs: 540.0,
    endUs: 660.5,
    addr: '0x51',
    rw: 'W',
    payload: '0x00 0x00',
    ack: true,
    note: 'Board ID EEPROM · Set read pointer',
  },
  {
    id: 4,
    timeUs: 702.2,
    endUs: 920.6,
    addr: '0x51',
    rw: 'R',
    payload: '0xEE 0x33 0x55 0xAA',
    ack: true,
    note: 'Board ID EEPROM · Header magic',
  },
  {
    id: 5,
    timeUs: 1012.5,
    endUs: 1098.0,
    addr: '0x22',
    rw: 'W',
    payload: '0x04',
    ack: false,
    note: 'IO Expander probe · NACK (unpopulated)',
  },
  {
    id: 6,
    timeUs: 1188.0,
    endUs: 1344.8,
    addr: '0x48',
    rw: 'R',
    payload: '0x1D 0x40',
    ack: true,
    note: 'TMP102 Temp Sensor · 29.25 °C',
  },
  {
    id: 7,
    timeUs: 1425.2,
    endUs: 1580.4,
    addr: '0x3B',
    rw: 'W',
    payload: '0x1A 0x01',
    ack: true,
    note: 'TPS65219 PMIC · LDO3 enable',
  },
];

export const XDS110_CORES = [
  { id: 'R5F0_0', name: 'WKUP R5F0_0', arch: 'Cortex-R5F', freq: '400 MHz', state: 'Running', pc: '0x43C04810' },
  { id: 'M4F_0', name: 'MCU M4F0_0', arch: 'Cortex-M4F', freq: '400 MHz', state: 'Halted', pc: '0x050001A4' },
  { id: 'A53_0', name: 'MAIN A53_0', arch: 'Cortex-A53', freq: '1.4 GHz', state: 'Running', pc: '0x808012C8' },
];

function buildSeededTimeline() {
  // 42 events encoding execution status only: 'ok' | 'slow' | 'error'
  const raw = [
    ['gui', 'bench_profile_load', 'Loaded profiles/boards/am62x_sk.yaml', 42, 'ok', { profile: 'am62x_sk.yaml' }, { uarts: 4, xds110: 'S62A0198' }],
    ['mcp-http', 'uart_enumerate', 'Enumerated FT4232H COM9–COM12', 19, 'ok', { chip: 'FT4232H' }, { ports: ['COM9', 'COM10', 'COM11', 'COM12'] }],
    ['mcp-http', 'xds110_probe_status', 'Probe S62A0198 online · 3.30V', 28, 'ok', { serial: 'S62A0198' }, { voltage_mv: 3302, target: 'AM62x GP' }],
    ['mcp-http', 'uart_read', 'Drained 212 B from COM9', 14, 'ok', { port: 'COM9' }, { bytes: 212 }],
    ['mcp-http', 'uart_read', 'Drained 64 B from COM10', 11, 'ok', { port: 'COM10' }, { bytes: 64 }],
    ['mcp-http', 'logic_status', 'Saleae Logic 2 ready @ 10530', 16, 'ok', { host: '127.0.0.1:10530' }, { connected: true }],
    ['mcp-http', 'uart_attach', 'Attached writer to COM9', 18, 'ok', { port: 'COM9' }, { attached: true }],
    ['mcp-http', 'uart_expect', 'Matched RBL beacon "C" on COM9', 380, 'ok', { port: 'COM9', pattern: 'C' }, { matched: true }],
    ['mcp-http', 'uart_write', 'Sent "version" to COM9', 22, 'ok', { port: 'COM9', command: 'version' }, { bytes: 9 }],
    ['mcp-http', 'firmata_pulse_reset', 'Warm reset D2 → J9.25 (150ms)', 164, 'ok', { pin: 'D2', pulse_ms: 150 }, { ack: true }],
    ['mcp-http', 'uart_expect', 'Detected AM62x GP ROM header', 295, 'ok', { port: 'COM9', pattern: '616d3632' }, { matched: true }],
    ['mcp-http', 'uart_read', 'Captured SPL banner on COM9', 32, 'ok', { port: 'COM9' }, { lines: 8 }],
    ['mcp-http', 'dfu_send_directory', 'Staged tiboot3.bin (312 KB)', 1120, 'slow', { file: 'tiboot3.bin' }, { crc32: 'OK' }],
    ['mcp-http', 'dfu_send_directory', 'Staged tispl.bin (1.14 MB)', 1410, 'slow', { file: 'tispl.bin' }, { auth: 'GP' }],
    ['mcp-http', 'dfu_send_directory', 'Staged u-boot.img (1.28 MB)', 1290, 'slow', { file: 'u-boot.img' }, { status: 'OK' }],
    ['mcp-http', 'uart_expect', 'Matched U-Boot prompt "=> "', 412, 'ok', { port: 'COM9', pattern: '=> ' }, { matched: true }],
    ['mcp-http', 'reset_target', 'Warm reset pulse D2 (150ms)', 162, 'ok', { mode: 'warm', pin: 'D2' }, { ack: true }],
    ['gui', 'logic_capture', 'GUI capture 2ms @ 25 MS/s', 540, 'ok', { rate: '25 MS/s', duration: '2ms' }, { samples: 50000 }],
    ['mcp-http', 'read_i2c', 'Decoded 7 frames (TMP102 29.2°C)', 288, 'ok', { scl: 'CH0', sda: 'CH1' }, { frames: 7, ack: 6, nack: 1 }],
    ['mcp-http', 'uart_write', 'Sent "printenv" to COM9', 24, 'ok', { port: 'COM9', command: 'printenv' }, { bytes: 10 }],
    ['mcp-http', 'uart_read', 'Read env table (18 vars)', 19, 'ok', { port: 'COM9' }, { bytes: 428 }],
    ['mcp-http', 'uart_write', 'Sent "i2c probe" to COM9', 25, 'ok', { port: 'COM9', command: 'i2c probe' }, { bytes: 11 }],
    ['mcp-http', 'uart_expect', 'Matched "3B 48 51" on COM9', 140, 'ok', { port: 'COM9', pattern: '3B 48 51' }, { matched: true }],
    ['mcp-http', 'uart_read', 'Polled COM10 DM trace', 15, 'ok', { port: 'COM10' }, { bytes: 142 }],
    ['mcp-http', 'uart_read', 'Polled COM11 MCU R5F heartbeat', 12, 'ok', { port: 'COM11' }, { bytes: 58 }],
    ['mcp-http', 'xds110_read_reg', 'Read CTRLMMR_DEVSTAT', 34, 'ok', { addr: '0x43000030' }, { value: '0x0000027B' }],
    ['mcp-http', 'uart_write', 'Sent "bdinfo" to COM9', 21, 'ok', { port: 'COM9', command: 'bdinfo' }, { bytes: 8 }],
    ['mcp-http', 'uart_expect', 'Matched "DRAM bank" on COM9', 110, 'ok', { port: 'COM9', pattern: 'DRAM bank' }, { matched: true }],
    ['mcp-http', 'read_i2c', 'TPS65219 PMIC status OK', 175, 'ok', { addr: '0x3B' }, { pwr_ok: true }],
    ['mcp-http', 'read_i2c', 'EEPROM magic 0xEE3355AA OK', 164, 'ok', { addr: '0x51' }, { magic: 'EE3355AA' }],
    ['mcp-http', 'uart_read', 'Drained COM12 M4F idle log', 9, 'ok', { port: 'COM12' }, { bytes: 44 }],
    ['mcp-http', 'uart_expect', 'Verified prompt idle on COM9', 92, 'ok', { port: 'COM9', pattern: '=> ' }, { matched: true }],
    ['mcp-http', 'xds110_probe_status', 'Check JTAG link stability', 27, 'ok', { serial: 'S62A0198' }, { voltage_mv: 3301 }],
    ['mcp-http', 'uart_read', 'Heartbeat read COM9', 10, 'ok', { port: 'COM9' }, { bytes: 3 }],
    ['mcp-http', 'uart_read', 'Heartbeat read COM10', 11, 'ok', { port: 'COM10' }, { bytes: 28 }],
    ['mcp-http', 'uart_expect', 'Checked boot ready marker', 120, 'ok', { port: 'COM9', pattern: 'ready' }, { matched: true }],
    ['mcp-http', 'read_i2c', 'TMP102 poll 29.25 °C', 182, 'ok', { addr: '0x48' }, { temp_c: 29.25 }],
    ['mcp-http', 'uart_yield', 'Yielded COM9 to observer', 14, 'ok', { port: 'COM9' }, { attached: false }],
    ['mcp-http', 'firmata_pulse_reset', 'Warm reset pulse D2 (150ms)', 168, 'ok', { pin: 'D2', pulse_ms: 150 }, { ack: true }],
    ['mcp-http', 'read_i2c', 'NACK on unpopulated 0x22 expander', 214, 'error', { addr: '0x22' }, { ack: false, error: 'I2C_NACK' }],
    ['mcp-http', 'firmata_pulse_reset', 'Cold PORz recovery D3 (retry)', 1180, 'slow', { pin: 'D3', pulse_ms: 300 }, { ack: true }],
    ['mcp-http', 'uart_expect', 'Matched prompt "=> " on COM9', 412, 'ok', { port: 'COM9', pattern: '=> ' }, { matched: true }],
  ];

  // Produce newest-first array with realistic timestamps
  const baseSec = 10 * 3600 + 11 * 60 + 20;
  const list = raw.map(([source, tool, summary, durationMs, tone, params, result], idx) => {
    const totalMs = (baseSec + idx * 4) * 1000 + ((idx * 137) % 900);
    const h = Math.floor(totalMs / 3600000);
    const m = Math.floor((totalMs % 3600000) / 60000);
    const s = Math.floor((totalMs % 60000) / 1000);
    const ms = totalMs % 1000;
    const pad = (n, l = 2) => String(n).padStart(l, '0');
    const status = tone === 'error' ? 'error' : tone === 'slow' ? 'slow' : 'ok';
    return {
      id: `evt-${100 + idx}`,
      ts: `${pad(h)}:${pad(m)}:${pad(s)}.${pad(ms, 3)}`,
      source,
      tool,
      summary,
      durationMs,
      tone: status,
      status,
      params,
      result,
    };
  });

  return list.reverse();
}

export const INITIAL_TIMELINE = buildSeededTimeline();

export const MOCK_UART_RESPONSES = {
  help: [
    'Available mock U-Boot commands:',
    '  version   - print monitor, compiler and linker version',
    '  printenv  - print environment variables',
    '  boot      - boot default kernel image',
    '  ls        - list files on boot partition',
    '  i2c probe - probe devices on i2c bus 0',
    '  bdinfo    - print Board Info structure',
    '  reset     - perform warm RESET of the CPU',
    '  clear     - clear terminal buffer',
  ],
  version: [
    'U-Boot 2024.04-ti-g9c5a2b (Nov 18 2024 - 14:22:09 +0000)',
    'aarch64-oe-linux-gcc (GCC) 13.3.0',
    'GNU ld (GNU Binutils) 2.42.0',
  ],
  printenv: [
    'arch=arm',
    'board=am62x',
    'board_name=am62x',
    'bootcmd=run findfdt; run envboot; run init_${boot}; run boot_rprocs',
    'baudrate=115200',
    'console=ttyS2,115200n8',
    'soc=k3',
  ],
  boot: [
    '## Booting kernel from FIT Image at 90000000 ...',
    '   Loading Kernel Image ... OK',
    '   Loading Device Tree  ... OK (k3-am625-sk.dtb)',
    'Starting kernel ...',
  ],
  ls: [
    '  2643968   tiboot3.bin',
    '  1128448   tispl.bin',
    '  1384224   u-boot.img',
    '     1422   uEnv.txt',
    '4 file(s), 0 dir(s)',
  ],
  'i2c probe': [
    'Valid chip addresses: 3B 48 51',
    '(0x3B TPS65219, 0x48 TMP102, 0x51 EEPROM)',
  ],
  bdinfo: [
    'boot_params = 0x0000000000000000',
    'DRAM bank   = 0x0000000080000000 -> 0x0000000100000000 (2 GiB)',
    'relocaddr   = 0x00000000ffef1000',
    'TLB addr    = 0x00000000ffff0000',
  ],
  reset: ['resetting ...', '[RESETz asserted via SoC]', '=> '],
};

export function nowTimestamp() {
  const d = new Date();
  const pad = (n, l = 2) => String(n).padStart(l, '0');
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}.${pad(
    d.getMilliseconds(),
    3
  )}`;
}
