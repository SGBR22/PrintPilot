@echo off
setlocal
title PrintPilot v0.4.0
cd /d "%~dp0"

if not exist ".venv\Scripts\pythonw.exe" (
    echo ========================================================
    echo   PrintPilot v0.4.0 - First Time Setup
    echo ========================================================
    echo [*] Creating virtual environment (.venv)...
    python -m venv .venv
    if errorlevel 1 goto setup_failed
    echo [*] Installing dependencies...
    ".venv\Scripts\python.exe" -m pip install --upgrade pip
    if errorlevel 1 goto setup_failed
    ".venv\Scripts\python.exe" -m pip install -e .
    if errorlevel 1 goto setup_failed
)

:: Launch as a native standalone desktop application
start "" ".venv\Scripts\pythonw.exe" -m print_pilot
exit /b 0

:setup_failed
echo [ERROR] PrintPilot setup failed. Review the error above and try again.
pause
exit /b 1
