<#
.SYNOPSIS
    Install or download Windows USB tools (fastboot.exe, dfu-util.exe, zadig.exe)
    into texas-instruments\tools\ for TI USB DFU eMMC flashing.

.EXAMPLE
    .\texas-instruments\scripts\setup_windows_tools.ps1
    .\texas-instruments\scripts\setup_windows_tools.ps1 -Only dfu-util
    .\texas-instruments\scripts\setup_windows_tools.ps1 -SkipWinget -Force
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $false)]
    [ValidateSet('all', 'fastboot', 'dfu-util', 'zadig')]
    [string]$Only = 'all',

    [Parameter(Mandatory = $false)]
    [switch]$SkipWinget,

    [Parameter(Mandatory = $false)]
    [switch]$Force
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

. (Join-Path $PSScriptRoot 'common.ps1')

$frameworkRoot = Get-TiFrameworkRoot
$toolsRoot = Join-Path $frameworkRoot 'tools'
$tmpRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("ti-dfu-tools-" + [System.Guid]::NewGuid().ToString('N'))

New-Item -ItemType Directory -Path $toolsRoot -Force | Out-Null
New-Item -ItemType Directory -Path $tmpRoot -Force | Out-Null

function Install-Fastboot {
    $existing = Resolve-TiToolPath -ToolName 'fastboot.exe'
    if ($existing -and -not $Force) {
        Write-TiStep "fastboot.exe already available at: $existing"
        return
    }

    $winget = Get-Command winget -ErrorAction SilentlyContinue
    if (-not $SkipWinget -and $winget) {
        Write-TiStep "Installing Google.PlatformTools via winget..."
        & $winget.Source install --id Google.PlatformTools --exact --accept-package-agreements --accept-source-agreements
        if ($LASTEXITCODE -eq 0) {
            Write-TiStep "Google.PlatformTools installed via winget (restart shell if PATH is not yet updated)."
            return
        }
        Write-Warning "winget install returned exit code $LASTEXITCODE; falling back to direct zip download."
    }

    $zipUrl = 'https://dl.google.com/android/repository/platform-tools-latest-windows.zip'
    $zipPath = Join-Path $tmpRoot 'platform-tools-latest-windows.zip'
    $destDir = Join-Path $toolsRoot 'platform-tools'

    Write-TiStep "Downloading platform-tools from $zipUrl..."
    Invoke-WebRequest -Uri $zipUrl -OutFile $zipPath -UseBasicParsing

    if (Test-Path -LiteralPath $destDir) {
        Remove-Item -LiteralPath $destDir -Recurse -Force
    }
    Expand-Archive -LiteralPath $zipPath -DestinationPath $toolsRoot -Force
    Write-TiStep "Extracted fastboot.exe to: $(Join-Path $destDir 'fastboot.exe')"
}

