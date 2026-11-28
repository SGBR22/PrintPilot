# Помощники Chrome DevTools Protocol для проверки интерфейса и обновления.
#
# Подключается через `. scripts/lib/cdp.ps1`. Используется там, где нужно
# нажать кнопку в вебвью и дождаться результата без ручных действий:
# у установленного приложения включён remote debugging WebView2
# (переменная WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS).

Set-StrictMode -Version Latest

function Wait-Http {
    param([Parameter(Mandatory)][string]$Url, [int]$TimeoutSeconds = 60)
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        try {
            $response = Invoke-WebRequest -Uri $Url -TimeoutSec 3 -UseBasicParsing
            if ($response.StatusCode -ge 200 -and $response.StatusCode -lt 500) { return $true }
        }
        catch { }
        Start-Sleep -Milliseconds 300
    }
    return $false
}

function Connect-Cdp {
    param([Parameter(Mandatory)][string]$Url)
    $socket = [System.Net.WebSockets.ClientWebSocket]::new()
    # $null = ... обязательно: иначе PowerShell выведет VoidTaskResult в поток
    # результата и функция вернёт массив вместо сокета.
    $null = $socket.ConnectAsync([uri]$Url, [Threading.CancellationToken]::None).GetAwaiter().GetResult()
    return $socket
}

function Receive-Cdp {
    param([Parameter(Mandatory)][System.Net.WebSockets.ClientWebSocket]$Socket)
    $buffer = New-Object byte[] 262144
    $builder = [System.Text.StringBuilder]::new()
    do {
        $segment = [ArraySegment[byte]]::new($buffer)
        $cancel = [Threading.CancellationTokenSource]::new(30000)
        try {
            $result = $Socket.ReceiveAsync($segment, $cancel.Token).GetAwaiter().GetResult()
        }
        catch [System.OperationCanceledException] {
            throw 'CDP: ответ не получен за 30 секунд'
        }
        finally {
            $cancel.Dispose()
        }
        if ($result.MessageType -eq [System.Net.WebSockets.WebSocketMessageType]::Close) {
            throw 'CDP: соединение закрыто'
        }
        $builder.Append([System.Text.Encoding]::UTF8.GetString($buffer, 0, $result.Count)) | Out-Null
    } while (-not $result.EndOfMessage)
    return $builder.ToString()
}

$script:cdpId = 0

function Invoke-Cdp {
    param(
        [Parameter(Mandatory)][System.Net.WebSockets.ClientWebSocket]$Socket,
        [Parameter(Mandatory)][string]$Method,
        $Params = @{}
    )
    $script:cdpId++
    $payload = @{ id = $script:cdpId; method = $Method; params = $Params } |
        ConvertTo-Json -Depth 12 -Compress
    $bytes = [System.Text.Encoding]::UTF8.GetBytes($payload)
    $null = $Socket.SendAsync([ArraySegment[byte]]::new($bytes), 'Text', $true,
        [Threading.CancellationToken]::None).GetAwaiter().GetResult()

    while ($true) {
        $message = Receive-Cdp -Socket $Socket | ConvertFrom-Json
        if ($message.PSObject.Properties.Name -contains 'id' -and $message.id -eq $script:cdpId) {
            if ($message.PSObject.Properties.Name -contains 'error') {
                throw "CDP ${Method}: $($message.error.message)"
            }
            return $message.result
        }
    }
}

function Invoke-Js {
    param(
        [Parameter(Mandatory)][System.Net.WebSockets.ClientWebSocket]$Socket,
        [Parameter(Mandatory)][string]$Expression
    )
    $result = Invoke-Cdp -Socket $Socket -Method 'Runtime.evaluate' -Params @{
        expression    = $Expression
        returnByValue = $true
        awaitPromise  = $true
    }
    if ($result.PSObject.Properties.Name -contains 'exceptionDetails') {
        throw "JS: $($result.exceptionDetails.text)"
    }
    $remote = $result.result
    if ($remote -and $remote.PSObject.Properties.Name -contains 'value') { return $remote.value }
    return $null
}

function Wait-Js {
    param(
        [Parameter(Mandatory)][System.Net.WebSockets.ClientWebSocket]$Socket,
        [Parameter(Mandatory)][string]$Expression,
        [int]$TimeoutSeconds = 30
    )
    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        if (Invoke-Js -Socket $Socket -Expression $Expression) { return $true }
        Start-Sleep -Milliseconds 300
    }
    return $false
}

function Save-CdpScreenshot {
    param(
        [Parameter(Mandatory)][System.Net.WebSockets.ClientWebSocket]$Socket,
        [Parameter(Mandatory)][string]$Path
    )
    $result = Invoke-Cdp -Socket $Socket -Method 'Page.captureScreenshot' -Params @{
        format                = 'png'
        captureBeyondViewport = $false
        fromSurface           = $true
    }
    [System.IO.File]::WriteAllBytes($Path, [Convert]::FromBase64String($result.data))
}

# Подключается к единственной странице приложения на порту отладки.
function Connect-AppPage {
    param([Parameter(Mandatory)][int]$Port, [int]$TimeoutSeconds = 40)

    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        try {
            $targets = Invoke-RestMethod -Uri "http://127.0.0.1:$Port/json" -TimeoutSec 5
            $pages = @($targets | Where-Object { $_.type -eq 'page' -and $_.webSocketDebuggerUrl })
            if ($pages.Count -gt 0) {
                $socket = Connect-Cdp -Url $pages[0].webSocketDebuggerUrl
                $null = Invoke-Cdp -Socket $socket -Method 'Runtime.enable'
                return $socket
            }
        }
        catch { }
        Start-Sleep -Milliseconds 500
    }
    throw 'не удалось подключиться к странице приложения через CDP'
}
