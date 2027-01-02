# Izel Programming Language one-line installer for Windows (x86_64)
# Usage:
#   irm https://raw.githubusercontent.com/VoxDroid/izel/main/install.ps1 | iex
#   .\install.ps1 -Version v1.0.0

param(
    [string]$Version = "",
    [string]$InstallDir = "$env:USERPROFILE\.izel",
    [switch]$DryRun,
    [switch]$Uninstall
)

$ErrorActionPreference = "Stop"
if ([string]::IsNullOrWhiteSpace($InstallDir)) {
    throw "InstallDir cannot be empty or whitespace."
}
if ($Version -and $Version -notmatch '^(latest|[vV]?[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?)$') {
    throw "Invalid -Version value: '$Version'. Expected e.g. v1.0.0 or latest."
}
if ($Version -and $Version -ne "latest") {
    $Version = "v" + ($Version -replace '^[vV]', '')
}
$Repo = if ($env:IZEL_REPO) { $env:IZEL_REPO } else { "VoxDroid/izel" }
$RepoParts = $Repo -split '/'
if ($Repo -notmatch '^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$' -or $RepoParts[0] -in @('.', '..') -or $RepoParts[1] -in @('.', '..')) {
    throw "Invalid IZEL_REPO value: '$Repo'. Expected owner/repo."
}
$Target = "windows-x86_64"
$ArchiveName = "izel-$Target.zip"

if ($Uninstall) {
    $resolved = [System.IO.Path]::GetFullPath($InstallDir)
    $userProfile = [System.IO.Path]::GetFullPath($env:USERPROFILE)
    if ($resolved -eq $userProfile -or $resolved.Length -le 3) {
        throw "Refusing to uninstall unsafe directory '$resolved'."
    }
    if ($DryRun) {
        Write-Host "[dry-run] Would remove $resolved"
        exit 0
    }
    if (Test-Path $resolved) {
        Remove-Item -Recurse -Force $resolved
        Write-Host "Removed Izel installation at $resolved"
    } else {
        Write-Host "Izel installation directory not found at $resolved"
    }
    exit 0
}

function Invoke-WithRetry {
    param(
        [Parameter(Mandatory=$true)][scriptblock]$Action,
        [int]$MaxAttempts = 3,
        [int]$DelaySeconds = 2
    )
    for ($attempt = 1; $attempt -le $MaxAttempts; $attempt++) {
        try {
            return (& $Action)
        } catch {
            if ($attempt -ge $MaxAttempts) { throw }
            Write-Warning "Network request attempt $attempt failed; retrying in $($DelaySeconds * $attempt)s..."
            Start-Sleep -Seconds ($DelaySeconds * $attempt)
        }
    }
}

