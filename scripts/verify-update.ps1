#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Сквозная проверка автообновления: установка → обновление → сохранность данных.

.DESCRIPTION
    Сценарий проверяет официальный Tauri Updater целиком, не касаясь рабочего
    профиля приложения:

      1. собирает две версии-«близнеца» из текущего кода с другим номером версии
         и локальным адресом канала (0.2.0-alpha → 0.2.1-alpha) и подписывает их
         тем же ключом, что и релиз;
      2. ставит старую версию поверх установленной и запускает её с временным
         каталогом данных (PRINTPILOT_DATA_DIR) и включённой отладкой WebView2;
      3. наполняет временную базу катушками и настройками;
      4. поднимает локальный сервер обновлений с latest.json и установщиком;
      5. через интерфейс (кнопка «Проверить обновления») запускает обновление,
         ждёт установки и перезапуска;
      6. проверяет новую версию, сохранность катушек и настроек;
      7. возвращает установленную версию из релиза, если передан -RestoreInstaller.

    Рабочая база пользователя не используется и не изменяется: всё выполняется
    во временном каталоге, который удаляется в конце.

.PARAMETER RestoreInstaller
    Путь к установщику актуального релиза: после проверки он ставится обратно.

.PARAMETER SkipBuild
    Не собирать версии-«близнецы» (использовать уже собранные в -WorkDir).

.EXAMPLE
    pwsh -NoProfile -File scripts/verify-update.ps1 -RestoreInstaller target\release\bundle\nsis\PrintPilot Studio_0.2.0-alpha_x64-setup.exe
#>
[CmdletBinding()]
param(
    [string]$RestoreInstaller,
    [int]$ChannelPort = 8899,
    [int]$DevToolsPort = 9223,
    [string]$WorkDir,
    [switch]$SkipBuild,
    [switch]$KeepWorkDir
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'lib\cdp.ps1')

$repoRoot = Split-Path -Parent $PSScriptRoot
$keyDir = Join-Path $env:USERPROFILE '.printpilot\updater'
$privateKey = Join-Path $keyDir 'printpilot-updater.key'
$passwordFile = Join-Path $keyDir 'password.txt'
if (-not (Test-Path $privateKey) -or -not (Test-Path $passwordFile)) {
    throw "нет ключа подписи: ожидается $privateKey и $passwordFile"
}

$installDir = Join-Path $env:LOCALAPPDATA 'PrintPilot Studio'
$installedExe = Join-Path $installDir 'PrintPilot Studio.exe'
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (Test-Path $cargoBin) { $env:Path = "$cargoBin;$env:Path" }

$results = [System.Collections.Generic.List[object]]::new()
$spawned = [System.Collections.Generic.List[object]]::new()

if (-not $WorkDir) {
    $WorkDir = Join-Path $env:TEMP ("pp-update-" + [guid]::NewGuid().ToString('N'))
}
New-Item -ItemType Directory -Path $WorkDir -Force | Out-Null
$dataDir = Join-Path $WorkDir 'data'
$bootstrap = Join-Path $WorkDir 'core.bootstrap.json'
# Каждый запуск начинается с чистой временной базы: иначе повторный прогон
# увидит данные предыдущего и проверки сойдутся на неверных числах.
if (Test-Path $dataDir) { Remove-Item $dataDir -Recurse -Force }
New-Item -ItemType Directory -Path $dataDir -Force | Out-Null
$channelDir = Join-Path $WorkDir 'channel'
New-Item -ItemType Directory -Path $channelDir -Force | Out-Null

$OLD_VERSION = '0.2.0-alpha'
$NEW_VERSION = '0.2.1-alpha'
$MARKER_NOTE = 'проверка обновления'

function Write-Step {
    param([Parameter(Mandatory)][string]$Message)
    Write-Host "`n=== $Message ===" -ForegroundColor Cyan
}

function Assert-True {
    param([Parameter(Mandatory)][bool]$Condition, [Parameter(Mandatory)][string]$Message)
    if (-not $Condition) { throw "assertion failed: $Message" }
}

