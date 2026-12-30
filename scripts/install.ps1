param(
    [string]$Version = $(if ($env:SOUNDRUST_VERSION) { $env:SOUNDRUST_VERSION } else { "latest" }),
    [string]$InstallDir = $(if ($env:SOUNDRUST_INSTALL_DIR) { $env:SOUNDRUST_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "Programs\Soundrust" }),
    [switch]$DesktopShortcut,
    [switch]$Uninstall
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$Repo = "gitwelk/soundrust"
$AppName = "Soundrust"
$ExeName = "soundrust.exe"

try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12 -bor [Net.SecurityProtocolType]::SecurityProtocol
} catch {
}

$UseColor = $false
if (-not $env:NO_COLOR -and $Host.Name -notmatch "ServerRemoteHost") {
    if ($PSVersionTable.PSVersion.Major -ge 6 -or $env:WT_SESSION -or $env:TERM -or $env:ConEmuANSI -eq "ON") {
        $UseColor = $true
    }
}

$ESC = [char]27
function Style($Code, $Text) {
    if ($UseColor) { return "$ESC[${Code}m$Text$ESC[0m" }
    return $Text
}

function Show-Banner {
    Write-Host ""
    $bars = "$(Style '38;5;244' '_')$(Style '38;5;215' '=')$(Style '38;5;208' '#')$(Style '38;5;208' '|')$(Style '38;5;208' '#')$(Style '38;5;215' '=')$(Style '38;5;244' '_')"
    Write-Host "  $bars   $(Style '1' $AppName)"
    Write-Host "  $(Style '38;5;244' '---------')   $(Style '2' 'Lightweight SoundCloud desktop client')"
    Write-Host ""
}

function Write-Step($Msg) {
    Write-Host "  $(Style '38;5;208' '>') $Msg"
}

function Write-Info($Msg) {
    Write-Host "    $(Style '38;5;244' '-') $(Style '2' $Msg)"
}

function Write-Ok($Msg) {
    Write-Host "  $(Style '38;5;114' 'OK') $Msg"
}

function Write-Warn($Msg) {
    Write-Host "  $(Style '38;5;221' '!') $(Style '38;5;221' $Msg)"
}

function Fail($Msg) {
    Write-Host ""
    Write-Host "  $(Style '38;5;203' 'X Error:') $Msg" -ForegroundColor Red
    Write-Host ""
    exit 1
}

function Get-StartMenuShortcutPath {
    $programs = [Environment]::GetFolderPath("Programs")
    return Join-Path $programs "$AppName.lnk"
}

function Get-DesktopShortcutPath {
    $desktop = [Environment]::GetFolderPath("Desktop")
    return Join-Path $desktop "$AppName.lnk"
}

