# Shared helper functions for TI USB DFU eMMC flashing and sbl_mmc boot scripts.
# Compatible with Windows PowerShell 5.1 and PowerShell 7+.

Set-StrictMode -Version Latest

function Get-TiFrameworkRoot {
    return (Split-Path -Parent $PSScriptRoot)
}

function Get-TiRepoRoot {
    return (Split-Path -Parent (Get-TiFrameworkRoot))
}

function Get-TiJsonProp {
    param(
        [Parameter(Mandatory = $false)]
        $Object,
        [Parameter(Mandatory = $true)]
        [string]$Name,
        [Parameter(Mandatory = $false)]
        $Default = $null
    )
    if ($null -eq $Object) {
        return $Default
    }
    $prop = $Object.PSObject.Properties[$Name]
    if ($null -eq $prop -or $null -eq $prop.Value) {
        return $Default
    }
    return $prop.Value
}

function Format-TiArg {
    param([Parameter(Mandatory = $true)][string]$Value)
    if ($Value -match '[\s"]') {
        return '"' + ($Value -replace '"', '\"') + '"'
    }
    return $Value
}

function Format-TiCommand {
    param(
        [Parameter(Mandatory = $true)][string]$Executable,
        [Parameter(Mandatory = $false)][string[]]$Arguments = @()
    )
    $parts = @((Format-TiArg $Executable))
    foreach ($arg in $Arguments) {
        $parts += (Format-TiArg $arg)
    }
    return ($parts -join ' ')
}

function Write-TiStep {
    param([Parameter(Mandatory = $true)][string]$Message)
    Write-Host ("[TI-DFU] " + $Message) -ForegroundColor Cyan
}

function Resolve-TiInputPath {
    param(
        [Parameter(Mandatory = $false)][string]$Path,
        [Parameter(Mandatory = $false)][string]$FallbackBase = (Get-TiRepoRoot)
    )
    if ([string]::IsNullOrWhiteSpace($Path)) {
        return $null
    }
    if ([System.IO.Path]::IsPathRooted($Path)) {
        return $Path
    }
    $fromCwd = Join-Path (Get-Location).Path $Path
    if (Test-Path -LiteralPath $fromCwd) {
        return (Resolve-Path -LiteralPath $fromCwd).Path
    }
    $fromFallback = Join-Path $FallbackBase $Path
    if (Test-Path -LiteralPath $fromFallback) {
        return (Resolve-Path -LiteralPath $fromFallback).Path
    }
    return $fromFallback
}

function Get-TiBoardConfig {
    param(
        [Parameter(Mandatory = $true)][string]$Board
    )
    $frameworkRoot = Get-TiFrameworkRoot
    $boardDir = Join-Path (Join-Path $frameworkRoot 'boards') $Board
    $configPath = Join-Path $boardDir 'board.json'

    if (-not (Test-Path -LiteralPath $configPath)) {
        throw "Board config not found: $configPath"
    }

    $raw = Get-Content -LiteralPath $configPath -Raw -Encoding UTF8
    $config = $raw | ConvertFrom-Json

    if (-not (Get-TiJsonProp $config 'board') -or -not (Get-TiJsonProp $config 'soc')) {
        throw "Board config '$configPath' must define 'board' and 'soc'."
    }
    if (-not (Get-TiJsonProp $config 'usb_dfu')) {
        throw "Board config '$configPath' must define 'usb_dfu'."
    }

    return [PSCustomObject]@{
        Board      = $Board
        BoardDir   = $boardDir
        ConfigPath = $configPath
        Config     = $config
    }
}

function Resolve-TiBoardFile {
    param(
        [Parameter(Mandatory = $true)][string]$BoardDir,
        [Parameter(Mandatory = $true)][string]$RelativePath
    )
    if ([System.IO.Path]::IsPathRooted($RelativePath)) {
        return $RelativePath
    }
    $normalized = $RelativePath -replace '/', '\'
    return (Join-Path $BoardDir $normalized)
}