function Invoke-Step {
    param([Parameter(Mandatory)][string]$Name, [Parameter(Mandatory)][scriptblock]$Action)
    $started = Get-Date
    Write-Step $Name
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

function Stop-AppProcesses {
    Get-Process -Name 'PrintPilot Studio' -ErrorAction SilentlyContinue |
        ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
    Start-Sleep -Milliseconds 500
}

function Install-Package {
    param([Parameter(Mandatory)][string]$Installer)
    Stop-AppProcesses
    $process = Start-Process -FilePath $Installer -ArgumentList '/S' -PassThru -WindowStyle Hidden
    $spawned.Add($process)
    if (-not $process.WaitForExit(240000)) {
        Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue
        throw 'установщик не завершился за 4 минуты'
    }
    Assert-True ($process.ExitCode -eq 0) "установщик вернул код $($process.ExitCode)"
    Start-Sleep -Milliseconds 800
}

function Build-Variant {
    param(
        [Parameter(Mandatory)][string]$Version,
        [Parameter(Mandatory)][string]$OverlayPath,
        [Parameter(Mandatory)][string]$Destination
    )

    $overlay = @{
        version = $Version
        bundle  = @{ createUpdaterArtifacts = $true }
        plugins = @{
            updater = @{
                endpoints = @("http://127.0.0.1:$ChannelPort/latest.json")
                # Разрешение http только для локального канала в этой проверке:
                # релизная конфигурация работает исключительно по https.
                dangerousInsecureTransportProtocol = $true
            }
        }
    }
    $overlay | ConvertTo-Json -Depth 8 | Set-Content -Path $OverlayPath -Encoding utf8

    Push-Location $repoRoot
    try {
        & npx --no-install tauri build --config $OverlayPath --bundles nsis
        if ($LASTEXITCODE -ne 0) { throw "tauri build для $Version завершился с кодом $LASTEXITCODE" }
    }
    finally {
        Pop-Location
    }

    $bundleDir = Join-Path $repoRoot 'target\release\bundle\nsis'
    $setup = Get-ChildItem $bundleDir -Filter "*${Version}_x64-setup.exe" | Select-Object -First 1
    Assert-True ([bool]$setup) "не найден установщик $Version в $bundleDir"
    $signature = "$($setup.FullName).sig"
    Assert-True (Test-Path $signature) "не найдена подпись установщика $Version"

    New-Item -ItemType Directory -Path $Destination -Force | Out-Null
    Copy-Item $setup.FullName (Join-Path $Destination 'setup.exe') -Force
    Copy-Item $signature (Join-Path $Destination 'setup.sig') -Force
    Write-Host "собран $Version → $Destination"
}

function Write-UpdateManifest {
    param(
        [Parameter(Mandatory)][string]$Version,
        [Parameter(Mandatory)][string]$InstallerPath,
        [Parameter(Mandatory)][string]$SignaturePath,
        [Parameter(Mandatory)][string]$FileName
    )

    $signature = (Get-Content $SignaturePath -Raw).Trim()
    $encoded = [uri]::EscapeDataString($FileName)
    $manifest = @{
        version  = $Version
        notes    = "- склад катушек с круговыми диаграммами`n- автоматическое обновление с проверкой подписи`n- $MARKER_NOTE"
        pub_date = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
        platforms = @{
            'windows-x86_64' = @{
                signature = $signature
                url       = "http://127.0.0.1:$ChannelPort/$encoded"
            }
        }
    }
    $manifest | ConvertTo-Json -Depth 6 | Set-Content -Path (Join-Path $channelDir 'latest.json') -Encoding utf8
    Copy-Item $InstallerPath (Join-Path $channelDir $FileName) -Force
}

function Start-ChannelServer {
    param([Parameter(Mandatory)][string]$Directory, [Parameter(Mandatory)][int]$Port)

    $job = Start-Job -ArgumentList $Directory, $Port -ScriptBlock {
        param($Dir, $Port)
        $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, $Port)
        $listener.Start()
        try {
            while ($true) {
                $client = $listener.AcceptTcpClient()
                try {
                    $stream = $client.GetStream()
                    $reader = [System.IO.StreamReader]::new($stream, [System.Text.Encoding]::ASCII)
                    $requestLine = $reader.ReadLine()
                    while ($true) {
                        $line = $reader.ReadLine()
                        if ([string]::IsNullOrEmpty($line)) { break }
                    }
                    $path = '/'
                    if ($requestLine -and $requestLine.Split(' ').Length -ge 2) {
                        $path = $requestLine.Split(' ')[1]
                    }
                    $relative = [uri]::UnescapeDataString($path.TrimStart('/'))
                    $file = Join-Path $Dir $relative
                    if ($relative -and (Test-Path $file -PathType Leaf)) {
                        $bytes = [System.IO.File]::ReadAllBytes($file)
                        $header = "HTTP/1.1 200 OK`r`nContent-Type: application/octet-stream`r`nContent-Length: $($bytes.Length)`r`nConnection: close`r`n`r`n"
                        $headerBytes = [System.Text.Encoding]::ASCII.GetBytes($header)
                        $stream.Write($headerBytes, 0, $headerBytes.Length)
                        $stream.Write($bytes, 0, $bytes.Length)
                    }
                    else {
                        $header = "HTTP/1.1 404 Not Found`r`nContent-Length: 0`r`nConnection: close`r`n`r`n"
                        $headerBytes = [System.Text.Encoding]::ASCII.GetBytes($header)
                        $stream.Write($headerBytes, 0, $headerBytes.Length)
                    }
                    $stream.Flush()
                }
                catch { }
                finally { $client.Close() }
            }
        }
        finally { $listener.Stop() }
    }
    $spawned.Add($job)
    return $job
}

