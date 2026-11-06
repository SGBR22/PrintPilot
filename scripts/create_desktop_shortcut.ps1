# Script to create a Windows Desktop shortcut for PrintPilot (Standalone GUI App)
$ErrorActionPreference = "Stop"

$projectRoot = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$pythonwPath = Join-Path $projectRoot ".venv\Scripts\pythonw.exe"
$runBatPath = Join-Path $projectRoot "run.bat"
$wshShell = New-Object -ComObject WScript.Shell

$destinations = @(
    [System.Environment]::GetFolderPath("Desktop"),
    [System.IO.Path]::Combine($env:USERPROFILE, "OneDrive", "Desktop"),
    [System.IO.Path]::Combine($env:USERPROFILE, "OneDrive", "Рабочий стол")
) | Where-Object { Test-Path $_ } | Select-Object -Unique

foreach ($dest in $destinations) {
    $shortcutPath = Join-Path $dest "PrintPilot.lnk"
    Write-Host "[*] Configuring Standalone Desktop shortcut at $shortcutPath" -ForegroundColor Cyan
    $shortcut = $wshShell.CreateShortcut($shortcutPath)
    
    if (Test-Path $pythonwPath) {
        # Native windowed execution without command prompt window
        $shortcut.TargetPath = $pythonwPath
        $shortcut.Arguments = "-m print_pilot"
    } else {
        $shortcut.TargetPath = $runBatPath
        $shortcut.Arguments = ""
    }
    
    $shortcut.WorkingDirectory = $projectRoot
    $shortcut.Description = "PrintPilot 3D Printing Cockpit (v0.4.0)"
    $shortcut.WindowStyle = 1
    # System printer/hardware icon
    $shortcut.IconLocation = "$env:SystemRoot\System32\shell32.dll,198"
    $shortcut.Save()
    Write-Host "[OK] Desktop shortcut created: $shortcutPath" -ForegroundColor Green
}