function Resolve-TiToolPath {
    param(
        [Parameter(Mandatory = $true)][string]$ToolName,
        [switch]$Required
    )
    $frameworkRoot = Get-TiFrameworkRoot
    $repoRoot = Get-TiRepoRoot
    $toolsDir = Join-Path $frameworkRoot 'tools'

    $candidates = New-Object System.Collections.Generic.List[string]

    if ($ToolName -ieq 'ai-hil.exe' -or $ToolName -ieq 'ai-hil') {
        $candidates.Add((Join-Path $repoRoot 'target\release\ai-hil.exe'))
        $candidates.Add((Join-Path $repoRoot 'target\debug\ai-hil.exe'))
        $candidates.Add((Join-Path $toolsDir 'ai-hil\ai-hil.exe'))
    }

    if (Test-Path -LiteralPath $toolsDir) {
        $exeName = if ($ToolName.EndsWith('.exe', [System.StringComparison]::OrdinalIgnoreCase)) { $ToolName } else { "$ToolName.exe" }
        $found = Get-ChildItem -LiteralPath $toolsDir -Filter $exeName -Recurse -File -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($found) {
            $candidates.Add($found.FullName)
        }
    }

    foreach ($candidate in $candidates) {
        if (Test-Path -LiteralPath $candidate) {
            return (Resolve-Path -LiteralPath $candidate).Path
        }
    }

    $cmd = Get-Command $ToolName -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($cmd -and $cmd.Source) {
        return $cmd.Source
    }

    if ($Required) {
        throw "Required tool '$ToolName' not found in texas-instruments\tools\, target\release\, or PATH. Run texas-instruments\scripts\setup_windows_tools.ps1."
    }
    return $null
}

function Get-TiMainUartFromInterfaces {
    param(
        [Parameter(Mandatory = $false)][string]$InterfacesPath
    )
    if ([string]::IsNullOrWhiteSpace($InterfacesPath)) {
        return $null
    }
    $resolved = Resolve-TiInputPath -Path $InterfacesPath
    if (-not (Test-Path -LiteralPath $resolved)) {
        throw "Interfaces file not found: $resolved"
    }

    $ext = [System.IO.Path]::GetExtension($resolved).ToLowerInvariant()
    if ($ext -eq '.json') {
        $data = (Get-Content -LiteralPath $resolved -Raw -Encoding UTF8) | ConvertFrom-Json
        $uarts = Get-TiJsonProp $data 'uarts'
        if ($null -eq $uarts) {
            return $null
        }
        foreach ($uart in $uarts) {
            $role = Get-TiJsonProp $uart 'role'
            if ($role -and ($role.ToString().Equals('main', [System.StringComparison]::OrdinalIgnoreCase))) {
                $baud = [int](Get-TiJsonProp $uart 'baud_rate' 115200)
                return [PSCustomObject]@{
                    Port     = [string](Get-TiJsonProp $uart 'port')
                    BaudRate = $baud
                    Label    = [string](Get-TiJsonProp $uart 'label' 'Main UART')
                }
            }
        }
        return $null
    }

    Write-Warning "UART extraction from '$ext' interfaces files is only supported for .json; pass -MainUart explicitly if needed."
    return $null
}

function Invoke-TiBoardReset {
    param(
        [Parameter(Mandatory = $true)][string]$AiHilPath,
        [Parameter(Mandatory = $false)][string]$Mode = 'warm',
        [Parameter(Mandatory = $false)][string]$Profile,
        [Parameter(Mandatory = $false)][string]$Interfaces,
        [switch]$DryRun
    )
    $argsList = @('reset', '--mode', $Mode)

    if (-not [string]::IsNullOrWhiteSpace($Profile)) {
        $resolvedProfile = Resolve-TiInputPath -Path $Profile
        $argsList += @('--profile', $resolvedProfile)
    }

    if (-not [string]::IsNullOrWhiteSpace($Interfaces)) {
        $resolvedInterfaces = Resolve-TiInputPath -Path $Interfaces
        $argsList += @('--interfaces', $resolvedInterfaces)
    }

    $cmdLine = Format-TiCommand -Executable $AiHilPath -Arguments $argsList
    if ($DryRun) {
        Write-TiStep "[DRY-RUN] $cmdLine"
        return
    }

    if (-not (Test-Path -LiteralPath $AiHilPath) -and -not (Get-Command $AiHilPath -ErrorAction SilentlyContinue)) {
        throw "ai-hil executable not found: $AiHilPath"
    }

    Write-TiStep "Running: $cmdLine"
    & $AiHilPath @argsList
    if ($LASTEXITCODE -ne 0) {
        throw "ai-hil reset failed with exit code $LASTEXITCODE"
    }
}

