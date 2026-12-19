# Izel Programming Language one-line installer for Windows (x86_64)
# Usage:
#   irm https://raw.githubusercontent.com/VoxDroid/izel/main/install.ps1 | iex
#   .\install.ps1 -Version v0.30.0

param(
    [string]$Version = "",
    [string]$InstallDir = "$env:USERPROFILE\.izel",
    [switch]$DryRun
)

$ErrorActionPreference = "Stop"
$Repo = if ($env:IZEL_REPO) { $env:IZEL_REPO } else { "VoxDroid/izel" }
$Target = "windows_x86_64"
$ArchiveName = "izel-$Target.zip"

if (-not $Version) {
    if ($DryRun) {
        $Version = "latest"
    } else {
        $ApiUrl = "https://api.github.com/repos/$Repo/releases/latest"
        $Release = Invoke-RestMethod -Uri $ApiUrl -Headers @{ Accept = "application/vnd.github+json" }
        $Version = $Release.tag_name
        if (-not $Version) {
            throw "Could not resolve latest release tag from $ApiUrl"
        }
    }
}

$DownloadUrl = if ($Version -eq "latest") {
    "https://github.com/$Repo/releases/latest/download/$ArchiveName"
} else {
    "https://github.com/$Repo/releases/download/$Version/$ArchiveName"
}

Write-Host "== Izel Installer (Windows) =="
Write-Host "  Repository : $Repo"
Write-Host "  Version    : $Version"
Write-Host "  Archive    : $DownloadUrl"
Write-Host "  Install to : $InstallDir\bin"

if ($DryRun) {
    Write-Host "[dry-run] Skipping download and extraction."
    exit 0
}

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("izel-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $TmpDir -Force | Out-Null

try {
    $ZipPath = Join-Path $TmpDir $ArchiveName
    Write-Host "Downloading $ArchiveName..."
    Invoke-WebRequest -Uri $DownloadUrl -OutFile $ZipPath -UseBasicParsing

    $ExtractDir = Join-Path $TmpDir "extracted"
    Expand-Archive -Path $ZipPath -DestinationPath $ExtractDir -Force

    $BinDir = Join-Path $InstallDir "bin"
    New-Item -ItemType Directory -Path $BinDir -Force | Out-Null

    $StageDir = Join-Path $ExtractDir "izel-$Target"
    if (-not (Test-Path $StageDir)) {
        $StageDir = $ExtractDir
    }

    foreach ($Exe in @("izelc.exe", "izel.exe")) {
        $Src1 = Join-Path (Join-Path $StageDir "bin") $Exe
        $Src2 = Join-Path $StageDir $Exe
        if (Test-Path $Src1) {
            Copy-Item $Src1 (Join-Path $BinDir $Exe) -Force
        } elseif (Test-Path $Src2) {
            Copy-Item $Src2 (Join-Path $BinDir $Exe) -Force
        }
    }

    $StdSrc = Join-Path $StageDir "std"
    if (Test-Path $StdSrc) {
        $StdDst = Join-Path $InstallDir "std"
        if (Test-Path $StdDst) { Remove-Item $StdDst -Recurse -Force }
        Copy-Item $StdSrc $StdDst -Recurse -Force
    }

    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if (-not $UserPath) { $UserPath = "" }
    $PathEntries = $UserPath.Split(";") | Where-Object { $_ -ne "" }
    if ($PathEntries -notcontains $BinDir) {
        $NewPath = if ($UserPath) { "$UserPath;$BinDir" } else { $BinDir }
        [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
        Write-Host "Added $BinDir to your User PATH. Restart your terminal to use izelc / izel."
    }

    Write-Host ""
    Write-Host "Installed Izel $Version to $BinDir"
    Write-Host "Verify with: izelc --version; izel --version"
} finally {
    Remove-Item $TmpDir -Recurse -Force -ErrorAction SilentlyContinue
}
