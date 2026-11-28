#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Полная проверка PrintPilot Studio: форматирование, линтеры, тесты,
    сборка frontend, smoke-тест ядра по HTTP и (опционально) десктопная сборка.

.DESCRIPTION
    Скрипт не меняет репозиторий и не трогает пользовательские данные:
    smoke-тест работает во временном каталоге через PRINTPILOT_DATA_DIR,
    а адрес и токен ядра получает из bootstrap-файла (PRINTPILOT_BOOTSTRAP_FILE).

.PARAMETER SkipDesktop
    Не собирать bundle (exe + NSIS) и не запускать десктопное приложение.

.PARAMETER SkipFrontendInstall
    Не устанавливать зависимости интерфейса (если node_modules актуален).

.EXAMPLE
    pwsh -NoProfile -File scripts/verify.ps1
.EXAMPLE
    pwsh -NoProfile -File scripts/verify.ps1 -SkipDesktop
#>
[CmdletBinding()]
param(
    [switch]$SkipDesktop,
    [switch]$SkipFrontendInstall
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$results = [System.Collections.Generic.List[object]]::new()
# Все запущенные скриптом процессы: гарантированно снимаем их в finally,
# иначе упавшая проверка оставит ядро висеть в системе.
$script:spawned = [System.Collections.Generic.List[object]]::new()
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (Test-Path $cargoBin) { $env:Path = "$cargoBin;$env:Path" }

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

function Invoke-Native {
    param([Parameter(Mandatory)][scriptblock]$Command, [Parameter(Mandatory)][string]$What)

    & $Command
    if ($LASTEXITCODE -ne 0) { throw "$What завершился с кодом $LASTEXITCODE" }
}

function Resolve-DesktopExe {
    # Tauri переименовывает бинарь по mainBinaryName; старое имя оставлено
    # как фолбэк, чтобы скрипт не ломался при смене настроек сборки.
    foreach ($candidate in @('target\release\PrintPilot Studio.exe', 'target\release\printpilot-studio.exe')) {
        $path = Join-Path $repoRoot $candidate
        if (Test-Path $path) { return $path }
    }
    return $null
}

function Resolve-Installer {
    $bundleDir = Join-Path $repoRoot 'target\release\bundle\nsis'
    if (-not (Test-Path $bundleDir)) { return $null }
    Get-ChildItem $bundleDir -Filter '*setup.exe' -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending |
        Select-Object -First 1
}

function Start-CoreProcess {
    param(
        [Parameter(Mandatory)][string]$Exe,
        [Parameter(Mandatory)][string]$DataDir,
        [Parameter(Mandatory)][string]$LogPrefix
    )

    $stdout = Join-Path $DataDir "$LogPrefix.out.log"
    $stderr = Join-Path $DataDir "$LogPrefix.err.log"
    # Достаточно запустить процесс: адрес и токен ядро запишет в bootstrap-файл.
    $process = Start-Process -FilePath $Exe -PassThru -WindowStyle Hidden `
        -RedirectStandardOutput $stdout -RedirectStandardError $stderr

    $script:spawned.Add($process)

    [pscustomobject]@{
        Process   = $process
        Stdout    = $stdout
        Stderr    = $stderr
        Bootstrap = (Join-Path $DataDir "$LogPrefix.bootstrap.json")
    }
}

function Wait-ForBootstrap {
    param(
        [Parameter(Mandatory)][object]$Core,
        [int]$TimeoutSeconds = 45
    )

    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        if ($Core.Process.HasExited) {
            $errorText = if ((Test-Path $Core.Stderr) -and (Get-Item $Core.Stderr).Length -gt 0) {
                Get-Content $Core.Stderr -Raw
            } else { '(stderr пуст)' }
            throw "ядро завершилось до готовности (код $($Core.Process.ExitCode)): $errorText"
        }

        if ((Test-Path $Core.Bootstrap) -and (Get-Item $Core.Bootstrap).Length -gt 0) {
            try {
                $payload = Get-Content $Core.Bootstrap -Raw | ConvertFrom-Json
                if ($payload.base_url -and $payload.session_token) {
                    return [pscustomobject]@{
                        BaseUrl = [string]$payload.base_url
                        Token   = [string]$payload.session_token
                    }
                }
            }
            catch {
                # файл ещё дописывается — повторим
            }
        }

        Start-Sleep -Milliseconds 100
    }

    throw 'ядро не сообщило адрес API за отведённое время'
}

function Stop-CoreGracefully {
    param(
        [Parameter(Mandatory)][object]$Core,
        [Parameter(Mandatory)][string]$BaseUrl,
        [Parameter(Mandatory)][string]$Token
    )

    try {
        Invoke-RestMethod -Method Post -Uri "$BaseUrl/api/v1/app/shutdown" `
            -Headers @{ 'x-pp-session' = $Token } -TimeoutSec 10 | Out-Null
    }
    catch {
        Write-Host "shutdown через API не сработал: $_" -ForegroundColor Yellow
    }

    if ($Core.Process.HasExited) {
        Assert-True ($Core.Process.ExitCode -eq 0) "код выхода ядра должен быть 0, получен $($Core.Process.ExitCode)"
        return
    }

    if (-not $Core.Process.WaitForExit(15000)) {
        Stop-Process -Id $Core.Process.Id -Force
        throw 'ядро не завершилось за 15 секунд'
    }

    Assert-True ($Core.Process.ExitCode -eq 0) "код выхода ядра должен быть 0, получен $($Core.Process.ExitCode)"
}

