# Texas Instruments USB DFU eMMC Flashing & `sbl_mmc` Boot Framework

Scalable, Windows-native tooling for flashing eMMC via USB DFU + Fastboot and booting `sbl_mmc` over USB DFU on TI Sitara EVMs, integrated with `ai-hil.exe`.

## Directory Layout

```text
texas-instruments/
├── README.md
├── boards/
│   └── am62x-lp-evm/
│       ├── board.json          # Board USB DFU, Fastboot, and sbl_mmc configuration
│       └── binaries/
│           ├── README.md       # Expected binary list and Zadig/WinUSB notes
│           └── (firmware files placed locally, not committed)
├── scripts/
│   ├── common.ps1              # Shared helpers (config loading, tool lookup, reset, DFU, UART, fastboot)
│   ├── flash_dfu_emmc.ps1      # Reset -> DFU boot U-Boot -> Fastboot flash eMMC images
│   ├── boot_dfu_sbl_mmc.ps1    # Reset -> DFU boot sbl_mmc stage1 (loads stage2 + appimage from eMMC)
│   └── setup_windows_tools.ps1 # Install/fetch fastboot.exe, dfu-util.exe, and zadig.exe
└── tools/                      # Local tool binaries (populated by setup_windows_tools.ps1)
```

## Quick Start (Windows PowerShell)

1. **Install USB tools (one-time):**
   ```powershell
   .\texas-instruments\scripts\setup_windows_tools.ps1
   ```
   Then run `zadig.exe` (`texas-instruments\tools\zadig\`) while the board is in USB DFU mode and bind the **WinUSB** driver to `VID 0451 / PID 6165` (check your board's `board.json` for exact IDs).

2. **Place firmware binaries** in `texas-instruments\boards\<board>\binaries\` (see `boards\am62x-lp-evm\binaries\README.md`).

3. **Dry-run verification:**
   ```powershell
   .\texas-instruments\scripts\flash_dfu_emmc.ps1 -Board am62x-lp-evm -DryRun
   .\texas-instruments\scripts\boot_dfu_sbl_mmc.ps1 -Board am62x-lp-evm -DryRun
   ```

4. **Flash eMMC via USB DFU + Fastboot:**
   ```powershell
   .\texas-instruments\scripts\flash_dfu_emmc.ps1 -Board am62x-lp-evm -Interfaces interfaces.json
   ```
   Pass `-Interfaces` (from `ai-hil ports --json` discovery) so the script overrides `reset_port` when invoking `ai-hil.exe reset` and automatically sends `fastboot 0` over the `main` UART when U-Boot reaches `=>`.

   Useful flags:
   - `-Profile <path>` — override the `ai-hil` board YAML profile (defaults to `board.json`'s `ai_hil_profile`, or `profiles/boards/am62x_sk.yaml`).
   - `-Interfaces <path>` — pass an `interfaces.json` (or `.yaml`/`.yml`) override file to `ai-hil.exe reset` and read the `main` UART port/baud rate.
   - `-MainUart <COMx>` / `-BaudRate <int>` — explicitly specify the U-Boot console port instead of reading it from `-Interfaces`.
   - `-SkipReset` — skip `ai-hil.exe reset` when the board is already in USB DFU mode.
   - `-DryRun` — print every command that would run without touching hardware.

5. **Boot `sbl_mmc` over USB DFU:**
   ```powershell
   .\texas-instruments\scripts\boot_dfu_sbl_mmc.ps1 -Board am62x-lp-evm -Interfaces interfaces.json
   ```

## Adding a New TI Board (No Script Edits Needed)

1. Copy an existing board directory:
   ```powershell
   Copy-Item -Recurse .\texas-instruments\boards\am62x-lp-evm .\texas-instruments\boards\<new-board>
   ```
2. Edit `texas-instruments\boards\<new-board>\board.json`:
   - `board`: folder/board identifier (e.g., `"am62x-sk"`, `"am62px-sk"`).
   - `soc`: SoC family name (e.g., `"am62x"`).
   - `ai_hil_profile`: optional path (relative to repo root) to the matching `profiles/boards/*.yaml`.
   - `usb_dfu`: `vid`, `pid` (4-hex-digit strings without `0x`), `reset_mode` (`"warm"`, `"cold"`, or `"auto"`), optional `device_wait_s`.
   - `dfu_flash_stages`: ordered list of `{ "alt": "<dfu-alt-name>", "file": "binaries/<filename>" }` sent to boot U-Boot over DFU.
   - `fastboot`: `uart_command`, `prompt_regex`, `device_wait_s`, and `images` (`{ "partition", "file", "offset" }`).
   - `dfu_boot_sbl_mmc`: `{ "alt": "<dfu-alt-name>", "file": "binaries/<sbl-stage1-filename>" }`.
3. Place the new board's firmware binaries under `texas-instruments\boards\<new-board>\binaries\` and update its `binaries\README.md`.
4. Run `flash_dfu_emmc.ps1 -Board <new-board> -DryRun` and `boot_dfu_sbl_mmc.ps1 -Board <new-board> -DryRun`.

## Tool Resolution Order

`common.ps1` resolves executables automatically:
- `dfu-util.exe`: `texas-instruments\tools\` (recursive) → `PATH`
- `fastboot.exe`: `texas-instruments\tools\` (recursive) → `PATH`
- `ai-hil.exe`: `target\release\ai-hil.exe` → `target\debug\ai-hil.exe` → `texas-instruments\tools\` (recursive) → `PATH`

## Verified 3-Stage RAM-Only USB DFU Boot (`boot_usb_dfu`)

Before touching eMMC, verify the board end-to-end by booting `tiboot3.bin` → `tispl.bin` → `u-boot.img` into DDR4 RAM via Studio UI (**Boot Studio → Send U-Boot RAM Firmware**) or `POST /mcp` (`boot_usb_dfu`):

1. Reset target via Firmata open-drain (`COM8` on SK-AM62/AM62x-LP bench, cold `D3` PORz or `auto`).
2. Transfer `tiboot3.bin` (`bootloader`) → `tispl.bin` (`tispl.bin`) → `u-boot.img` (`u-boot.img`) over USB DFU (`~9.2 s` total).
3. Wait for the `=>` prompt on the `main` UART (`COM4` on this bench); interrupts autoboot automatically if needed.
4. Verify interactive U-Boot + DDR4 memory over `write_uart`:
   ```text
   help
   bdinfo
   mw.l 0x82000000 0xDEADBEEF 4
   md.l 0x82000000 4
   mw.l 0x82000010 0xDEADBEEF 4
   cmp.l 0x82000000 0x82000010 4
   ```