function Wait-TiDfuDevice {
    param(
        [Parameter(Mandatory = $true)][string]$DfuUtilPath,
        [Parameter(Mandatory = $true)][string]$Vid,
        [Parameter(Mandatory = $true)][string]$ProductId,
        [Parameter(Mandatory = $false)][int]$TimeoutSeconds = 20,
        [Parameter(Mandatory = $false)][int]$PollIntervalMs = 500,
        [switch]$DryRun
    )
    $vidNorm = ($Vid -replace '^0x', '').ToLowerInvariant()
    $pidNorm = ($ProductId -replace '^0x', '').ToLowerInvariant()
    $targetId = "${vidNorm}:${pidNorm}"

    if ($DryRun) {
        Write-TiStep ("[DRY-RUN] Poll '{0}' until USB DFU device {1} enumerates (timeout: {2}s)" -f (Format-TiCommand -Executable $DfuUtilPath -Arguments @('-l')), $targetId, $TimeoutSeconds)
        return
    }

    Write-TiStep "Waiting up to ${TimeoutSeconds}s for USB DFU device $targetId..."
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    $pattern = [regex]::Escape($targetId)

    while ((Get-Date) -lt $deadline) {
        $output = (& $DfuUtilPath -l 2>&1 | Out-String)
        if ($output -match $pattern) {
            Write-TiStep "Detected USB DFU device $targetId."
            return
        }
        Start-Sleep -Milliseconds $PollIntervalMs
    }

    throw "Timed out after ${TimeoutSeconds}s waiting for USB DFU device $targetId via '$DfuUtilPath -l'. Verify board boot mode and WinUSB driver (Zadig)."
}

function Invoke-TiDfuDownload {
    param(
        [Parameter(Mandatory = $true)][string]$DfuUtilPath,
        [Parameter(Mandatory = $true)][string]$Vid,
        [Parameter(Mandatory = $true)][string]$ProductId,
        [Parameter(Mandatory = $true)][string]$Alt,
        [Parameter(Mandatory = $true)][string]$FilePath,
        [switch]$Reset,
        [switch]$DryRun
    )
    $vidNorm = ($Vid -replace '^0x', '').ToLowerInvariant()
    $pidNorm = ($ProductId -replace '^0x', '').ToLowerInvariant()
    $targetId = "${vidNorm}:${pidNorm}"

    $argsList = @('-d', $targetId)
    if ($Reset) {
        $argsList += '-R'
    }
    $argsList += @('-a', $Alt, '-D', $FilePath)

    $cmdLine = Format-TiCommand -Executable $DfuUtilPath -Arguments $argsList
    if ($DryRun) {
        if (-not (Test-Path -LiteralPath $FilePath)) {
            Write-TiStep "[DRY-RUN] [NOTE: binary not yet present] $cmdLine"
        } else {
            Write-TiStep "[DRY-RUN] $cmdLine"
        }
        return
    }

    if (-not (Test-Path -LiteralPath $FilePath)) {
        throw "DFU image file not found: $FilePath"
    }

    Write-TiStep "Running: $cmdLine"
    & $DfuUtilPath @argsList
    if ($LASTEXITCODE -ne 0) {
        throw "dfu-util download failed for alt='$Alt' file='$FilePath' (exit code $LASTEXITCODE)"
    }
}