Push-Location $repoRoot
try {
    Write-Host "PrintPilot Studio — проверка репозитория $repoRoot" -ForegroundColor White

    Invoke-Step 'cargo fmt --check' {
        Invoke-Native { cargo fmt --all --check } 'cargo fmt'
    }

    Invoke-Step 'versions:check (Cargo, tauri.conf, package.json, README-ассеты)' {
        Invoke-Native { npm run versions:check } 'проверка версий'
    }

    Invoke-Step 'updates:check (канал обновлений, ключ подписи, права оболочки)' {
        Invoke-Native { npm run updates:check } 'проверка механизма обновления'
    }

    Invoke-Step 'cargo clippy (workspace, -D warnings)' {
        Invoke-Native { cargo clippy --workspace --all-targets -- -D warnings } 'cargo clippy'
    }

    Invoke-Step 'cargo test (workspace)' {
        Invoke-Native { cargo test --workspace } 'cargo test'
    }

    if (-not $SkipFrontendInstall) {
        # `npm ci` стирает node_modules целиком: на Windows это падает, если
        # запущенный dev-сервер или антивирус держит нативные модули
        # (esbuild.exe, rollup.win32-x64-msvc.node). Для локальной проверки
        # достаточно `npm install`, который тоже соблюдает package-lock.json.
        Invoke-Step 'npm install (frontend)' {
            Invoke-Native { npm install --prefix frontend --no-fund --no-audit } 'npm install'
        }
    }

    Invoke-Step 'svelte-check (frontend)' {
        Invoke-Native { npm run check } 'svelte-check'
    }

    Invoke-Step 'vitest (frontend)' {
        Invoke-Native { npm run test } 'vitest'
    }

    Invoke-Step 'vite build (frontend)' {
        Invoke-Native { npm run build:web } 'vite build'
        Assert-True (Test-Path (Join-Path $repoRoot 'frontend\dist\index.html')) 'frontend/dist/index.html должен существовать'
    }

    Invoke-Step 'cargo build --release (pp-serve)' {
        Invoke-Native { cargo build --release -p pp-app --bin pp-serve } 'cargo build'
    }

    Invoke-Step 'smoke: ядро, БД, сохранение настроек, перезапуск, остановка' {
        $exe = Join-Path $repoRoot 'target\release\pp-serve.exe'
        Assert-True (Test-Path $exe) "бинарник ядра не найден: $exe"

        $dataDir = Join-Path ([System.IO.Path]::GetTempPath()) ("pp-verify-" + [guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $dataDir -Force | Out-Null

        $previousData = $env:PRINTPILOT_DATA_DIR
        $previousPort = $env:PRINTPILOT_PORT
        $previousLog = $env:PRINTPILOT_LOG
        $previousBootstrap = $env:PRINTPILOT_BOOTSTRAP_FILE

        try {
            $env:PRINTPILOT_DATA_DIR = $dataDir
            $env:PRINTPILOT_PORT = '0'
            $env:PRINTPILOT_LOG = 'warn,pp_app=info'

            # --- Первый запуск ---
            $env:PRINTPILOT_BOOTSTRAP_FILE = Join-Path $dataDir 'run1.bootstrap.json'
            $core = Start-CoreProcess -Exe $exe -DataDir $dataDir -LogPrefix 'run1'
            $endpoint = Wait-ForBootstrap -Core $core
            $headers = @{ 'x-pp-session' = $endpoint.Token }

            try {
                $health = Invoke-RestMethod -Uri "$($endpoint.BaseUrl)/api/v1/meta/health" -Headers $headers -TimeoutSec 10
                Assert-True ($health.status -eq 'ok') 'health.status должен быть ok'
                Assert-True ($health.db.journal_mode -eq 'wal') 'SQLite должен работать в режиме WAL'
                Assert-True ($health.db.migrations_applied -ge 1) 'должна быть применена хотя бы одна миграция'
                Assert-True ($health.db.migrations_applied -ge 2) 'миграция склада катушек должна применяться автоматически'

                $unauthorized = $false
                try {
                    Invoke-RestMethod -Uri "$($endpoint.BaseUrl)/api/v1/meta/health" -TimeoutSec 10 | Out-Null
                }
                catch {
                    $unauthorized = $_.Exception.Response.StatusCode.value__ -eq 401
                }
                Assert-True $unauthorized 'запрос без токена должен возвращать 401'

                $patched = Invoke-RestMethod -Method Patch -Uri "$($endpoint.BaseUrl)/api/v1/settings" `
                    -Headers $headers -ContentType 'application/json' `
                    -Body '{"theme":"dark","locale":"en"}' -TimeoutSec 10
                Assert-True ($patched.values.theme -eq 'dark') 'настройка theme должна примениться'

                # --- Склад катушек: создание, валидация, редактирование ---
                $spool = @{
                    manufacturer       = 'Bambu Lab'
                    name               = 'PLA Basic'
                    material           = 'pla'
                    color_hex          = '#FF8A00'
                    color_name         = 'Orange'
                    nominal_weight_g   = 1000
                    remaining_weight_g = 750
                    purchase_cost      = @{ amount_minor = 2490; currency = 'rub' }
                    note               = 'полка A'
                }

                $created = Invoke-RestMethod -Method Post -Uri "$($endpoint.BaseUrl)/api/v1/spools" `
                    -Headers $headers -ContentType 'application/json' `
                    -Body ($spool | ConvertTo-Json) -TimeoutSec 10
                Assert-True ($null -ne $created.id) 'катушка должна получить идентификатор'
                Assert-True ($created.color_hex -eq '#ff8a00') 'цвет должен нормализоваться в нижний регистр'
                Assert-True ($created.remaining_percent -eq 75) "процент остатка должен быть 75, получен $($created.remaining_percent)"
                $spoolId = [string]$created.id

                $tooHeavy = $spool.Clone()
                $tooHeavy.remaining_weight_g = 1500
                $badStatus = 0
                try {
                    Invoke-RestMethod -Method Post -Uri "$($endpoint.BaseUrl)/api/v1/spools" `
                        -Headers $headers -ContentType 'application/json' `
                        -Body ($tooHeavy | ConvertTo-Json) -TimeoutSec 10 | Out-Null
                }
                catch {
                    $badStatus = $_.Exception.Response.StatusCode.value__
                }
                Assert-True ($badStatus -eq 422) "остаток больше номинала должен отклоняться (422), получено $badStatus"

                $editedInput = $spool.Clone()
                $editedInput.remaining_weight_g = 250
                $edited = Invoke-RestMethod -Method Patch -Uri "$($endpoint.BaseUrl)/api/v1/spools/$spoolId" `
                    -Headers $headers -ContentType 'application/json' `
                    -Body ($editedInput | ConvertTo-Json) -TimeoutSec 10
                Assert-True ($edited.remaining_percent -eq 25) 'процент должен пересчитаться после правки'
                Assert-True ($edited.added_at -eq $created.added_at) 'дата добавления не должна меняться при правке'

                $stock = Invoke-RestMethod -Uri "$($endpoint.BaseUrl)/api/v1/spools" -Headers $headers -TimeoutSec 10
                Assert-True ($stock.summary.count -eq 1) 'на складе должна быть одна катушка'
                Assert-True ($stock.summary.remaining_total_g -eq 250) 'сводный остаток должен совпадать с катушкой'

                $dbFile = Join-Path $dataDir 'studio.sqlite3'
                Assert-True (Test-Path $dbFile) 'файл studio.sqlite3 должен быть создан в каталоге данных'
                Assert-True (-not (Test-Path (Join-Path $dataDir 'print_pilot.db'))) 'старая база не должна использоваться'
            }
            finally {
                Stop-CoreGracefully -Core $core -BaseUrl $endpoint.BaseUrl -Token $endpoint.Token
            }

            # --- Второй запуск: значения должны сохраниться ---
            $env:PRINTPILOT_BOOTSTRAP_FILE = Join-Path $dataDir 'run2.bootstrap.json'
            $core = Start-CoreProcess -Exe $exe -DataDir $dataDir -LogPrefix 'run2'
            $endpoint = Wait-ForBootstrap -Core $core
            $headers = @{ 'x-pp-session' = $endpoint.Token }

            try {
                $settings = Invoke-RestMethod -Uri "$($endpoint.BaseUrl)/api/v1/settings" -Headers $headers -TimeoutSec 10
                Assert-True ($settings.values.theme -eq 'dark') 'значение theme должно пережить перезапуск'
                Assert-True ($settings.values.locale -eq 'en') 'значение locale должно пережить перезапуск'

                # --- Склад катушек: данные должны сохраниться, удаление работать ---
                $stock = Invoke-RestMethod -Uri "$($endpoint.BaseUrl)/api/v1/spools" -Headers $headers -TimeoutSec 10
                Assert-True ($stock.summary.count -eq 1) 'катушка должна пережить перезапуск ядра'
                Assert-True ($stock.items[0].id -eq $spoolId) 'идентификатор катушки должен сохраниться'
                Assert-True ($stock.items[0].remaining_weight_g -eq 250) 'остаток должен сохраниться'
                Assert-True ($stock.items[0].remaining_percent -eq 25) 'процент должен считаться из сохранённых данных'
                Assert-True ($stock.items[0].purchase_cost.currency -eq 'rub') 'валюта стоимости должна сохраниться'

                Invoke-RestMethod -Method Delete -Uri "$($endpoint.BaseUrl)/api/v1/spools/$spoolId" `
                    -Headers $headers -TimeoutSec 10 | Out-Null
                $afterDelete = Invoke-RestMethod -Uri "$($endpoint.BaseUrl)/api/v1/spools" -Headers $headers -TimeoutSec 10
                Assert-True ($afterDelete.summary.count -eq 0) 'удалённая катушка не должна остаться на складе'

                $events = Invoke-RestMethod -Uri "$($endpoint.BaseUrl)/api/v1/meta/events?limit=10" -Headers $headers -TimeoutSec 10
                Assert-True ($events.total -ge 3) 'журнал должен содержать события старта, изменений и остановки'
                Assert-True (@($events.items | Where-Object { $_.kind -like 'spool_*' }).Count -ge 3) `
                    'журнал должен фиксировать добавление, правку и удаление катушки'
            }
            finally {
                Stop-CoreGracefully -Core $core -BaseUrl $endpoint.BaseUrl -Token $endpoint.Token
            }
        }
        finally {
            $env:PRINTPILOT_DATA_DIR = $previousData
            $env:PRINTPILOT_PORT = $previousPort
            $env:PRINTPILOT_LOG = $previousLog
            $env:PRINTPILOT_BOOTSTRAP_FILE = $previousBootstrap
        }
    }

    if (-not $SkipDesktop) {
        Invoke-Step 'tauri build (exe + установщик NSIS)' {
            Invoke-Native { npm run app:build } 'tauri build'

            $exe = Resolve-DesktopExe
            Assert-True ([bool]$exe) 'desktop exe не найден в target\release'
            $installer = Resolve-Installer
            Assert-True ([bool]$installer) 'установщик NSIS не найден в target\release\bundle\nsis'
            Write-Host "exe:        $exe"
            Write-Host "установщик: $($installer.FullName) ($([math]::Round($installer.Length / 1MB, 1)) МБ)"
        }

        Invoke-Step 'desktop launch smoke' {
            $exe = Resolve-DesktopExe
            Assert-True ([bool]$exe) 'desktop exe не найден в target\release'
            $dataDir = Join-Path ([System.IO.Path]::GetTempPath()) ("pp-desktop-" + [guid]::NewGuid().ToString('N'))
            New-Item -ItemType Directory -Path $dataDir -Force | Out-Null

            $previousData = $env:PRINTPILOT_DATA_DIR
            $previousBootstrap = $env:PRINTPILOT_BOOTSTRAP_FILE
            $env:PRINTPILOT_DATA_DIR = $dataDir
            $env:PRINTPILOT_BOOTSTRAP_FILE = Join-Path $dataDir 'desktop.bootstrap.json'

            try {
                $process = Start-Process -FilePath $exe -PassThru -WindowStyle Minimized
                $script:spawned.Add($process)
                try {
                    Start-Sleep -Seconds 6
                    Assert-True (-not $process.HasExited) 'desktop приложение не должно завершаться сразу после старта'
                    Assert-True (Test-Path (Join-Path $dataDir 'studio.sqlite3')) 'desktop приложение должно создать базу в каталоге данных'
                    Assert-True (Test-Path (Join-Path $dataDir 'desktop.bootstrap.json')) 'ядро внутри оболочки должно подняться'
                }
                finally {
                    if (-not $process.HasExited) { Stop-Process -Id $process.Id -Force }
                }
            }
            finally {
                $env:PRINTPILOT_DATA_DIR = $previousData
                $env:PRINTPILOT_BOOTSTRAP_FILE = $previousBootstrap
            }
        }
    }
}
finally {
    Pop-Location
    foreach ($child in $script:spawned) {
        try {
            if ($child -and -not $child.HasExited) {
                Stop-Process -Id $child.Id -Force -ErrorAction SilentlyContinue
            }
        }
        catch {
            # процесс уже завершился — это нормально
        }
    }

    Write-Host "`n=== Итог ===" -ForegroundColor White
    $results | Format-Table -AutoSize | Out-String | Write-Host
    $failed = @($results | Where-Object { $_.Status -eq 'FAIL' })
    if ($failed.Count -gt 0) {
        Write-Host "Провалено шагов: $($failed.Count)" -ForegroundColor Red
        exit 1
    }
    $total = [math]::Round((($results | Measure-Object -Property Seconds -Sum).Sum), 1)
    Write-Host "Все проверки пройдены за $total s" -ForegroundColor Green
    exit 0
}