function Remove-FromUserPath($Dir) {
    $current = [Environment]::GetEnvironmentVariable("Path", "User")
    if (-not $current) { return }
    $normalized = $Dir.TrimEnd('\')
    $parts = $current.Split(';') | Where-Object { $_ -and ($_.TrimEnd('\') -ine $normalized) }
    $updated = ($parts -join ';')
    if ($updated -ne $current) {
        [Environment]::SetEnvironmentVariable("Path", $updated, "User")
    }
}

function Add-ToUserPath($Dir) {
    $current = [Environment]::GetEnvironmentVariable("Path", "User")
    if (-not $current) { $current = "" }
    $normalized = $Dir.TrimEnd('\')
    $exists = $false
    foreach ($entry in ($current.Split(';') | Where-Object { $_ })) {
        if ($entry.TrimEnd('\') -ieq $normalized) {
            $exists = $true
            break
        }
    }
    if (-not $exists) {
        $newPath = if ($current) { "$($current.TrimEnd(';'));$normalized" } else { $normalized }
        [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
    }
    if (($env:Path.Split(';') | Where-Object { $_.TrimEnd('\') -ieq $normalized }).Count -eq 0) {
        $env:Path = "$($env:Path.TrimEnd(';'));$normalized"
    }
}

function New-AppShortcut($ShortcutPath, $TargetPath, $IconPath) {
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($ShortcutPath)
    $shortcut.TargetPath = $TargetPath
    $shortcut.WorkingDirectory = Split-Path -Parent $TargetPath
    if (Test-Path $IconPath) {
        $shortcut.IconLocation = "$IconPath,0"
    }
    $shortcut.Description = "Lightweight SoundCloud desktop client"
    $shortcut.Save()
}

function Uninstall-App {
    Write-Step "Uninstalling $AppName"
    $removed = $false

    $running = Get-Process -Name "soundrust" -ErrorAction SilentlyContinue
    if ($running) {
        Fail "Soundrust is currently running. Please close it and run uninstall again."
    }

    foreach ($lnk in @((Get-StartMenuShortcutPath), (Get-DesktopShortcutPath))) {
        if (Test-Path $lnk) {
            Remove-Item -Force $lnk
            Write-Info "Removed shortcut: $lnk"
            $removed = $true
        }
    }

    if (Test-Path $InstallDir) {
        Remove-Item -Recurse -Force $InstallDir
        Write-Info "Removed directory: $InstallDir"
        $removed = $true
    }

    Remove-FromUserPath $InstallDir

    if ($removed) {
        Write-Ok "$AppName has been uninstalled"
        Write-Info "Config preserved in $env:APPDATA\soundrust\config.json"
    } else {
        Write-Warn "No installation of $AppName was found at $InstallDir"
    }
    Write-Host ""
}

function Resolve-ReleaseTag($Requested) {
    if ($Requested -ne "latest") {
        if ($Requested.StartsWith("v")) { return $Requested }
        return "v$Requested"
    }
    $apiUrl = "https://api.github.com/repos/$Repo/releases/latest"
    $headers = @{ "User-Agent" = "soundrust-installer" }
    $release = Invoke-RestMethod -Uri $apiUrl -Headers $headers -UseBasicParsing
    if (-not $release.tag_name) {
        Fail "Could not determine latest release tag. Set -Version v0.1.0 explicitly."
    }
    return [string]$release.tag_name
}

function Test-Checksum($FilePath, $SumsPath) {
    $fileName = Split-Path -Leaf $FilePath
    $expected = $null
    foreach ($line in (Get-Content -Path $SumsPath)) {
        if ($line -match '^\s*([0-9a-fA-F]{64})\s+\*?(.+?)\s*$') {
            if ($Matches[2] -eq $fileName) {
                $expected = $Matches[1].ToLowerInvariant()
                break
            }
        }
    }
    if (-not $expected) {
        Fail "Checksum entry for '$fileName' was not found in SHA256SUMS.txt."
    }

    $actual = (Get-FileHash -Path $FilePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $expected) {
        Write-Host ""
        Write-Host "  $(Style '38;5;203' 'X SHA-256 verification failed for') $fileName" -ForegroundColor Red
        Write-Host "    expected: $expected"
        Write-Host "    actual:   $actual"
        Fail "Aborting installation because file integrity could not be verified."
    }

    $short = "$($actual.Substring(0, 12))...$($actual.Substring($actual.Length - 8))"
    Write-Ok "SHA-256 verified $(Style '2' "($short)")"
}

Show-Banner

if ($Uninstall) {
    Uninstall-App
    exit 0
}

$arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
if ($arch -ne "AMD64") {
    Fail "Unsupported CPU architecture: $arch. Prebuilt Windows binaries currently target x86_64."
}

Write-Step "Detecting environment"
Write-Info "Platform: Windows ($arch)"
Write-Info "Target:   $InstallDir"

Write-Step "Resolving release version"
$tag = Resolve-ReleaseTag $Version
Write-Info "Release: $tag"

$asset = "soundrust-$tag-x86_64-windows.zip"
$baseUrl = "https://github.com/$Repo/releases/download/$tag"
$tmpDir = Join-Path ([IO.Path]::GetTempPath()) ("soundrust-install-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null

try {
    $zipPath = Join-Path $tmpDir $asset
    $sumsPath = Join-Path $tmpDir "SHA256SUMS.txt"
    $extractDir = Join-Path $tmpDir "extract"

    Write-Step "Downloading $asset"
    $prevProgress = $ProgressPreference
    try {
        $ProgressPreference = "SilentlyContinue"
        Invoke-WebRequest -Uri "$baseUrl/$asset" -OutFile $zipPath -UseBasicParsing
        Invoke-WebRequest -Uri "$baseUrl/SHA256SUMS.txt" -OutFile $sumsPath -UseBasicParsing
    } finally {
        $ProgressPreference = $prevProgress
    }

    Write-Step "Verifying SHA-256 checksum"
    Test-Checksum $zipPath $sumsPath

    Write-Step "Installing $AppName $tag"
    $running = Get-Process -Name "soundrust" -ErrorAction SilentlyContinue
    if ($running) {
        Fail "Soundrust is currently running. Please close it and re-run the installer."
    }

    Expand-Archive -Path $zipPath -DestinationPath $extractDir -Force
    $srcDir = Join-Path $extractDir "soundrust-$tag-x86_64-windows"
    if (-not (Test-Path (Join-Path $srcDir $ExeName))) {
        Fail "Archive layout is unexpected (missing $ExeName)."
    }

    if (Test-Path $InstallDir) {
        Remove-Item -Recurse -Force $InstallDir
    }
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    Copy-Item -Path (Join-Path $srcDir "*") -Destination $InstallDir -Recurse -Force

    Add-ToUserPath $InstallDir

    $exePath = Join-Path $InstallDir $ExeName
    $icoPath = Join-Path $InstallDir "soundrust.ico"
    $startLnk = Get-StartMenuShortcutPath
    New-AppShortcut -ShortcutPath $startLnk -TargetPath $exePath -IconPath $icoPath
    if ($DesktopShortcut) {
        New-AppShortcut -ShortcutPath (Get-DesktopShortcutPath) -TargetPath $exePath -IconPath $icoPath
    }

    Write-Host ""
    Write-Host "  $(Style '38;5;244' '+----------------------------------------------------')"
    Write-Host "  $(Style '38;5;244' '|')  $(Style '1;38;5;114' "OK  $AppName $tag installed successfully")"
    Write-Host "  $(Style '38;5;244' '+----------------------------------------------------')"
    Write-Host "  $(Style '38;5;244' '|')  $(Style '2' 'Binary')   $(Style '38;5;117' $exePath)"
    Write-Host "  $(Style '38;5;244' '|')  $(Style '2' 'Shortcut') $(Style '2' $startLnk)"
    Write-Host "  $(Style '38;5;244' '|')  $(Style '2' 'Config')   $(Style '2' "$env:APPDATA\soundrust\config.json")"
    Write-Host "  $(Style '38;5;244' '|')  $(Style '2' 'Launch')   $(Style '1' 'soundrust')"
    Write-Host "  $(Style '38;5;244' '+----------------------------------------------------')"

    if (-not (Get-Command mpv -ErrorAction SilentlyContinue)) {
        Write-Host ""
        Write-Warn "mpv was not found on PATH (required for audio playback)."
        Write-Info "Install it with: winget install shinchiro.mpv"
    }
    Write-Host ""
} finally {
    if (Test-Path $tmpDir) {
        Remove-Item -Recurse -Force $tmpDir -ErrorAction SilentlyContinue
    }
}