function Start-IsolatedApp {
    param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$BootstrapFile)

    Stop-AppProcesses
    if (Test-Path $BootstrapFile) { Remove-Item $BootstrapFile -Force }

    $stdout = Join-Path $WorkDir 'app.out.log'
    $stderr = Join-Path $WorkDir 'app.err.log'

    $previousData = $env:PRINTPILOT_DATA_DIR
    $previousBootstrap = $env:PRINTPILOT_BOOTSTRAP_FILE
    $previousDebug = $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS
    $previousLog = $env:PRINTPILOT_LOG
    $env:PRINTPILOT_DATA_DIR = $dataDir
    $env:PRINTPILOT_BOOTSTRAP_FILE = $BootstrapFile
    $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$DevToolsPort"
    # Подробный журнал нужен, чтобы при сбое обновления было видно, на каком шаге
    # плагин остановился (проверка манифеста, загрузка, подпись).
    $env:PRINTPILOT_LOG = 'info,tauri_plugin_updater=debug'
    try {
        # Вывод приложения сохраняется: без него причина отказа не видна.
        $process = Start-Process -FilePath $Exe -PassThru `
            -RedirectStandardOutput $stdout -RedirectStandardError $stderr
        $spawned.Add($process)
    }
    finally {
        $env:PRINTPILOT_DATA_DIR = $previousData
        $env:PRINTPILOT_BOOTSTRAP_FILE = $previousBootstrap
        $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $previousDebug
        $env:PRINTPILOT_LOG = $previousLog
    }

    $deadline = (Get-Date).AddSeconds(60)
    while ((Get-Date) -lt $deadline) {
        if ($process.HasExited) {
            $diagnostics = @(
                (Get-Content $stderr -Raw -ErrorAction SilentlyContinue),
                (Get-Content $stdout -Raw -ErrorAction SilentlyContinue)
            ) | Where-Object { $_ } | ForEach-Object { $_.Trim() } | Select-Object -First 1
            throw "приложение завершилось с кодом $($process.ExitCode): $diagnostics"
        }
        if ((Test-Path $BootstrapFile) -and (Get-Item $BootstrapFile).Length -gt 0) {
            try {
                $payload = Get-Content $BootstrapFile -Raw | ConvertFrom-Json
                if ($payload.base_url -and $payload.session_token) {
                    return [pscustomobject]@{
                        Process = $process
                        BaseUrl = [string]$payload.base_url
                        Token   = [string]$payload.session_token
                    }
                }
            }
            catch { }
        }
        Start-Sleep -Milliseconds 200
    }
    throw 'ядро не сообщило адрес API'
}

function Invoke-Api {
    param(
        [Parameter(Mandatory)][string]$BaseUrl,
        [Parameter(Mandatory)][string]$Token,
        [Parameter(Mandatory)][string]$Path,
        [string]$Method = 'GET',
        $Body
    )
    $headers = @{ 'x-pp-session' = $Token }
    if ($null -ne $Body) {
        return Invoke-RestMethod -Method $Method -Uri "$BaseUrl$Path" -Headers $headers `
            -ContentType 'application/json' -Body ($Body | ConvertTo-Json -Depth 5) -TimeoutSec 15
    }
    return Invoke-RestMethod -Method $Method -Uri "$BaseUrl$Path" -Headers $headers -TimeoutSec 15
}

