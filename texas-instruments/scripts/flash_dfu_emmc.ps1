<#
.SYNOPSIS
    Flash TI board eMMC images over USB DFU (U-Boot boot) + Fastboot.

.DESCRIPTION
    Generic, board-config-driven flashing script reading texas-instruments\boards\<Board>\board.json:
      1) Resets the board into USB DFU mode via ai-hil.exe reset (unless -SkipReset).
      2) Sends each dfu_flash_stages image over USB DFU via dfu-util.exe.
      3) Enters Fastboot (sends fastboot.uart_command over main UART if known, then waits for fastboot devices)
         and flashes each fastboot.images entry to eMMC via fastboot.exe.

.EXAMPLE
    .\texas-instruments\scripts\flash_dfu_emmc.ps1 -Board am62x-lp-evm -DryRun
    .\texas-instruments\scripts\flash_dfu_emmc.ps1 -Board am62x-lp-evm -Interfaces interfaces.json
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
    [string]$MainUart,

    [Parameter(Mandatory = $false)]
    [int]$BaudRate = 115200,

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

$dfuStages = Get-TiJsonProp $cfg 'dfu_flash_stages'
if (-not $dfuStages -or @($dfuStages).Count -eq 0) {
    throw "Board config '$($boardInfo.ConfigPath)' has no 'dfu_flash_stages' entries."
}

$fastbootCfg = Get-TiJsonProp $cfg 'fastboot'
if (-not $fastbootCfg) {
    throw "Board config '$($boardInfo.ConfigPath)' has no 'fastboot' section."
}
$fastbootImages = Get-TiJsonProp $fastbootCfg 'images'
if (-not $fastbootImages -or @($fastbootImages).Count -eq 0) {
    throw "Board config '$($boardInfo.ConfigPath)' has no 'fastboot.images' entries."
}
$fbUartCmd = Get-TiJsonProp $fastbootCfg 'uart_command'
$fbPromptRegex = [string](Get-TiJsonProp $fastbootCfg 'prompt_regex' '=>')
$fbWaitSeconds = [int](Get-TiJsonProp $fastbootCfg 'device_wait_s' 20)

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

$fastbootPath = Resolve-TiToolPath -ToolName 'fastboot.exe' -Required:(-not $DryRun)
if (-not $fastbootPath) {
    $fastbootPath = 'fastboot.exe'
    if ($DryRun) {
        Write-TiStep "[DRY-RUN] [NOTE: fastboot.exe not installed yet; showing expected command]"
    }
}

Write-TiStep "Board: $($cfg.board) (SoC: $($cfg.soc)) | DFU VID:PID = ${vid}:${usbPid} | Config: $($boardInfo.ConfigPath)"

# Step 1: Reset board into USB DFU mode
if ($SkipReset) {
    Write-TiStep "Step 1/3: Skipping board reset (-SkipReset)."
} else {
    Write-TiStep "Step 1/3: Resetting board into USB DFU mode ($resetMode)..."
    Invoke-TiBoardReset -AiHilPath $aiHilPath -Mode $resetMode -Profile $Profile -Interfaces $Interfaces -DryRun:$DryRun
}

# Step 2: Send DFU U-Boot boot stages
$stageCount = @($dfuStages).Count
Write-TiStep "Step 2/3: Sending $stageCount DFU stage(s) to boot U-Boot..."
$stageIndex = 0
foreach ($stage in $dfuStages) {
    $stageIndex++
    $alt = [string](Get-TiJsonProp $stage 'alt')
    $relFile = [string](Get-TiJsonProp $stage 'file')
    $fullPath = Resolve-TiBoardFile -BoardDir $boardInfo.BoardDir -RelativePath $relFile

    Write-TiStep "  DFU stage $stageIndex/$stageCount (alt='$alt'): $relFile"
    Wait-TiDfuDevice -DfuUtilPath $dfuUtilPath -Vid $vid -ProductId $usbPid -TimeoutSeconds $dfuWaitSeconds -DryRun:$DryRun
    Invoke-TiDfuDownload -DfuUtilPath $dfuUtilPath -Vid $vid -ProductId $usbPid -Alt $alt -FilePath $fullPath -Reset -DryRun:$DryRun
}

# Step 3: Enter Fastboot and flash eMMC images
Write-TiStep "Step 3/3: Entering Fastboot and flashing eMMC images..."

$uartPort = $MainUart
$uartBaud = $BaudRate
if ([string]::IsNullOrWhiteSpace($uartPort) -and -not [string]::IsNullOrWhiteSpace($Interfaces)) {
    $mainUartInfo = Get-TiMainUartFromInterfaces -InterfacesPath $Interfaces
    if ($mainUartInfo) {
        $uartPort = $mainUartInfo.Port
        $uartBaud = $mainUartInfo.BaudRate
        Write-TiStep "  Resolved main UART from interfaces file: $uartPort @ $uartBaud baud"
    }
}

if (-not [string]::IsNullOrWhiteSpace($fbUartCmd)) {
    if (-not [string]::IsNullOrWhiteSpace($uartPort)) {
        Send-TiUartCommand -Port $uartPort -BaudRate $uartBaud -Command ([string]$fbUartCmd) -PromptRegex $fbPromptRegex -TimeoutSeconds $fbWaitSeconds -DryRun:$DryRun
    } elseif ($DryRun) {
        Write-TiStep "[DRY-RUN] UART command '$fbUartCmd' (prompt '$fbPromptRegex') skipped unless -Interfaces (with role='main') or -MainUart is provided"
    } else {
        Write-TiStep "  No main UART specified; waiting directly for Fastboot enumeration (send '$fbUartCmd' manually if U-Boot does not auto-enter Fastboot)."
    }
}

Wait-TiFastbootDevice -FastbootPath $fastbootPath -TimeoutSeconds $fbWaitSeconds -DryRun:$DryRun

$imageCount = @($fastbootImages).Count
$imageIndex = 0
foreach ($img in $fastbootImages) {
    $imageIndex++
    $partition = [string](Get-TiJsonProp $img 'partition')
    $relFile = [string](Get-TiJsonProp $img 'file')
    $offset = [string](Get-TiJsonProp $img 'offset' '')
    $fullPath = Resolve-TiBoardFile -BoardDir $boardInfo.BoardDir -RelativePath $relFile

    Write-TiStep "  Fastboot image $imageIndex/$imageCount (partition='$partition'): $relFile"
    Invoke-TiFastbootFlash -FastbootPath $fastbootPath -Partition $partition -FilePath $fullPath -Offset $offset -DryRun:$DryRun
}

Write-TiStep "Done (board='$Board', dryRun=$([bool]$DryRun))."
