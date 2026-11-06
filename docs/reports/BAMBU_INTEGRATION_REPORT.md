# Bambu Lab P1S + AMS Integration Report — PrintPilot Studio v0.4.2

## 1. Executive Summary & Objective

In PrintPilot Studio v0.4.2, complete native hardware integration for **Bambu Lab P1S** and the **AMS (Automatic Material System)** 4-slot unit has been implemented.

A critical design requirement was **zero disruption to standard Bambu ecosystem operations**:
- **Bambu Handy** and **Bambu Cloud** remain 100% active and functional.
- The user is **never instructed to activate "LAN Only Mode"**.
- PrintPilot Studio connects locally via secure MQTT over TLS on port `8883` using standard device credentials (`bblp` + 8-character device Access Code).
- **Physical printer data integrity is guaranteed**: existing printer hours (e.g. 1000+ hours) are never overwritten by synthetic demo placeholders (140.0h).
- Real hardware telemetry (`[ТЕЛЕМЕТРИЯ P1S]`) is strictly segregated from manual tracking (`[РУЧНОЙ УЧЁТ]`).

---

## 2. Architecture & Communication Protocol

```
+-------------------------------------------------------------+
|                     Bambu Lab P1S                           |
|  - Standard Cloud Mode Active                               |
|  - Embedded MQTT Broker (Port 8883, TLS, Username: bblp)     |
+------------------------------+------------------------------+
                               |
                   Local LAN (TLS v1.2/v1.3)
                   Port 8883, Cert verify: None
                               |
                               v
+-------------------------------------------------------------+
|             PrintPilot Studio (bambu_client.py)             |
|  - SSRF Guard: Private IPv4 & .local / .lan validation      |
|  - BambuLiveClient: Resilient auto-reconnect loop           |
|  - Subscribes to: device/{serial}/report                    |
|  - Queries on demand: device/{serial}/request (pushall)     |
+------------------------------+------------------------------+
                               |
                               v
+-------------------------------------------------------------+
|             BambuService & SQLite Persistence               |
|  - Decodes real-time nozzle/bed temperatures & targets      |
|  - Parses AMS Trays (A1-A4): color hex, material, remain %  |
|  - Active tray tracking: tray_now                           |
|  - Updates SQLite database safely (WAL mode, busy_timeout)  |
+-------------------------------------------------------------+
```

---

## 3. Implementation Details

### 3.1. SSRF Protection & Security Boundaries
Before opening any network socket or MQTT connection, the destination host is validated against strict private network ranges:
- **Permitted**: `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `127.0.0.1`, `*.local`, `*.lan`.
- **Blocked**: Link-local/Cloud metadata (`169.254.169.254`), public WAN IP addresses, external domains (`example.com`).
- **Secret Handling**: Access codes are stored securely in SQLite and never logged or exposed in client responses (masked in frontend inputs).

### 3.2. BambuLiveClient & Connection Lifecycle
- Built on `paho-mqtt >= 2.0.0` with TLS support.
- Automatically handles MQTT protocol v3.1.1, TLS client context creation, and background thread execution.
- Exponential backoff reconnection strategy (2s initial, doubling up to 30s maximum) ensures that network hiccups or printer reboots do not crash the service.
- Dispatches `pushall` payload upon connection to prime the telemetry cache immediately.

### 3.3. AMS 4-Tray Decoding (`parse_ams_trays`)
Decodes full telemetry arrays:
- **Slot Label**: `A1` to `A4` for primary AMS, `B1`–`B4` for multi-AMS stacks.
- **Color**: RGBA 8-character hex strings (`00AE42FF`) normalized to standard `#00ae42`.
- **Material**: Decodes `tray_type` (`PLA`, `PETG`, `PLA-CF`, `ABS`, `TPU`, etc.).
- **Sub-Brand**: Preserves vendor-specific names (e.g. `Bambu PLA Basic`, `eSUN PETG`).
- **Remaining Percentage**: Accurately tracks `remain` (0–100%).
- **Active Feeding Tray**: Compares tray index with `tray_now` to signal which tray is currently engaged in the extruder path.

---

## 4. Verification & Testing Evidence

All tests pass without failures:
- `tests/test_bambu_p1s_integration.py`:
  - `test_ssrf_safe_local_host`: Confirms private IP allowance and link-local/public IP rejection.
  - `test_parse_ams_trays_full_report`: Validates decoding of realistic 4-tray Bambu MQTT telemetry.
  - `test_parse_ams_empty_or_offline_payload`: Ensures resilience against truncated payloads.
  - `test_bambu_connection_probe_success`: Validates synchronous probe handshake.
  - `test_api_bambu_test_connection_endpoint`: Tests `/api/v1/printers/{id}/test-connection` endpoint.
  - `test_bambu_service_ams_tray_endpoint`: Tests `/api/v1/printers/{id}/bambu/ams` endpoint with warehouse spool correlation.
- **CDP Visual Verification**: Fleet Hub Gate 5 renders 4 dynamic AMS slots cleanly in both dark and light modes with zero console errors.

---

## 5. User Instructions for Connecting Bambu Lab P1S

1. Turn on Bambu Lab P1S and ensure it is connected to your local Wi-Fi network (standard Cloud mode).
2. On the P1S physical display, navigate to **Settings -> WLAN -> IP Address** and note the IP (e.g. `192.168.1.150`).
3. Under **Settings -> WLAN -> Access Code**, note the 8-character code.
4. In PrintPilot Studio, navigate to **Fleet Hub -> Настроить IP** on your Bambu printer card:
   - Select **Bambu Lab P1S / X1C / A1 (Локальный MQTT TLS)**.
   - Enter your printer's LAN IP address.
   - Enter port `8883`.
   - Enter your 8-character Access Code.
   - (Optional) Enter your serial number (starts with `01P00A...`).
5. Click **Проверить подключение** — upon receiving green confirmation, click **Сохранить**.
6. The printer will immediately report live temperatures and AMS tray levels. Bambu Handy continues working simultaneously.