try {
    $env:TAURI_SIGNING_PRIVATE_KEY = Get-Content $privateKey -Raw
    $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = Get-Content $passwordFile -Raw

    $oldDir = Join-Path $WorkDir 'old'
    $newDir = Join-Path $WorkDir 'new'

    if (-not $SkipBuild) {
        Invoke-Step "сборка версии-«близнеца» $OLD_VERSION (локальный канал)" {
            Build-Variant -Version $OLD_VERSION -OverlayPath (Join-Path $WorkDir 'overlay-old.json') `
                -Destination $oldDir
        }
        Invoke-Step "сборка версии-«близнеца» $NEW_VERSION (локальный канал)" {
            Build-Variant -Version $NEW_VERSION -OverlayPath (Join-Path $WorkDir 'overlay-new.json') `
                -Destination $newDir
        }
    }

    $oldSetup = Join-Path $oldDir 'setup.exe'
    $newSetup = Join-Path $newDir 'setup.exe'
    $newSignature = Join-Path $newDir 'setup.sig'
    Assert-True (Test-Path $oldSetup) "нет установщика старой версии: $oldSetup"
    Assert-True (Test-Path $newSetup) "нет установщика новой версии: $newSetup"

    Invoke-Step "установка старой версии ($OLD_VERSION)" {
        Install-Package -Installer $oldSetup
        $info = (Get-Item $installedExe).VersionInfo
        Assert-True ($info.FileVersion -eq $OLD_VERSION) "установлена версия $($info.FileVersion), ожидалась $OLD_VERSION"
    }

    $channelJob = $null
    $app = $null
    try {
        Invoke-Step 'запуск с изолированным каталогом данных' {
            $script:app = Start-IsolatedApp -Exe $installedExe -BootstrapFile $bootstrap
            $system = Invoke-Api -BaseUrl $app.BaseUrl -Token $app.Token -Path '/api/v1/meta/system'
            Assert-True ($system.app_version -eq $OLD_VERSION) "ядро сообщает версию $($system.app_version)"
        }

        Invoke-Step 'подготовка данных, которые должны пережить обновление' {
            Invoke-Api -BaseUrl $app.BaseUrl -Token $app.Token -Path '/api/v1/settings' `
                -Method 'PATCH' -Body @{ theme = 'dark'; locale = 'en' } | Out-Null
            $spools = @(
                @{
                    manufacturer = 'Bambu Lab'; name = 'PLA Basic'; material = 'pla'
                    color_hex = '#FF8A00'; color_name = 'Orange'
                    nominal_weight_g = 1000; remaining_weight_g = 640
                    purchase_cost = @{ amount_minor = 2490; currency = 'rub' }
                    note = $MARKER_NOTE
                },
                @{
                    manufacturer = 'eSUN'; name = 'PETG Solid'; material = 'petg'
                    color_hex = '#2F7FD8'; color_name = 'Blue'
                    nominal_weight_g = 1000; remaining_weight_g = 120
                    purchase_cost = $null
                    note = $null
                }
            )
            foreach ($spool in $spools) {
                Invoke-Api -BaseUrl $app.BaseUrl -Token $app.Token -Path '/api/v1/spools' -Method 'POST' -Body $spool | Out-Null
            }
            $list = Invoke-Api -BaseUrl $app.BaseUrl -Token $app.Token -Path '/api/v1/spools'
            Assert-True ($list.summary.count -eq 2) "в складе должно быть 2 катушки, найдено $($list.summary.count)"
            Assert-True ($list.summary.remaining_total_g -eq 760) 'сводный остаток должен быть 760 г'
        }

        Invoke-Step 'запуск локального канала обновлений' {
            Write-UpdateManifest -Version $NEW_VERSION -InstallerPath $newSetup `
                -SignaturePath $newSignature -FileName 'PrintPilot Studio_update_x64-setup.exe'
            $script:channelJob = Start-ChannelServer -Directory $channelDir -Port $ChannelPort
            Start-Sleep -Milliseconds 600
            $manifest = Invoke-WebRequest -Uri "http://127.0.0.1:$ChannelPort/latest.json" -UseBasicParsing
            Assert-True ($manifest.StatusCode -eq 200) 'манифест обновления недоступен'
        }

        Invoke-Step 'чужая подпись отклоняется' {
            # Портим подпись в манифесте: установщик при этом настоящий,
            # поэтому единственная причина отказа — несовпадение подписи.
            $manifestPath = Join-Path $channelDir 'latest.json'
            $manifest = Get-Content $manifestPath -Raw | ConvertFrom-Json
            $signature = [string]$manifest.platforms.'windows-x86_64'.signature
            $index = [int]($signature.Length / 2)
            $replacement = if ($signature[$index] -eq 'A') { 'B' } else { 'A' }
            $broken = $signature.Substring(0, $index) + $replacement +
                $signature.Substring($index + 1)
            $manifest.platforms.'windows-x86_64'.signature = $broken
            if ($manifest.platforms.PSObject.Properties.Name -contains 'windows-x86_64-nsis') {
                $manifest.platforms.'windows-x86_64-nsis'.signature = $broken
            }
            $manifest | ConvertTo-Json -Depth 6 | Set-Content -Path $manifestPath -Encoding utf8

            $socket = Connect-AppPage -Port $DevToolsPort
            try {
                $null = Invoke-Js -Socket $socket -Expression "location.hash = '#/settings'; true"
                Start-Sleep -Seconds 1
                $checked = Invoke-Js -Socket $socket -Expression @'
(() => {
  const byText = (text) => [...document.querySelectorAll('button')]
    .find((element) => element.textContent.trim().toLowerCase() === text);
  const check = byText('проверить обновления') || byText('check for updates');
  if (!check) return false;
  check.click();
  return true;
})()
'@
                Assert-True ([bool]$checked) 'кнопка проверки не найдена'

                $installClicked = Wait-Js -Socket $socket -Expression @'
(() => {
  const byText = (text) => [...document.querySelectorAll('button')]
    .find((element) => element.textContent.trim().toLowerCase() === text);
  const install = byText('скачать и установить') || byText('download and install');
  if (!install) return false;
  install.click();
  return true;
})()
'@ -TimeoutSeconds 40
                Assert-True ([bool]$installClicked) 'предложение установить испорченное обновление не появилось'

                $rejected = Wait-Js -Socket $socket -Expression @'
(() => {
  const text = document.body.textContent.toLowerCase();
  return text.includes('подпис') || text.includes('signature');
})()
'@ -TimeoutSeconds 60
                Assert-True ([bool]$rejected) 'интерфейс не сообщил об ошибке подписи'
            }
            finally {
                try { $socket.Dispose() } catch { }
            }

            # Установщик не должен запуститься: версия на диске остаётся прежней.
            Start-Sleep -Seconds 2
            $exeVersion = (Get-Item $installedExe).VersionInfo.FileVersion
            Assert-True ($exeVersion -eq $OLD_VERSION) `
                "после отказа по подписи установилась версия $exeVersion"

            # Возвращаем корректный манифест для следующего шага.
            Write-UpdateManifest -Version $NEW_VERSION -InstallerPath $newSetup `
                -SignaturePath $newSignature -FileName 'PrintPilot Studio_update_x64-setup.exe'
        }

        Invoke-Step 'обновление через интерфейс' {
            $socket = Connect-AppPage -Port $DevToolsPort
            try {
                # Перезагружаем страницу: после намеренно отклонённой подписи
                # состояние обновления в интерфейсе нужно начать заново.
                $null = Invoke-Js -Socket $socket -Expression 'location.reload(); true'
                Start-Sleep -Seconds 3
                $null = Invoke-Js -Socket $socket -Expression "location.hash = '#/settings'; true"
                $opened = Wait-Js -Socket $socket -Expression `
                    "[...document.querySelectorAll('h2')].some((node) => node.textContent.includes('Обновления') || node.textContent.includes('Updates'))" `
                    -TimeoutSeconds 20
                Assert-True $opened 'не удалось открыть раздел настроек'

                $clicked = Invoke-Js -Socket $socket -Expression @'
(() => {
  const byText = (text) => [...document.querySelectorAll('button')]
    .find((element) => element.textContent.trim().toLowerCase() === text);
  const check = byText('проверить обновления') || byText('check for updates');
  if (!check) return false;
  check.click();
  return true;
})()
'@
                Assert-True ([bool]$clicked) 'кнопка «Проверить обновления» не найдена'

                $found = Wait-Js -Socket $socket -Expression `
                    "document.body.textContent.includes('$NEW_VERSION')" -TimeoutSeconds 40
                Assert-True $found "интерфейс не увидел версию $NEW_VERSION"

                $install = Invoke-Js -Socket $socket -Expression @'
(() => {
  const byText = (text) => [...document.querySelectorAll('button')]
    .find((element) => element.textContent.trim().toLowerCase() === text);
  const target = byText('скачать и установить') || byText('download and install');
  if (!target) return false;
  target.click();
  return true;
})()
'@
                Assert-True ([bool]$install) 'кнопка установки не найдена'

                # Показываем, что интерфейс делает после нажатия: загрузка,
                # проверка подписи или ошибка с текстом. Оболочка закрывает
                # вебвью перед установкой, поэтому обрыв связи здесь ожидаем.
                Start-Sleep -Seconds 3
                try {
                    $uiState = Invoke-Js -Socket $socket -Expression `
                        "document.body.textContent.replace(/\s+/g, ' ').slice(0, 400)"
                    Write-Host "состояние интерфейса после установки: $uiState"
                }
                catch {
                    Write-Host 'вебвью закрылось — установщик забирает управление'
                }
            }
            finally {
                try { $socket.Dispose() } catch { }
            }
        }

        Invoke-Step 'приложение перезапустилось на новой версии' {
            # Установщик закрывает старое окно, ставит файлы и запускает новое.
            # Версию релиза определяет файл установки (её же сравнивает updater),
            # а версия ядра берётся из Cargo и в этой проверке не меняется —
            # поэтому признак успеха именно FileVersion установленного exe.
            $deadline = (Get-Date).AddSeconds(210)
            $previousToken = $app.Token
            $restarted = $null
            $lastSeen = ''
            while ((Get-Date) -lt $deadline) {
                Start-Sleep -Seconds 2
                $exeVersion = (Get-Item $installedExe).VersionInfo.FileVersion
                if ($exeVersion -ne $NEW_VERSION) { continue }
                if (-not (Test-Path $bootstrap)) { continue }
                try {
                    $payload = Get-Content $bootstrap -Raw | ConvertFrom-Json
                }
                catch { continue }
                if (-not $payload.base_url -or -not $payload.session_token) { continue }
                if ([string]$payload.session_token -eq $previousToken) { continue }
                try {
                    $system = Invoke-RestMethod -Uri "$($payload.base_url)/api/v1/meta/system" `
                        -Headers @{ 'x-pp-session' = [string]$payload.session_token } -TimeoutSec 5
                }
                catch { continue }

                $lastSeen = [string]$system.app_version
                $restarted = [pscustomobject]@{
                    BaseUrl = [string]$payload.base_url
                    Token   = [string]$payload.session_token
                    Version = $exeVersion
                }
                break
            }

            # Не всякая конфигурация NSIS перезапускает приложение сама:
            # если файл на диске уже новый — поднимаем его вручную.
            if (-not $restarted) {
                $exeVersion = (Get-Item $installedExe).VersionInfo.FileVersion
                if ($exeVersion -eq $NEW_VERSION) {
                    Start-Sleep -Seconds 3
                    Write-Host 'установщик не перезапустил приложение — запускаем вручную'
                    $relaunched = Start-IsolatedApp -Exe $installedExe -BootstrapFile $bootstrap
                    Start-Sleep -Seconds 2
                    $system = Invoke-Api -BaseUrl $relaunched.BaseUrl -Token $relaunched.Token `
                        -Path '/api/v1/meta/system'
                    $lastSeen = [string]$system.app_version
                    $restarted = [pscustomobject]@{
                        BaseUrl = $relaunched.BaseUrl
                        Token   = $relaunched.Token
                        Version = $exeVersion
                    }
                }
            }

            if (-not $restarted) {
                $logFile = Get-ChildItem "$dataDir\logs\*.log" -ErrorAction SilentlyContinue |
                    Sort-Object LastWriteTime | Select-Object -Last 1
                if ($logFile) {
                    Write-Host '--- журнал приложения (последние строки обновления) ---'
                    Select-String -Path $logFile.FullName -Pattern 'updater|update' |
                        Select-Object -Last 15 | ForEach-Object { Write-Host $_.Line }
                }
            }

            Assert-True ([bool]$restarted) 'приложение не перезапустилось после установки'
            $exeInfo = (Get-Item $installedExe).VersionInfo
            Assert-True ($exeInfo.FileVersion -eq $NEW_VERSION) `
                "установленный файл версии $($exeInfo.FileVersion), ожидалась $NEW_VERSION"
            Write-Host "установлена версия $($exeInfo.FileVersion); ядро сообщает $lastSeen"

            $script:app = [pscustomobject]@{
                Process = (Get-Process -Name 'PrintPilot Studio' -ErrorAction SilentlyContinue | Select-Object -First 1)
                BaseUrl = $restarted.BaseUrl
                Token   = $restarted.Token
            }
        }

        Invoke-Step 'данные сохранились после обновления' {
            $list = Invoke-Api -BaseUrl $app.BaseUrl -Token $app.Token -Path '/api/v1/spools'
            Assert-True ($list.summary.count -eq 2) "катушек после обновления: $($list.summary.count)"
            Assert-True ($list.summary.remaining_total_g -eq 760) 'остаток изменился после обновления'

            $names = @($list.items | ForEach-Object { $_.name } | Sort-Object)
            Assert-True ($names -contains 'PLA Basic' -and $names -contains 'PETG Solid') 'наименования катушек не сохранились'
            $note = @($list.items | Where-Object { $_.name -eq 'PLA Basic' })[0].note
            Assert-True ($note -eq $MARKER_NOTE) "примечание катушки не сохранилось: $note"

            $settings = Invoke-Api -BaseUrl $app.BaseUrl -Token $app.Token -Path '/api/v1/settings'
            Assert-True ($settings.values.theme -eq 'dark') 'тема не сохранилась'
            Assert-True ($settings.values.locale -eq 'en') 'язык не сохранился'

            $health = Invoke-Api -BaseUrl $app.BaseUrl -Token $app.Token -Path '/api/v1/meta/health'
            Assert-True ($health.db.migrations_applied -ge 2) 'миграции должны быть применены'
            Assert-True ($health.db.path.StartsWith($dataDir, [StringComparison]::OrdinalIgnoreCase)) `
                "приложение работало не с временной базой: $($health.db.path)"
        }

        Invoke-Step 'ярлык и запись установки на месте' {
            $startMenu = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\PrintPilot Studio\PrintPilot Studio.lnk'
            Assert-True (Test-Path $startMenu) 'ярлык в меню «Пуск» пропал после обновления'
            $shell = New-Object -ComObject WScript.Shell
            $shortcut = $shell.CreateShortcut($startMenu)
            Assert-True ($shortcut.TargetPath -eq $installedExe) "ярлык указывает на $($shortcut.TargetPath)"
        }
    }
    finally {
        Stop-AppProcesses
        if ($channelJob) {
            Stop-Job -Job $channelJob -ErrorAction SilentlyContinue
            Remove-Job -Job $channelJob -Force -ErrorAction SilentlyContinue
        }
    }
}
finally {
    foreach ($child in $spawned) {
        try {
            if ($child -and $child.PSObject.Properties.Name -contains 'HasExited' -and -not $child.HasExited) {
                Stop-Process -Id $child.Id -Force -ErrorAction SilentlyContinue
            }
        }
        catch { }
    }
    Stop-AppProcesses
    Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY -ErrorAction SilentlyContinue
    Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue

    if ($RestoreInstaller -and (Test-Path $RestoreInstaller)) {
        Write-Step 'возврат установленной версии из релиза'
        Install-Package -Installer (Resolve-Path $RestoreInstaller).Path
        $restored = (Get-Item $installedExe).VersionInfo.FileVersion
        Write-Host "установлена версия $restored"
    }

    if (-not $KeepWorkDir) {
        Remove-Item $WorkDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    else {
        Write-Host "временный каталог сохранён: $WorkDir"
    }

    Write-Host "`n=== Итог ===" -ForegroundColor White
    $results | Format-Table -AutoSize | Out-String | Write-Host
    $failed = @($results | Where-Object { $_.Status -eq 'FAIL' })
    if ($failed.Count -gt 0) {
        Write-Host "Провалено шагов: $($failed.Count)" -ForegroundColor Red
        $script:exitCode = 1
    }
    else {
        $total = 0
        if ($results.Count -gt 0) {
            $total = [math]::Round((($results | Measure-Object -Property Seconds -Sum).Sum), 1)
        }
        Write-Host "Полный цикл обновления проверен за $total s" -ForegroundColor Green
        $script:exitCode = 0
    }
}

# Код возврата выставляется после finally: так исключение из основного блока
# не теряется за вызовом exit внутри finally.
exit $script:exitCode
