# AM62x LP EVM Binaries

Place the following firmware binaries in this directory before running `flash_dfu_emmc.ps1` or `boot_dfu_sbl_mmc.ps1` with `-Board am62x-lp-evm`.

## Expected Files

### USB DFU U-Boot Stages (`dfu_flash_stages`)
| File | DFU Alt Name | Purpose |
| --- | --- | --- |
| `tiboot3.bin` | `bootloader` | Stage 1 R5 SPL / TIFS bootloader loaded over USB DFU |
| `tispl.bin` | `tispl.bin` | ATF + OP-TEE + DM/A53 SPL image loaded over USB DFU |
| `u-boot.img` | `u-boot.img` | Proper U-Boot image that provides the `fastboot 0` console command |

### Fastboot eMMC Images (`fastboot.images`)
| File | Fastboot Partition | Configured Offset | Purpose |
| --- | --- | --- | --- |
| `sbl_emmc_stage1.release.hs_fs.tiimage` | `tiboot3` | `0x0` | MCU+ SDK eMMC SBL stage 1 image |
| `sbl_emmc_stage2.release.appimage.hs_fs` | `sbl_stage2` | `0x80000` | MCU+ SDK eMMC SBL stage 2 image |
| `appimage` | `appimage` | `0x100000` | Application multicore/appimage loaded from eMMC by `sbl_mmc` |

### USB DFU `sbl_mmc` Boot (`dfu_boot_sbl_mmc`)
| File | DFU Alt Name | Purpose |
| --- | --- | --- |
| `sbl_emmc_stage1.release.hs_fs.tiimage` | `bootloader` | Booted directly over USB DFU; initializes eMMC and loads stage 2 + appimage |

## Windows Driver Requirement (WinUSB / Zadig)

`dfu-util.exe` requires the **WinUSB** driver on Windows to communicate with the TI ROM/SPL USB DFU interface:

- **USB VID:** `0451` (Texas Instruments)
- **USB PID:** `6165`

Setup steps:
1. Run `.\texas-instruments\scripts\setup_windows_tools.ps1` to download `dfu-util.exe`, `fastboot.exe`, and `zadig.exe`.
2. Put the AM62x LP EVM in **USB DFU Boot Mode** and reset/power it on.
3. Launch `texas-instruments\tools\zadig\zadig.exe` as Administrator.
4. Enable **Options → List All Devices**, select the TI DFU device (`0451:6165`), choose **WinUSB** as the target driver, and click **Install Driver** / **Replace Driver**.
5. Verify enumeration:
   ```powershell
   .\texas-instruments\tools\dfu-util\dfu-util.exe -l
   ```
   You should see `[0451:6165]` listed with its DFU alt settings.
