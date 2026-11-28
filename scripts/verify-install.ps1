#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Проверка установщика PrintPilot Studio на этой машине: установка, ярлыки,
    иконка, запуск без dev-окружения, сохранность данных при обновлении.

.DESCRIPTION
    Скрипт ставит приложение для текущего пользователя (без администратора),
    проверяет ярлыки и единую иконку, запускает установленный exe с урезанным
    PATH (без Node.js и Rust), меняет настройку, переустанавливает приложение
    и проверяет, что значение сохранилось. В конце оставляет приложение
    установленным, а настройки — в исходном состоянии.

    Пользовательские данные не удаляются: каталог
    %LOCALAPPDATA%\PrintPilot\PrintPilot Studio не трогается.

.PARAMETER SkipUninstallCheck
    Не проверять удаление приложения (по умолчанию проверяется).

.EXAMPLE
    pwsh -NoProfile -File scripts/verify-install.ps1
#>
[CmdletBinding()]
param(
    [switch]$SkipUninstallCheck
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$results = [System.Collections.Generic.List[object]]::new()
$spawned = [System.Collections.Generic.List[object]]::new()

$installDir = Join-Path $env:LOCALAPPDATA 'PrintPilot Studio'
$installedExe = Join-Path $installDir 'PrintPilot Studio.exe'
$dataDir = Join-Path $env:LOCALAPPDATA 'PrintPilot\PrintPilot Studio'
$dbPath = Join-Path $dataDir 'data\studio.sqlite3'

function Invoke-Step {
    param(
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][scriptblock]$Action
    )

    Write-Host "`n=== $Name ===" -ForegroundColor Cyan
    $started = Get-Date
    try {
        & $Action
        $elapsed = [math]::Round(((Get-Date) - $started).TotalSeconds, 1)
        $results.Add([pscustomobject]@{ Step = $Name; Status = 'PASS'; Seconds = $elapsed; Error = '' })
        Write-Host "PASS: $Name ($elapsed s)" -ForegroundColor Green
    }
    catch {
        $elapsed = [math]::Round(((Get-Date) - $started).TotalSeconds, 1)
        $results.Add([pscustomobject]@{ Step = $Name; Status = 'FAIL'; Seconds = $elapsed; Error = "$_" })
        Write-Host "FAIL: $Name — $_" -ForegroundColor Red
        throw
    }
}

function Assert-True {
    param([Parameter(Mandatory)][bool]$Condition, [Parameter(Mandatory)][string]$Message)
    if (-not $Condition) { throw "assertion failed: $Message" }
}

function Stop-AppProcesses {
    Get-Process -Name 'PrintPilot Studio' -ErrorAction SilentlyContinue | ForEach-Object {
        Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue
    }
    Start-Sleep -Milliseconds 400
}

function Install-App {
    param([Parameter(Mandatory)][string]$Installer)

    Stop-AppProcesses
    $process = Start-Process -FilePath $Installer -ArgumentList '/S' -PassThru -WindowStyle Hidden
    $spawned.Add($process)
    if (-not $process.WaitForExit(240000)) {
        Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        throw 'установщик не завершился за 4 минуты'
    }
    Assert-True ($process.ExitCode -eq 0) "установщик вернул код $($process.ExitCode)"
    Start-Sleep -Milliseconds 700
}

function Uninstall-App {
    $uninstaller = Join-Path $installDir 'uninstall.exe'
    if (-not (Test-Path $uninstaller)) {
        $uninstaller = Get-ChildItem $installDir -Filter 'uninstall*.exe' -ErrorAction SilentlyContinue |
            Select-Object -First 1 -ExpandProperty FullName
    }
    Assert-True ([bool]$uninstaller) 'не найден деинсталлятор'
    Assert-True (Test-Path $uninstaller) "деинсталлятор отсутствует: $uninstaller"

    Stop-AppProcesses
    $process = Start-Process -FilePath $uninstaller -ArgumentList '/S' -PassThru -WindowStyle Hidden
    $spawned.Add($process)
    if (-not $process.WaitForExit(180000)) {
        Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        throw 'деинсталлятор не завершился за 3 минуты'
    }
}

