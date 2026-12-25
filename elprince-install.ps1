<#
.SYNOPSIS
    Smart installer for El-Prince Custom RustyFiles builds.
.DESCRIPTION
    Automatically locates the newest custom RustyFiles artifact (.zip or .exe)
    and your existing RustyFiles installation, backs up the original binary,
    swaps in the custom build, and relaunches RustyFiles.
.EXAMPLE
    .\elprince-install.ps1
    .\elprince-install.ps1 -ZipPath "D:\rustyfiles-custom.zip"
    .\elprince-install.ps1 -Restore
#>
param(
    [string]$ZipPath,
    [string]$TargetExe,
    [switch]$Restore
)

$ErrorActionPreference = "Stop"

function Find-RustyFilesExe {
    if ($TargetExe -and (Test-Path $TargetExe)) { return (Resolve-Path $TargetExe).Path }

    $proc = Get-Process -Name "rustyfiles" -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($proc -and $proc.Path) { return $proc.Path }

    $candidates = @(
        "$env:LOCALAPPDATA\rustyfiles",
        "$HOME\scoop\apps\rustyfiles\current",
        "$env:ProgramFiles\rustyfiles"
    ) | Where-Object { Test-Path $_ }

    foreach ($dir in $candidates) {
        $found = Get-ChildItem $dir -Filter "rustyfiles.exe" -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($found) { return $found.FullName }
    }
    return $null
}

function Get-SearchDirs {
    $dirs = [System.Collections.Generic.List[string]]::new()
    $regDownloads = (Get-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders" -ErrorAction SilentlyContinue)."{374DE290-123F-4565-9164-39C4925E467B}"
    if ($regDownloads) {
        $expanded = [Environment]::ExpandEnvironmentVariables($regDownloads)
        if (Test-Path $expanded) { $dirs.Add($expanded) }
    }
    foreach ($d in @("$HOME\Downloads", (Get-Location).Path)) {
        if ($d -and (Test-Path $d)) { $dirs.Add($d) }
    }
    return ($dirs | Select-Object -Unique)
}

$exe = Find-RustyFilesExe
if (!$exe) {
    Write-Host "[!] Could not find an installed rustyfiles.exe. Pass it manually with -TargetExe <path>." -ForegroundColor Red
    exit 1
}
$bak = "$exe.bak"

if ($Restore) {
    if (!(Test-Path $bak)) {
        Write-Host "[!] No backup found at: $bak" -ForegroundColor Red
        exit 1
    }
    Stop-Process -Name "rustyfiles" -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 500
    Copy-Item $bak $exe -Force
    Write-Host "[+] Restored original RustyFiles: $exe" -ForegroundColor Green
    Start-Process $exe
    exit 0
}

$tmp = Join-Path $env:TEMP ("rf_custom_" + [guid]::NewGuid().ToString("N").Substring(0, 8))
try {
    $newExe = $null
    if ($ZipPath) {
        if (!(Test-Path $ZipPath)) { throw "File not found: $ZipPath" }
        if ($ZipPath -like "*.zip") {
            Expand-Archive $ZipPath $tmp -Force
            $newExe = (Get-ChildItem $tmp -Filter "rustyfiles.exe" -Recurse | Select-Object -First 1).FullName
        } else {
            $newExe = (Resolve-Path $ZipPath).Path
        }
    } else {
        $searchDirs = Get-SearchDirs
        $zip = Get-ChildItem $searchDirs -Filter "*rustyfiles*.zip" -Recurse -Depth 2 -ErrorAction SilentlyContinue |
               Sort-Object LastWriteTime -Descending | Select-Object -First 1
        if ($zip) {
            Write-Host "[*] Found archive: $($zip.FullName)" -ForegroundColor Cyan
            Expand-Archive $zip.FullName $tmp -Force
            $newExe = (Get-ChildItem $tmp -Filter "rustyfiles.exe" -Recurse | Select-Object -First 1).FullName
        } else {
            $exeCandidate = Get-ChildItem $searchDirs -Filter "rustyfiles.exe" -Recurse -Depth 2 -ErrorAction SilentlyContinue |
                            Where-Object { $_.FullName -ne $exe } |
                            Sort-Object LastWriteTime -Descending | Select-Object -First 1
            if ($exeCandidate) { $newExe = $exeCandidate.FullName }
        }
    }

    if (!$newExe -or !(Test-Path $newExe)) {
        Write-Host "[!] Could not find rustyfiles-custom.zip or rustyfiles.exe in Downloads." -ForegroundColor Red
        Write-Host "    Download the Artifact from GitHub Actions first, or pass -ZipPath <path>." -ForegroundColor Yellow
        exit 1
    }

    Write-Host "[*] Target installation: $exe" -ForegroundColor Cyan
    Stop-Process -Name "rustyfiles" -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 500

    if (!(Test-Path $bak)) {
        Copy-Item $exe $bak -Force
        Write-Host "[*] Original binary backed up to: $bak" -ForegroundColor DarkGray
    }

    Copy-Item $newExe $exe -Force
    Write-Host "[+] Custom RustyFiles installed successfully!" -ForegroundColor Green
    Start-Process $exe
} finally {
    if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue }
}
