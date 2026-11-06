# PrintPilot PowerShell Launcher
$ErrorActionPreference = "Stop"

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $scriptDir

Write-Host "===================================================" -ForegroundColor Cyan
Write-Host "  PrintPilot - 3D Printing Workshop Cockpit" -ForegroundColor Cyan
Write-Host "===================================================" -ForegroundColor Cyan

# Check Python
try {
    $pyVersion = & python --version
    Write-Host "[*] Found $pyVersion" -ForegroundColor Green
} catch {
    Write-Host "[ERROR] Python is not installed or not in PATH." -ForegroundColor Red
    Write-Host "Please install Python 3.11+ from https://python.org"
    Read-Host "Press Enter to exit..."
    exit 1
}

$venvPath = Join-Path $scriptDir ".venv"
if (-not (Test-Path $venvPath)) {
    Write-Host "[*] Initializing virtual environment in .venv..." -ForegroundColor Yellow
    & python -m venv $venvPath
    $venvPy = Join-Path $venvPath "Scripts\python.exe"
    & $venvPy -m pip install --upgrade pip
    & $venvPy -m pip install -e .
} else {
    $venvPy = Join-Path $venvPath "Scripts\python.exe"
}

$env:PYTHONPATH = "$scriptDir\src;$($env:PYTHONPATH)"
Write-Host "[*] Launching PrintPilot server..." -ForegroundColor Green
& $venvPy -m print_pilot