function Install-DfuUtil {
    $destDir = Join-Path $toolsRoot 'dfu-util'
    $destExe = Join-Path $destDir 'dfu-util.exe'
    if ((Test-Path -LiteralPath $destExe) -and -not $Force) {
        Write-TiStep "dfu-util.exe already available at: $destExe"
        return
    }

    $tar = Get-Command tar.exe -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Path $destDir -Force | Out-Null

    if ($tar) {
        $archiveUrl = 'https://dfu-util.sourceforge.net/releases/dfu-util-0.11-binaries.tar.xz'
        $archivePath = Join-Path $tmpRoot 'dfu-util-0.11-binaries.tar.xz'
        $extractDir = Join-Path $tmpRoot 'dfu-extract'

        Write-TiStep "Downloading dfu-util 0.11 from $archiveUrl..."
        Invoke-WebRequest -Uri $archiveUrl -OutFile $archivePath -UseBasicParsing
        New-Item -ItemType Directory -Path $extractDir -Force | Out-Null

        & $tar.Source -xf $archivePath -C $extractDir
        if ($LASTEXITCODE -ne 0) {
            throw "Failed to extract $archivePath with tar.exe (exit code $LASTEXITCODE)."
        }

        $win64Dir = Get-ChildItem -LiteralPath $extractDir -Directory -Recurse | Where-Object { $_.Name -eq 'win64' } | Select-Object -First 1
        if (-not $win64Dir) {
            throw "Could not find 'win64' directory inside extracted dfu-util archive."
        }
        Copy-Item -Path (Join-Path $win64Dir.FullName '*') -Destination $destDir -Recurse -Force
        Write-TiStep "Installed dfu-util 0.11 (win64) to: $destExe"
        return
    }

    # Legacy fallback for older Windows builds without tar.exe
    $zipUrl = 'https://dfu-util.sourceforge.net/releases/dfu-util-0.9-win64.zip'
    $zipPath = Join-Path $tmpRoot 'dfu-util-0.9-win64.zip'
    $extractDir = Join-Path $tmpRoot 'dfu-extract'

    Write-TiStep "tar.exe not found; downloading dfu-util 0.9 zip from $zipUrl..."
    Invoke-WebRequest -Uri $zipUrl -OutFile $zipPath -UseBasicParsing
    Expand-Archive -LiteralPath $zipPath -DestinationPath $extractDir -Force
    $exe = Get-ChildItem -LiteralPath $extractDir -Filter 'dfu-util.exe' -Recurse -File | Select-Object -First 1
    if (-not $exe) {
        throw "Could not locate dfu-util.exe inside $zipPath."
    }
    Copy-Item -Path (Join-Path $exe.Directory.FullName '*') -Destination $destDir -Recurse -Force
    Write-TiStep "Installed dfu-util 0.9 (win64) to: $destExe"
}

function Install-Zadig {
    $destDir = Join-Path $toolsRoot 'zadig'
    $existing = Get-ChildItem -LiteralPath $destDir -Filter 'zadig*.exe' -File -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($existing -and -not $Force) {
        Write-TiStep "Zadig already available at: $($existing.FullName)"
        return
    }

    New-Item -ItemType Directory -Path $destDir -Force | Out-Null
    $apiUrl = 'https://api.github.com/repos/pbatard/libwdi/releases/latest'
    $headers = @{ 'User-Agent' = 'ai-hil-harness-setup' }
    $downloadUrl = $null
    $fileName = 'zadig.exe'

    try {
        Write-TiStep "Querying latest Zadig release from $apiUrl..."
        $release = Invoke-RestMethod -Uri $apiUrl -Headers $headers -UseBasicParsing
        $asset = $release.assets | Where-Object { $_.name -match '^zadig-.*\.exe$' } | Select-Object -First 1
        if ($asset) {
            $downloadUrl = [string]$asset.browser_download_url
            $fileName = [string]$asset.name
        }
    }
    catch {
        Write-Warning "Could not query GitHub releases API ($($_.Exception.Message)); falling back to known URL."
    }

    if (-not $downloadUrl) {
        $downloadUrl = 'https://github.com/pbatard/libwdi/releases/download/v1.5.1/zadig-2.9.exe'
        $fileName = 'zadig-2.9.exe'
    }

    $outPath = Join-Path $destDir $fileName
    Write-TiStep "Downloading $fileName from $downloadUrl..."
    Invoke-WebRequest -Uri $downloadUrl -OutFile $outPath -UseBasicParsing
    Write-TiStep "Saved Zadig to: $outPath"
    Write-TiStep "Run Zadig as Administrator with board in USB DFU mode and bind WinUSB to VID 0451 / PID 6165."
}

try {
    if ($Only -eq 'all' -or $Only -eq 'fastboot') { Install-Fastboot }
    if ($Only -eq 'all' -or $Only -eq 'dfu-util') { Install-DfuUtil }
    if ($Only -eq 'all' -or $Only -eq 'zadig')    { Install-Zadig }
    Write-TiStep "Tool setup complete."
}
finally {
    if (Test-Path -LiteralPath $tmpRoot) {
        Remove-Item -LiteralPath $tmpRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}