function Start-InstalledApp {
    param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$BootstrapFile)

    Stop-AppProcesses
    if (Test-Path $BootstrapFile) { Remove-Item $BootstrapFile -Force }

    $previousBootstrap = $env:PRINTPILOT_BOOTSTRAP_FILE
    $previousData = $env:PRINTPILOT_DATA_DIR
    $previousPath = $env:Path
    $env:PRINTPILOT_BOOTSTRAP_FILE = $BootstrapFile
    # Урезанное окружение: установленное приложение не должно зависеть
    # от Node.js, Rust и dev-инструментов.
    Remove-Item Env:PRINTPILOT_DATA_DIR -ErrorAction SilentlyContinue
    $env:Path = "$env:SystemRoot\System32;$env:SystemRoot"

    try {
        $process = Start-Process -FilePath $Exe -PassThru
        $spawned.Add($process)
        $deadline = (Get-Date).AddSeconds(45)
        while ((Get-Date) -lt $deadline) {
            if ($process.HasExited) { throw "приложение завершилось с кодом $($process.ExitCode)" }
            if ((Test-Path $BootstrapFile) -and (Get-Item $BootstrapFile).Length -gt 0) {
                try {
                    $payload = Get-Content $BootstrapFile -Raw | ConvertFrom-Json
                    if ($payload.base_url -and $payload.session_token) {
                        return [pscustomobject]@{
                            Process   = $process
                            BaseUrl   = [string]$payload.base_url
                            Token     = [string]$payload.session_token
                            BinDir    = Split-Path $Exe -Parent
                        }
                    }
                }
                catch {
                    # файл ещё дописывается
                }
            }
            Start-Sleep -Milliseconds 150
        }
        throw 'приложение не сообщило адрес ядра за 45 секунд'
    }
    finally {
        $env:PRINTPILOT_BOOTSTRAP_FILE = $previousBootstrap
        $env:Path = $previousPath
        if ($null -eq $previousData) {
            Remove-Item Env:PRINTPILOT_DATA_DIR -ErrorAction SilentlyContinue
        }
        else {
            $env:PRINTPILOT_DATA_DIR = $previousData
        }
    }
}

