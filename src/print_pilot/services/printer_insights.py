"""Read-only printer insights: bed mesh, temperature history and camera snapshot.

Honesty rules (AGENTS.md §1.4): nothing is invented. When a printer does not
expose a data source, the result says so explicitly with a reason.

* Bed mesh   - Moonraker/Klipper only (`bed_mesh` object). Bambu P1S does not
               publish its levelling map over MQTT.
* History    - in-memory ring buffer filled by real telemetry polls; it is
               lost on restart and says so via `since`.
* Camera     - Moonraker webcam snapshot proxied through the backend.
               Bambu P1S streams RTSPS, which browsers cannot render.
"""

from __future__ import annotations

import threading
import urllib.request
from collections import deque
from datetime import datetime, timezone
from typing import Any, Deque, Dict, List, Optional, Tuple
from urllib.parse import urlsplit

from print_pilot.core.models import Printer
from print_pilot.services.telemetry_service import (
    _fetch_json,
    _get_isolated_opener,
    validate_printer_target,
)

HISTORY_LIMIT = 720  # ~1 hour at one sample per 5 s
SNAPSHOT_LIMIT_BYTES = 5 * 1024 * 1024

_history: Dict[int, Deque[Dict[str, Any]]] = {}
_history_lock = threading.Lock()


# --------------------------------------------------------------------------
# Temperature history
# --------------------------------------------------------------------------
def record_temperatures(printer: Printer) -> None:
    """Stores one real sample. Offline printers or missing readings are skipped."""
    if printer.id is None or not printer.is_online:
        return
    if printer.hotend_temp is None and printer.bed_temp is None:
        return
    sample = {
        "t": datetime.now(timezone.utc).isoformat(),
        "hotend": printer.hotend_temp,
        "hotend_target": printer.target_hotend_temp,
        "bed": printer.bed_temp,
        "bed_target": printer.target_bed_temp,
    }
    with _history_lock:
        _history.setdefault(printer.id, deque(maxlen=HISTORY_LIMIT)).append(sample)


def get_temperature_history(printer_id: int) -> Dict[str, Any]:
    with _history_lock:
        samples = list(_history.get(printer_id, ()))
    return {
        "printer_id": printer_id,
        "source": "TELEMETRY",
        "samples": samples,
        "since": samples[0]["t"] if samples else None,
        "note": "История хранится в памяти и сбрасывается при перезапуске.",
    }


def clear_history(printer_id: Optional[int] = None) -> None:
    with _history_lock:
        if printer_id is None:
            _history.clear()
        else:
            _history.pop(printer_id, None)


# --------------------------------------------------------------------------
# Bed mesh
# --------------------------------------------------------------------------
def _unavailable(reason: str) -> Dict[str, Any]:
    return {"available": False, "reason": reason}


def _base_url(printer: Printer) -> Tuple[str, Dict[str, str]]:
    port = printer.port or 7125
    host = validate_printer_target(printer.ip_address or "", port)
    headers = {"X-Api-Key": printer.api_key} if printer.api_key else {}
    return f"http://{host}:{port}", headers


def parse_bed_mesh(status: Dict[str, Any]) -> Dict[str, Any]:
    """Normalises Klipper's `bed_mesh` status object."""
    mesh = status.get("bed_mesh") or {}
    matrix = mesh.get("probed_matrix") or mesh.get("mesh_matrix") or []
    rows = [[float(v) for v in row] for row in matrix if row]
    if not rows or not any(any(v != 0.0 for v in row) for row in rows):
        return _unavailable("Карта высот не построена. Выполните BED_MESH_CALIBRATE на принтере.")
    flat = [v for row in rows for v in row]
    return {
        "available": True,
        "source": "TELEMETRY_KLIPPER",
        "profile": mesh.get("profile_name") or None,
        "profiles": sorted((mesh.get("profiles") or {}).keys()),
        "matrix": rows,
        "mesh_min": mesh.get("mesh_min") or [None, None],
        "mesh_max": mesh.get("mesh_max") or [None, None],
        "stats": {
            "min": round(min(flat), 4),
            "max": round(max(flat), 4),
            "range": round(max(flat) - min(flat), 4),
            "mean": round(sum(flat) / len(flat), 4),
        },
        "unit": "mm",
    }


def fetch_bed_mesh(printer: Printer) -> Dict[str, Any]:
    conn = (printer.connection_type or "offline").lower()
    if conn in ("bambu_local", "bambu", "bambu_cloud"):
        return _unavailable("Bambu Lab не передаёт карту высот стола по MQTT.")
    if conn == "octoprint":
        return _unavailable("OctoPrint не отдаёт карту стола без плагина Bed Visualizer.")
    if conn != "moonraker" or not printer.ip_address:
        return _unavailable("Станок без сетевого модуля: карта стола недоступна.")
    base, headers = _base_url(printer)
    data = _fetch_json(f"{base}/printer/objects/query?bed_mesh", headers=headers, timeout=4.0)
    return parse_bed_mesh(data.get("result", {}).get("status", {}))


# --------------------------------------------------------------------------
# Camera
# --------------------------------------------------------------------------
def camera_info(printer: Printer) -> Dict[str, Any]:
    conn = (printer.connection_type or "offline").lower()
    if conn in ("bambu_local", "bambu", "bambu_cloud"):
        return _unavailable("Камера Bambu отдаёт RTSPS-поток, который браузер не воспроизводит.")
    if conn != "moonraker" or not printer.ip_address:
        return _unavailable("Камера доступна только для Moonraker.")
    return {"available": True, "source": "MOONRAKER_WEBCAM"}


def fetch_camera_snapshot(printer: Printer) -> Tuple[bytes, str]:
    """Returns (bytes, content_type) of the first Moonraker webcam snapshot."""
    if camera_info(printer)["available"] is not True:
        raise LookupError("Камера недоступна")
    base, headers = _base_url(printer)
    cams = _fetch_json(f"{base}/server/webcams/list", headers=headers, timeout=4.0)
    webcams: List[Dict[str, Any]] = cams.get("result", {}).get("webcams", [])
    snapshot = next((c.get("snapshot_url") for c in webcams if c.get("enabled", True) and c.get("snapshot_url")), None)
    if not snapshot:
        raise LookupError("В Moonraker не настроена веб-камера")

    parts = urlsplit(snapshot)
    if parts.scheme or parts.netloc:
        # Absolute URL: must stay on the printer's own host to avoid SSRF.
        if (parts.hostname or "").lower() != (printer.ip_address or "").split(":")[0].lower():
            raise LookupError("Адрес камеры вне хоста принтера")
        url = snapshot
    else:
        url = f"{base}{snapshot if snapshot.startswith('/') else '/' + snapshot}"
    if urlsplit(url).scheme not in ("http", "https"):
        raise LookupError("Недопустимая схема адреса камеры")

    request = urllib.request.Request(url, headers={"User-Agent": "PrintPilot-Camera/0.1", **headers})
    with _get_isolated_opener().open(request, timeout=5.0) as response:
        content_type = response.headers.get_content_type()
        if not content_type.startswith("image/"):
            raise LookupError("Камера вернула не изображение")
        body = response.read(SNAPSHOT_LIMIT_BYTES + 1)
    if len(body) > SNAPSHOT_LIMIT_BYTES:
        raise LookupError("Снимок камеры слишком большой")
    return body, content_type
