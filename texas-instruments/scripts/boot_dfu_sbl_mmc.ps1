<#
.SYNOPSIS
    Boot TI board sbl_mmc stage 1 over USB DFU.

.DESCRIPTION
    Generic, board-config-driven script reading texas-instruments\boards\<Board>\board.json:
      1) Resets the board into USB DFU mode via ai-hil.exe reset (unless -SkipReset).
      2) Waits for USB DFU VID:PID enumeration via dfu-util.exe -l.
      3) Sends dfu_boot_sbl_mmc.file over USB DFU so sbl_mmc boots from RAM and loads stage2 + appimages from eMMC.

.EXAMPLE
    .\texas-instruments\scripts\boot_dfu_sbl_mmc.ps1 -Board am62x-lp-evm -DryRun
    .\texas-instruments\scripts\boot_dfu_sbl_mmc.ps1 -Board am62x-lp-evm -Interfaces interfaces.json
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $false)]
    [string]$Board = 'am62x-lp-evm',

    [Parameter(Mandatory = $false)]
    [string]$Profile,

    [Parameter(Mandatory = $false)]
    [string]$Interfaces,

    [Parameter(Mandatory = $false)]
    [switch]$DryRun,

    [Parameter(Mandatory = $false)]
    [switch]$SkipReset
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'common.ps1')

$boardInfo = Get-TiBoardConfig -Board $Board
$cfg = $boardInfo.Config
$usbDfu = Get-TiJsonProp $cfg 'usb_dfu'
$vid = [string](Get-TiJsonProp $usbDfu 'vid')
$usbPid = [string](Get-TiJsonProp $usbDfu 'pid')
$resetMode = [string](Get-TiJsonProp $usbDfu 'reset_mode' 'warm')
$dfuWaitSeconds = [int](Get-TiJsonProp $usbDfu 'device_wait_s' 20)

$sblCfg = Get-TiJsonProp $cfg 'dfu_boot_sbl_mmc'
if (-not $sblCfg) {
    throw "Board config '$($boardInfo.ConfigPath)' has no 'dfu_boot_sbl_mmc' section."
}
$alt = [string](Get-TiJsonProp $sblCfg 'alt')
$relFile = [string](Get-TiJsonProp $sblCfg 'file')
$sblFile = Resolve-TiBoardFile -BoardDir $boardInfo.BoardDir -RelativePath $relFile

if ([string]::IsNullOrWhiteSpace($Profile)) {
    $Profile = [string](Get-TiJsonProp $cfg 'ai_hil_profile' 'profiles/boards/am62x_sk.yaml')
}

$aiHilPath = Resolve-TiToolPath -ToolName 'ai-hil.exe' -Required:(-not $DryRun -and -not $SkipReset)
if (-not $aiHilPath) {
    $aiHilPath = 'ai-hil.exe'
}

$dfuUtilPath = Resolve-TiToolPath -ToolName 'dfu-util.exe' -Required:(-not $DryRun)
if (-not $dfuUtilPath) {
    $dfuUtilPath = 'dfu-util.exe'
    if ($DryRun) {
        Write-TiStep "[DRY-RUN] [NOTE: dfu-util.exe not installed yet; showing expected command]"
    }
}

Write-TiStep "Board: $($cfg.board) (SoC: $($cfg.soc)) | DFU VID:PID = ${vid}:${usbPid} | Config: $($boardInfo.ConfigPath)"

# Step 1: Reset board into USB DFU mode
if ($SkipReset) {
    Write-TiStep "Step 1/2: Skipping board reset (-SkipReset)."
} else {
    Write-TiStep "Step 1/2: Resetting board into USB DFU mode ($resetMode)..."
    Invoke-TiBoardReset -AiHilPath $aiHilPath -Mode $resetMode -Profile $Profile -Interfaces $Interfaces -DryRun:$DryRun
}

# Step 2: Wait for DFU enumeration and send sbl_mmc stage1
Write-TiStep "Step 2/2: Sending sbl_mmc stage1 (alt='$alt'): $relFile"
Wait-TiDfuDevice -DfuUtilPath $dfuUtilPath -Vid $vid -ProductId $usbPid -TimeoutSeconds $dfuWaitSeconds -DryRun:$DryRun
Invoke-TiDfuDownload -DfuUtilPath $dfuUtilPath -Vid $vid -ProductId $usbPid -Alt $alt -FilePath $sblFile -Reset -DryRun:$DryRun

Write-TiStep "Done (board='$Board', dryRun=$([bool]$DryRun))."