if (-not $Version -or $Version -eq "latest") {
    if ($DryRun) {
        $Version = "latest"
    } else {
        $ApiUrl = "https://api.github.com/repos/$Repo/releases/latest"
        $Release = Invoke-WithRetry { Invoke-RestMethod -Uri $ApiUrl -Headers @{ Accept = "application/vnd.github+json" } }
        $Version = $Release.tag_name
        if (-not $Version -or $Version -notmatch '^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$') {
            throw "Could not resolve valid release tag from $ApiUrl"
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
    Invoke-WithRetry { Invoke-WebRequest -Uri $DownloadUrl -OutFile $ZipPath -UseBasicParsing }

    if ($env:IZEL_ALLOW_UNVERIFIED -eq "1") {
        Write-Warning "Skipping SHA-256 verification because IZEL_ALLOW_UNVERIFIED=1"
    } else {
        $SumsUrl = if ($Version -eq "latest") {
            "https://github.com/$Repo/releases/latest/download/SHA256SUMS.txt"
        } else {
            "https://github.com/$Repo/releases/download/$Version/SHA256SUMS.txt"
        }
        $SumsPath = Join-Path $TmpDir "SHA256SUMS.txt"
        Invoke-WithRetry { Invoke-WebRequest -Uri $SumsUrl -OutFile $SumsPath -UseBasicParsing }
        $ArchiveLinePattern = "^\S+[ \t]+\*?(?:\./)?$([regex]::Escape($ArchiveName))$"
        $MatchingLines = @(Get-Content $SumsPath | ForEach-Object { $_.Trim() } | Where-Object { $_ -match $ArchiveLinePattern })
        if ($MatchingLines.Count -eq 0) {
            throw "No SHA-256 checksum entry found for $ArchiveName in SHA256SUMS.txt"
        }
        if ($MatchingLines.Count -gt 1) {
            throw "Duplicate SHA-256 checksum entries found for $ArchiveName in SHA256SUMS.txt"
        }
        $Expected = ($MatchingLines[0] -split "[ \t]+")[0].ToLowerInvariant()
        if ($Expected -notmatch '^[0-9a-f]{64}$') {
            throw "Invalid SHA-256 digest format for $ArchiveName in SHA256SUMS.txt"
        }
        $Actual = (Get-FileHash -Path $ZipPath -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($Actual -ne $Expected) {
            throw "SHA-256 mismatch for ${ArchiveName}: expected $Expected, got $Actual"
        }
        Write-Host ("  SHA-256    : verified ({0}...)" -f $Expected.Substring(0, 16))
    }

    $ExtractDir = Join-Path $TmpDir "extracted"
    Expand-Archive -Path $ZipPath -DestinationPath $ExtractDir -Force

    $BinDir = Join-Path $InstallDir "bin"
    New-Item -ItemType Directory -Path $BinDir -Force | Out-Null

    $StageDir = Join-Path $ExtractDir "izel-$Target"
    if (-not (Test-Path $StageDir)) {
        $StageDir = $ExtractDir
    }

    $StdSrc = Join-Path $StageDir "std"
    $StdDst = Join-Path $InstallDir "std"
    $StdNew = Join-Path $InstallDir "std.new"
    $StdOld = Join-Path $InstallDir "std.old"
    if (Test-Path $StdSrc) {
        if (Test-Path $StdNew) { Remove-Item $StdNew -Recurse -Force }
        if (Test-Path $StdOld) { Remove-Item $StdOld -Recurse -Force }
        try {
            Copy-Item $StdSrc $StdNew -Recurse -Force
        } catch {
            if (Test-Path $StdNew) { Remove-Item $StdNew -Recurse -Force }
            throw
        }
    }

    $InstalledBins = @()
    try {
        foreach ($Exe in @("izelc.exe", "izel.exe")) {
            $Src1 = Join-Path (Join-Path $StageDir "bin") $Exe
            $Src2 = Join-Path $StageDir $Exe
            $DstNew = Join-Path $BinDir ($Exe + ".new")
            if (Test-Path $Src1) {
                Copy-Item $Src1 $DstNew -Force
            } elseif (Test-Path $Src2) {
                Copy-Item $Src2 $DstNew -Force
            } else {
                throw "Expected binary '$Exe' not found in extracted archive ($StageDir)"
            }
        }
        $LibSrc = Join-Path $StageDir "lib"
        $LibDst = Join-Path $InstallDir "lib"
        $LibNew = Join-Path $InstallDir "lib.new"
        $LibOld = Join-Path $InstallDir "lib.old"
        if (Test-Path $LibSrc) {
            if (Test-Path $LibNew) { Remove-Item $LibNew -Recurse -Force }
            Copy-Item $LibSrc $LibNew -Recurse -Force
        }
        $BinsToSwap = @("izelc.exe", "izel.exe")
        $LldSrc = Join-Path (Join-Path $StageDir "bin") "lld-link.exe"
        if (Test-Path $LldSrc) {
            Copy-Item $LldSrc (Join-Path $BinDir "lld-link.exe.new") -Force
            $BinsToSwap += "lld-link.exe"
        }
        foreach ($Exe in $BinsToSwap) {
            $Dst = Join-Path $BinDir $Exe
            $DstOld = Join-Path $BinDir ($Exe + ".old")
            $DstNew = Join-Path $BinDir ($Exe + ".new")
            if (Test-Path $DstOld) { Remove-Item $DstOld -Force }
            if (Test-Path $Dst) { Copy-Item $Dst $DstOld -Force }
            Move-Item $DstNew $Dst -Force
            $InstalledBins += $Exe
        }
        if (Test-Path $StdNew) {
            if (Test-Path $StdOld) { Remove-Item $StdOld -Recurse -Force }
            if (Test-Path $StdDst) { Move-Item $StdDst $StdOld -Force }
            Move-Item $StdNew $StdDst -Force
        }
        if (Test-Path $LibNew) {
            if (Test-Path $LibOld) { Remove-Item $LibOld -Recurse -Force }
            if (Test-Path $LibDst) { Move-Item $LibDst $LibOld -Force }
            Move-Item $LibNew $LibDst -Force
        }
    } catch {
        function Restore-IzelBinaries {
            param([string]$TargetBinDir, [string[]]$SwappedBins)
            foreach ($Exe in @("izelc.exe", "izel.exe", "lld-link.exe")) {
                $Dst = Join-Path $TargetBinDir $Exe
                $DstOld = Join-Path $TargetBinDir ($Exe + ".old")
                $DstNew = Join-Path $TargetBinDir ($Exe + ".new")
                try {
                    if ($SwappedBins -contains $Exe) {
                        if (Test-Path $DstOld) {
                            Move-Item $DstOld $Dst -Force
                        } elseif (Test-Path $Dst) {
                            Remove-Item $Dst -Force
                        }
                    }
                } catch {
                    Write-Warning "Rollback failed for ${Exe}: $_"
                }
                try { if (Test-Path $DstNew) { Remove-Item $DstNew -Force } } catch { Write-Warning "Cleanup of staged ${Exe} failed: $_" }
            }
        }
        try { if ((-not (Test-Path $LibDst)) -and (Test-Path $LibOld)) { Move-Item $LibOld $LibDst -Force } } catch { Write-Warning "Rollback of lib directory failed: $_" }
        try { if (Test-Path $LibNew) { Remove-Item $LibNew -Recurse -Force } } catch { Write-Warning "Cleanup of staged lib directory failed: $_" }
        try { if ((-not (Test-Path $StdDst)) -and (Test-Path $StdOld)) { Move-Item $StdOld $StdDst -Force } } catch { Write-Warning "Rollback of std directory failed: $_" }
        try { if (Test-Path $StdNew) { Remove-Item $StdNew -Recurse -Force } } catch { Write-Warning "Cleanup of staged std directory failed: $_" }
        Restore-IzelBinaries -TargetBinDir $BinDir -SwappedBins $InstalledBins
        throw
    }
    try { if (Test-Path $LibOld) { Remove-Item $LibOld -Recurse -Force } } catch { Write-Warning "Cleanup of previous lib backup failed: $_" }
    try { if (Test-Path $StdOld) { Remove-Item $StdOld -Recurse -Force } } catch { Write-Warning "Cleanup of previous std backup failed: $_" }
    foreach ($Exe in @("izelc.exe", "izel.exe", "lld-link.exe")) {
        $DstOld = Join-Path $BinDir ($Exe + ".old")
        try { if (Test-Path $DstOld) { Remove-Item $DstOld -Force } } catch { Write-Warning "Cleanup of previous ${Exe} backup failed: $_" }
    }

    $EnvKey = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Environment", $true)
    try {
        $RawUserPath = if ($EnvKey) { $EnvKey.GetValue("Path", "", [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames) } else { [Environment]::GetEnvironmentVariable("Path", "User") }
        if (-not $RawUserPath) { $RawUserPath = "" }
        $NormBin = $BinDir.TrimEnd("\", "/").ToLowerInvariant()
        $PathEntries = $RawUserPath.Split(";") | Where-Object { $_ -ne "" } | ForEach-Object { $_.TrimEnd("\", "/").ToLowerInvariant() }
        if ($PathEntries -notcontains $NormBin) {
            $TrimmedPath = $RawUserPath.TrimEnd(";"); $NewPath = if ($TrimmedPath) { "$TrimmedPath;$BinDir" } else { $BinDir }
            if ($EnvKey) {
                $EnvKey.SetValue("Path", $NewPath, [Microsoft.Win32.RegistryValueKind]::ExpandString)
            } else {
                [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
            }
            Write-Host "Added $BinDir to your User PATH. Restart your terminal to use izelc / izel."
        }
    } finally {
        if ($EnvKey) { $EnvKey.Dispose() }
    }

    Write-Host ""
    Write-Host "Installed Izel $Version to $BinDir"
    Write-Host "Verify with: izelc --version; izel --version"
} finally {
    Remove-Item $TmpDir -Recurse -Force -ErrorAction SilentlyContinue
}