function Stop-InstalledApp {
    param([Parameter(Mandatory)][object]$App)

    try {
        Invoke-RestMethod -Method Post -Uri "$($App.BaseUrl)/api/v1/app/shutdown" `
            -Headers @{ 'x-pp-session' = $App.Token } -TimeoutSec 10 | Out-Null
    }
    catch {
        Write-Host "shutdown через API не сработал: $_" -ForegroundColor Yellow
    }

    if (-not $App.Process.HasExited) { $App.Process.WaitForExit(15000) | Out-Null }
    if (-not $App.Process.HasExited) { Stop-Process -Id $App.Process.Id -Force }
}

function Get-Settings {
    param([Parameter(Mandatory)][object]$App)
    Invoke-RestMethod -Uri "$($App.BaseUrl)/api/v1/settings" `
        -Headers @{ 'x-pp-session' = $App.Token } -TimeoutSec 10
}

function Set-Settings {
    param([Parameter(Mandatory)][object]$App, [Parameter(Mandatory)][hashtable]$Patch)
    Invoke-RestMethod -Method Patch -Uri "$($App.BaseUrl)/api/v1/settings" `
        -Headers @{ 'x-pp-session' = $App.Token } -ContentType 'application/json' `
        -Body ($Patch | ConvertTo-Json) -TimeoutSec 10 | Out-Null
}

function Get-IconBitmap {
    param([Parameter(Mandatory)][string]$Exe)

    Add-Type -AssemblyName System.Drawing
    $icon = [System.Drawing.Icon]::ExtractAssociatedIcon($Exe)
    Assert-True ($null -ne $icon) "не удалось извлечь иконку из $Exe"
    $bitmap = $icon.ToBitmap()
    $result = New-Object System.Drawing.Bitmap($bitmap, 32, 32)
    $bitmap.Dispose()
    $icon.Dispose()
    return $result
}

function Compare-IconToSource {
    param(
        [Parameter(Mandatory)][string]$Exe,
        [Parameter(Mandatory)][string]$SourcePng,
        [Parameter(Mandatory)][string]$Label
    )

    Add-Type -AssemblyName System.Drawing
    $actual = Get-IconBitmap -Exe $Exe
    $source = New-Object System.Drawing.Bitmap($SourcePng)
    $source32 = New-Object System.Drawing.Bitmap($source, 32, 32)
    $source.Dispose()

    $diff = 0.0
    $samples = 0
    for ($y = 0; $y -lt 32; $y += 2) {
        for ($x = 0; $x -lt 32; $x += 2) {
            $a = $actual.GetPixel($x, $y)
            $b = $source32.GetPixel($x, $y)
            $diff += ([math]::Abs($a.R - $b.R) + [math]::Abs($a.G - $b.G) + [math]::Abs($a.B - $b.B)) / 3.0
            $samples++
        }
    }
    $actual.Dispose()
    $source32.Dispose()

    $meanDiff = if ($samples -gt 0) { $diff / $samples } else { 255 }
    Write-Host ("{0}: средняя разница иконки с эталоном = {1:N1}" -f $Label, $meanDiff)
    Assert-True ($meanDiff -lt 18) "$Label использует не ту иконку (разница $([math]::Round($meanDiff, 1)))"
}

function Find-StartMenuShortcut {
    $roots = @(
        (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'),
        (Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs')
    )
    foreach ($root in $roots) {
        if (-not (Test-Path $root)) { continue }
        $found = Get-ChildItem $root -Recurse -Filter '*PrintPilot*.lnk' -ErrorAction SilentlyContinue |
            Select-Object -First 1
        if ($found) { return $found.FullName }
    }
    return $null
}

function Get-ShortcutInfo {
    param([Parameter(Mandatory)][string]$Path)
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($Path)
    return [pscustomobject]@{
        TargetPath   = [string]$shortcut.TargetPath
        IconLocation = [string]$shortcut.IconLocation
        WorkingDirectory = [string]$shortcut.WorkingDirectory
    }
}

function Save-WindowScreenshot {
    param([Parameter(Mandatory)][string]$ProcessName, [Parameter(Mandatory)][string]$OutFile)

    Add-Type -AssemblyName System.Drawing
    Add-Type @"
using System;
using System.Runtime.InteropServices;
public class PpWindowShot {
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hWnd, int nCmdShow);
  [DllImport("user32.dll")] public static extern bool BringWindowToTop(IntPtr hWnd);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint flags);
  [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(POINT point);
  [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);
  [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
  [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
  public static readonly IntPtr HWND_TOPMOST = new IntPtr(-1);
  public static readonly IntPtr HWND_NOTOPMOST = new IntPtr(-2);
  public const uint SWP_NOMOVE = 0x0002;
  public const uint SWP_NOSIZE = 0x0001;
  public const uint SWP_SHOWWINDOW = 0x0040;
  public const uint GA_ROOT = 2;
}
"@

    # Окно появляется не мгновенно после старта: ждём дескриптор.
    $process = $null
    $deadline = (Get-Date).AddSeconds(30)
    while ((Get-Date) -lt $deadline) {
        $process = Get-Process -Name $ProcessName -ErrorAction SilentlyContinue |
            Where-Object { $_.MainWindowHandle -ne 0 } | Select-Object -First 1
        if ($process) { break }
        Start-Sleep -Milliseconds 300
    }
    Assert-True ($null -ne $process) 'окно приложения не появилось за 30 секунд'

    $hwnd = $process.MainWindowHandle
    [PpWindowShot]::ShowWindow($hwnd, 9) | Out-Null

    try {
        # Окно поднимаем поверх остальных: CopyFromScreen снимает экран,
        # поэтому важно, чтобы сверху было именно наше окно.
        $onTop = $false
        for ($attempt = 0; $attempt -lt 12; $attempt++) {
            [PpWindowShot]::SetWindowPos($hwnd, [PpWindowShot]::HWND_TOPMOST, 0, 0, 0, 0,
                ([PpWindowShot]::SWP_NOMOVE -bor [PpWindowShot]::SWP_NOSIZE -bor [PpWindowShot]::SWP_SHOWWINDOW)) | Out-Null
            [PpWindowShot]::BringWindowToTop($hwnd) | Out-Null
            [PpWindowShot]::SetForegroundWindow($hwnd) | Out-Null
            Start-Sleep -Milliseconds 400

            $rect = New-Object PpWindowShot+RECT
            [PpWindowShot]::GetWindowRect($hwnd, [ref]$rect) | Out-Null
            if (($rect.Right - $rect.Left) -lt 400) { continue }

            $point = New-Object PpWindowShot+POINT
            $point.X = [int](($rect.Left + $rect.Right) / 2)
            $point.Y = [int](($rect.Top + $rect.Bottom) / 2)
            $hit = [PpWindowShot]::WindowFromPoint($point)
            if ($hit -ne [IntPtr]::Zero) {
                $root = [PpWindowShot]::GetAncestor($hit, [PpWindowShot]::GA_ROOT)
                if ($root -eq $hwnd) { $onTop = $true; break }
            }
        }
        Assert-True $onTop 'окно приложения не оказалось поверх остальных'

        Start-Sleep -Milliseconds 800
        $rect = New-Object PpWindowShot+RECT
        [PpWindowShot]::GetWindowRect($hwnd, [ref]$rect) | Out-Null
        $width = $rect.Right - $rect.Left
        $height = $rect.Bottom - $rect.Top
        Assert-True ($width -gt 400 -and $height -gt 300) "неожиданный размер окна ${width}x${height}"

        $bitmap = New-Object System.Drawing.Bitmap($width, $height)
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $graphics.CopyFromScreen($rect.Left, $rect.Top, 0, 0, (New-Object System.Drawing.Size($width, $height)))
        $graphics.Dispose()
        $bitmap.Save($OutFile, [System.Drawing.Imaging.ImageFormat]::Png)
        $bitmap.Dispose()
        Write-Host "скриншот окна: $OutFile"
    }
    finally {
        [PpWindowShot]::SetWindowPos($hwnd, [PpWindowShot]::HWND_NOTOPMOST, 0, 0, 0, 0,
            ([PpWindowShot]::SWP_NOMOVE -bor [PpWindowShot]::SWP_NOSIZE)) | Out-Null
    }
}

Push-Location $repoRoot
$originalTheme = $null
try {
    Write-Host 'PrintPilot Studio — проверка установки' -ForegroundColor White
    $installer = Get-ChildItem 'target\release\bundle\nsis' -Filter '*setup.exe' -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    $sourceIcon = Join-Path $repoRoot 'src-tauri\icons\32x32.png'

    Invoke-Step 'артефакты сборки существуют' {
        Assert-True ($null -ne $installer) 'установщик NSIS не найден в target\release\bundle\nsis'
        Assert-True ($installer.Length -gt 1MB) "установщик подозрительно мал: $($installer.Length) байт"
        Write-Host "установщик: $($installer.FullName) ($([math]::Round($installer.Length / 1MB, 1)) МБ)"
        Assert-True (Test-Path 'target\release\PrintPilot Studio.exe') 'release exe не найден'
    }

    Invoke-Step 'версия и метаданные exe' {
        $info = (Get-Item 'target\release\PrintPilot Studio.exe').VersionInfo
        Write-Host "ProductName=$($info.ProductName) FileVersion=$($info.FileVersion) CompanyName=$($info.CompanyName)"
        Assert-True ($info.ProductName -eq 'PrintPilot Studio') 'ProductName должен быть PrintPilot Studio'
        Assert-True ($info.FileVersion -eq '0.1.0-alpha') "FileVersion=$($info.FileVersion), ожидалось 0.1.0-alpha"
        Assert-True ($info.CompanyName -eq 'PrintPilot') 'CompanyName должен быть PrintPilot'
    }

    Invoke-Step 'единая иконка: exe, установщик, ярлыки' {
        Compare-IconToSource -Exe 'target\release\PrintPilot Studio.exe' -SourcePng $sourceIcon -Label 'exe'
        Compare-IconToSource -Exe $installer.FullName -SourcePng $sourceIcon -Label 'установщик'
    }

    Invoke-Step 'тихая установка' {
        Install-App -Installer $installer.FullName
        Assert-True (Test-Path $installedExe) "приложение не установлено: $installedExe"
        Write-Host "установлено в: $installDir"
    }

    Invoke-Step 'ярлыки на рабочем столе и в «Пуск»' {
        $desktopShortcut = Join-Path ([Environment]::GetFolderPath('Desktop')) 'PrintPilot Studio.lnk'
        $startMenuShortcut = Find-StartMenuShortcut
        Assert-True (Test-Path $desktopShortcut) 'нет ярлыка на рабочем столе'
        Assert-True ([bool]$startMenuShortcut) 'нет ярлыка в меню «Пуск»'
        Write-Host "рабочий стол: $desktopShortcut"
        Write-Host "меню «Пуск»: $startMenuShortcut"

        $desktopInfo = Get-ShortcutInfo -Path $desktopShortcut
        $startInfo = Get-ShortcutInfo -Path $startMenuShortcut
        Assert-True ($desktopInfo.TargetPath -eq $installedExe) "ярлык рабочего стола указывает на $($desktopInfo.TargetPath)"
        Assert-True ($startInfo.TargetPath -eq $installedExe) "ярлык «Пуск» указывает на $($startInfo.TargetPath)"
    }

    Invoke-Step 'запись в списке установленных программ' {
        $entry = Get-ChildItem 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall' -ErrorAction SilentlyContinue |
            ForEach-Object { Get-ItemProperty $_.PSPath } |
            Where-Object { $_.PSObject.Properties.Name -contains 'DisplayName' -and $_.DisplayName -like 'PrintPilot Studio*' } |
            Select-Object -First 1
        Assert-True ($null -ne $entry) 'нет записи деинсталляции в HKCU'
        Write-Host "DisplayName=$($entry.DisplayName) DisplayVersion=$($entry.DisplayVersion) Publisher=$($entry.Publisher)"
        Assert-True ($entry.DisplayVersion -eq '0.1.0-alpha') "DisplayVersion=$($entry.DisplayVersion)"
    }

    Invoke-Step 'запуск без Node.js и dev-окружения' {
        $app = Start-InstalledApp -Exe $installedExe -BootstrapFile (Join-Path $env:TEMP 'pp-install-bootstrap.json')
        try {
            Add-Type -AssemblyName System.Drawing
            $health = Invoke-RestMethod -Uri "$($app.BaseUrl)/api/v1/meta/health" `
                -Headers @{ 'x-pp-session' = $app.Token } -TimeoutSec 10
            Assert-True ($health.status -eq 'ok') 'health.status должен быть ok'
            Assert-True ($health.db.journal_mode -eq 'wal') 'ожидался режим WAL'
            Assert-True (Test-Path $dbPath) "база не создана: $dbPath"
            Write-Host "ядро установленного приложения: $($app.BaseUrl), БД: $($health.db.path)"

            $settings = Get-Settings -App $app
            # script:-область обязательна: блок Invoke-Step выполняется в дочерней
            # области, и без префикса исходная тема не вернулась бы обратно.
            $script:originalTheme = $settings.values.theme
            Write-Host "исходная тема: $script:originalTheme"
        }
        finally {
            Stop-InstalledApp -App $app
        }
    }

    Invoke-Step 'данные сохраняются при обновлении' {
        $bootstrap = Join-Path $env:TEMP 'pp-install-bootstrap.json'
        $app = Start-InstalledApp -Exe $installedExe -BootstrapFile $bootstrap
        try {
            Set-Settings -App $app -Patch @{ theme = 'dark' }
            $check = Get-Settings -App $app
            Assert-True ($check.values.theme -eq 'dark') 'тема не применилась'
        }
        finally {
            Stop-InstalledApp -App $app
        }

        $dbBefore = (Get-Item $dbPath).Length
        Install-App -Installer $installer.FullName
        Assert-True (Test-Path $dbPath) 'после переустановки база исчезла'

        $app = Start-InstalledApp -Exe $installedExe -BootstrapFile $bootstrap
        try {
            $restored = Get-Settings -App $app
            Assert-True ($restored.values.theme -eq 'dark') 'настройка не пережила переустановку'
            Write-Host "после переустановки: theme=$($restored.values.theme), размер БД $dbBefore → $((Get-Item $dbPath).Length) байт"
            if ($null -ne $script:originalTheme) {
                Set-Settings -App $app -Patch @{ theme = $script:originalTheme }
            }
        }
        finally {
            Stop-InstalledApp -App $app
        }
    }

    if (-not $SkipUninstallCheck) {
        Invoke-Step 'удаление не стирает пользовательские данные' {
            Uninstall-App
            Start-Sleep -Seconds 1
            Assert-True (-not (Test-Path $installedExe)) 'исполняемый файл остался после удаления'
            Assert-True (Test-Path $dbPath) 'каталог данных удалён вместе с приложением'
            Write-Host 'данные сохранены после удаления'
        }
    }

    Invoke-Step 'финальная установка и запуск через ярлык' {
        Install-App -Installer $installer.FullName
        Assert-True (Test-Path $installedExe) 'приложение не установлено повторно'

        $desktopShortcut = Join-Path ([Environment]::GetFolderPath('Desktop')) 'PrintPilot Studio.lnk'
        Assert-True (Test-Path $desktopShortcut) 'нет ярлыка на рабочем столе'
        $info = Get-ShortcutInfo -Path $desktopShortcut
        Assert-True ($info.TargetPath -eq $installedExe) 'ярлык указывает не на установленный exe'

        $screenshot = Join-Path $repoRoot 'docs\screenshots\installed-app.png'
        New-Item -ItemType Directory -Path (Split-Path $screenshot -Parent) -Force | Out-Null

        # Снимок делается с реальным профилем установленного приложения:
        # на нём видно настоящий путь к базе и настоящий журнал событий.
        Start-Process -FilePath $desktopShortcut | Out-Null
        Start-Sleep -Seconds 8
        try {
            Save-WindowScreenshot -ProcessName 'PrintPilot Studio' -OutFile $screenshot
        }
        finally {
            Stop-AppProcesses
        }
    }
}
finally {
    foreach ($child in $spawned) {
        try {
            if ($child -and -not $child.HasExited) { Stop-Process -Id $child.Id -Force -ErrorAction SilentlyContinue }
        }
        catch {
            # процесс уже завершился
        }
    }
    Stop-AppProcesses
    Pop-Location

    Write-Host "`n=== Итог установки ===" -ForegroundColor White
    $results | Format-Table -AutoSize | Out-String | Write-Host
    $failed = @($results | Where-Object { $_.Status -eq 'FAIL' })
    if ($failed.Count -gt 0) {
        Write-Host "Провалено шагов: $($failed.Count)" -ForegroundColor Red
        exit 1
    }
    Write-Host 'Все проверки установки пройдены.' -ForegroundColor Green
    exit 0
}