function Send-TiUartCommand {
    param(
        [Parameter(Mandatory = $true)][string]$Port,
        [Parameter(Mandatory = $false)][int]$BaudRate = 115200,
        [Parameter(Mandatory = $true)][string]$Command,
        [Parameter(Mandatory = $false)][string]$PromptRegex = '=>',
        [Parameter(Mandatory = $false)][int]$TimeoutSeconds = 15,
        [switch]$DryRun
    )
    if ($DryRun) {
        Write-TiStep "[DRY-RUN] UART $Port @ $BaudRate baud: wait for prompt regex '$PromptRegex', send '$Command'"
        return
    }

    Write-TiStep "Opening $Port @ $BaudRate baud to send '$Command'..."
    $serial = New-Object System.IO.Ports.SerialPort $Port, $BaudRate, ([System.IO.Ports.Parity]::None), 8, ([System.IO.Ports.StopBits]::One)
    $serial.ReadTimeout = 500
    $serial.WriteTimeout = 2000
    $serial.NewLine = "`r`n"

    try {
        $serial.Open()
        $buffer = ''
        $deadline = (Get-Date).AddSeconds($TimeoutSeconds)

        if (-not [string]::IsNullOrEmpty($PromptRegex)) {
            Write-TiStep "Waiting up to ${TimeoutSeconds}s for prompt matching '$PromptRegex' on $Port..."
            # Send a CR/LF nudge after a brief wait in case U-Boot is already idle at prompt.
            $nudged = $false
            $start = Get-Date

            while ((Get-Date) -lt $deadline) {
                $chunk = $serial.ReadExisting()
                if ($chunk) {
                    $buffer += $chunk
                    if ($buffer -match $PromptRegex) {
                        break
                    }
                }
                if (-not $nudged -and ((Get-Date) - $start).TotalSeconds -ge 1.5) {
                    $serial.Write("`r")
                    $nudged = $true
                }
                Start-Sleep -Milliseconds 100
            }

            if ($buffer -notmatch $PromptRegex) {
                throw "Timed out after ${TimeoutSeconds}s waiting for prompt '$PromptRegex' on $Port."
            }
        }

        $serial.Write("$Command`r")
        Start-Sleep -Milliseconds 300
        $echo = $serial.ReadExisting()
        if ($echo) {
            Write-TiStep ("UART response: " + ($echo.Trim() -replace '[\r\n]+', ' | '))
        }
    }
    finally {
        if ($serial.IsOpen) {
            $serial.Close()
        }
        $serial.Dispose()
    }
}

function Wait-TiFastbootDevice {
    param(
        [Parameter(Mandatory = $true)][string]$FastbootPath,
        [Parameter(Mandatory = $false)][int]$TimeoutSeconds = 20,
        [Parameter(Mandatory = $false)][int]$PollIntervalMs = 500,
        [switch]$DryRun
    )
    if ($DryRun) {
        Write-TiStep ("[DRY-RUN] Poll '{0}' until a Fastboot device appears (timeout: {1}s)" -f (Format-TiCommand -Executable $FastbootPath -Arguments @('devices')), $TimeoutSeconds)
        return
    }

    Write-TiStep "Waiting up to ${TimeoutSeconds}s for Fastboot device..."
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)

    while ((Get-Date) -lt $deadline) {
        $lines = & $FastbootPath devices 2>&1
        foreach ($line in $lines) {
            $trimmed = $line.ToString().Trim()
            if ($trimmed -and ($trimmed -match '\bfastboot\b')) {
                Write-TiStep "Detected Fastboot device: $trimmed"
                return
            }
        }
        Start-Sleep -Milliseconds $PollIntervalMs
    }

    throw "Timed out after ${TimeoutSeconds}s waiting for a Fastboot device via '$FastbootPath devices'."
}

function Invoke-TiFastbootFlash {
    param(
        [Parameter(Mandatory = $true)][string]$FastbootPath,
        [Parameter(Mandatory = $true)][string]$Partition,
        [Parameter(Mandatory = $true)][string]$FilePath,
        [Parameter(Mandatory = $false)][string]$Offset,
        [switch]$DryRun
    )
    $argsList = @('flash', $Partition, $FilePath)
    $cmdLine = Format-TiCommand -Executable $FastbootPath -Arguments $argsList
    $offsetNote = if ($Offset) { " (offset $Offset)" } else { '' }

    if ($DryRun) {
        if (-not (Test-Path -LiteralPath $FilePath)) {
            Write-TiStep "[DRY-RUN] [NOTE: binary not yet present]$offsetNote $cmdLine"
        } else {
            Write-TiStep "[DRY-RUN]$offsetNote $cmdLine"
        }
        return
    }

    if (-not (Test-Path -LiteralPath $FilePath)) {
        throw "Fastboot image file not found: $FilePath"
    }

    Write-TiStep "Running${offsetNote}: $cmdLine"
    & $FastbootPath @argsList
    if ($LASTEXITCODE -ne 0) {
        throw "fastboot flash failed for partition='$Partition' file='$FilePath' (exit code $LASTEXITCODE)"
    }
}
