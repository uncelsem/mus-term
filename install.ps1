# mus-term installer for Windows (PowerShell)
# Usage: irm https://raw.githubusercontent.com/uncelsem/mus-term/main/install.ps1 | iex

$ErrorActionPreference = "Stop"
# Without the progress bar Invoke-WebRequest downloads many times faster.
$ProgressPreference = "SilentlyContinue"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$Owner = "uncelsem"
$Repo = "mus-term"
# The folder keeps its old name so updates replace the existing install.
$BinDir = Join-Path $env:LOCALAPPDATA "music-cli"
$ExePath = Join-Path $BinDir "music.exe"
# 32-bit Windows gets its own build; the installed file is music.exe either way.
$Asset = if ([Environment]::Is64BitOperatingSystem) { "music.exe" } else { "music-x86.exe" }
# Pinned to build 55: newer unsigned builds are stopped by Smart App Control.
# Set MUS_TERM_VERSION (e.g. "latest" or "v0.4.0-build.60") to choose another.
$Version = if ($env:MUS_TERM_VERSION) { $env:MUS_TERM_VERSION } else { "v0.4.0-build.55" }
$DownloadUrl = if ($Version -eq "latest") {
    "https://github.com/$Owner/$Repo/releases/latest/download/$Asset"
} else {
    "https://github.com/$Owner/$Repo/releases/download/$Version/$Asset"
}

Write-Host "Installing mus-term..." -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $BinDir | Out-Null

Write-Host "Downloading $Asset ($Version) from GitHub Releases..." -ForegroundColor DarkGray
$TmpPath = "$ExePath.tmp"
Invoke-WebRequest -Uri $DownloadUrl -OutFile $TmpPath -UseBasicParsing
# Replacing the file fails while the old player is running.
Get-Process -Name "music" -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -eq $ExePath } |
    Stop-Process -Force -ErrorAction SilentlyContinue
Move-Item -Force -Path $TmpPath -Destination $ExePath
Unblock-File -Path $ExePath -ErrorAction SilentlyContinue

$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ([string]::IsNullOrWhiteSpace($UserPath)) {
    [Environment]::SetEnvironmentVariable("Path", $BinDir, "User")
} elseif ($UserPath -notlike "*$BinDir*") {
    [Environment]::SetEnvironmentVariable("Path", "$UserPath;$BinDir", "User")
}

if ($env:Path -notlike "*$BinDir*") {
    $env:Path = "$env:Path;$BinDir"
}

Write-Host ""
Write-Host "Done! mus-term installed to: $ExePath" -ForegroundColor Green
Write-Host "Open a new terminal (or run right now) and type: music" -ForegroundColor White
