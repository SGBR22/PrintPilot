"""Fleet Telemetry Service for Moonraker (Klipper) and OctoPrint.

Provides direct HTTP polling with Zero-Proxy Shield loopback isolation,
extracting hotend/bed temperatures, print progress, job state, and active filename.
"""

from datetime import datetime, timezone
import json
import logging
from typing import Optional, Dict, Any
import urllib.request
import urllib.error

from sqlmodel import Session
from print_pilot.core.models import Printer, utc_now

import ipaddress

logger = logging.getLogger(__name__)


def validate_printer_target(host: str, port: int) -> str:
    """Validates printer host and port against SSRF and returns sanitized host."""
    if not (1 <= port <= 65535):
        raise ValueError("Invalid printer port: must be between 1 and 65535")
    if not host or not str(host).strip():
        raise ValueError("Printer host cannot be empty")
    clean_host = host.split(":", 1)[0].strip("[]").strip()
    try:
        ip = ipaddress.ip_address(clean_host)
        if ip.is_link_local or ip.is_multicast or ip.is_reserved:
            raise ValueError(f"Target address {clean_host} is not allowed for printer connections")
    except ValueError as val_err:
        if "is not allowed" in str(val_err):
            raise
        lower = clean_host.lower()
        if "169.254." in lower or lower in ("metadata.google.internal", "instance-data", "metadata"):
            raise ValueError(f"Target host {clean_host} is not allowed for printer connections")
    return clean_host


def _get_isolated_opener() -> urllib.request.OpenerDirector:
    """Builds a urllib opener bypassing any system or VPN proxy."""
    return urllib.request.build_opener(urllib.request.ProxyHandler({}))


def _fetch_json(
    url: str,
    headers: Optional[Dict[str, str]] = None,
    timeout: float = 4.0,
) -> Dict[str, Any]:
    """Issues an isolated HTTP GET request and decodes the JSON payload."""
    req_headers = {"User-Agent": "PrintPilot-Telemetry/0.3.0"}
    if headers:
        req_headers.update(headers)

    req = urllib.request.Request(url, headers=req_headers, method="GET")
    opener = _get_isolated_opener()
    with opener.open(req, timeout=timeout) as response:
        charset = response.headers.get_content_charset() or "utf-8"
        raw_body = response.read().decode(charset)
        return json.loads(raw_body)


def poll_moonraker(
    host: str,
    port: int = 7125,
    api_key: Optional[str] = None,
    timeout: float = 4.0,
) -> Dict[str, Any]:
    """Polls Moonraker / Klipper API for printer state, temperatures, and job progress.

    Endpoints queried:
      - /server/info -> checks klippy_state == 'ready'
      - /printer/objects/query?print_stats&extruder&heater_bed&display_status
    """
    clean_host = validate_printer_target(host, port)
    headers = {}
    if api_key:
        headers["X-Api-Key"] = api_key

    base_url = f"http://{clean_host}:{port}"

    # 1. Server info check
    server_info_url = f"{base_url}/server/info"
    info_data = _fetch_json(server_info_url, headers=headers, timeout=timeout)
    server_res = info_data.get("result", info_data)
    klippy_state = server_res.get("klippy_state", "unknown")

    if klippy_state != "ready":
        return {
            "online": True,
            "klippy_state": klippy_state,
            "state": "error" if klippy_state in ("error", "shutdown") else "standby",
            "hotend_temp": None,
            "target_hotend_temp": None,
            "bed_temp": None,
            "target_bed_temp": None,
            "progress": 0.0,
            "filename": None,
            "raw": info_data,
        }

    # 2. Query printer objects
    query_url = (
        f"{base_url}/printer/objects/query"
        f"?print_stats&extruder&heater_bed&display_status"
    )
    query_data = _fetch_json(query_url, headers=headers, timeout=timeout)
    status_obj = query_data.get("result", {}).get("status", {})

    # Extruder temperatures
    extruder = status_obj.get("extruder", {})
    hotend_temp = extruder.get("temperature")
    target_hotend = extruder.get("target")

    # Heater bed temperatures
    heater_bed = status_obj.get("heater_bed", {})
    bed_temp = heater_bed.get("temperature")
    target_bed = heater_bed.get("target")

    # Print stats
    print_stats = status_obj.get("print_stats", {})
    raw_state = str(print_stats.get("state", "standby")).lower()
    filename = print_stats.get("filename") or None

    # Display status progress
    display_status = status_obj.get("display_status", {})
    raw_progress = display_status.get("progress")
    if raw_progress is not None:
        # Moonraker progress is 0.0 - 1.0; convert to percentage 0.0 - 100.0
        progress = round(raw_progress * 100.0, 1) if raw_progress <= 1.0 else round(float(raw_progress), 1)
    else:
        progress = 0.0

    # Normalize state
    if raw_state == "printing":
        state = "printing"
    elif raw_state == "paused":
        state = "paused"
    elif raw_state in ("error", "shutdown"):
        state = "error"
    else:
        state = "standby"

    return {
        "online": True,
        "klippy_state": klippy_state,
        "state": state,
        "hotend_temp": round(float(hotend_temp), 1) if hotend_temp is not None else None,
        "target_hotend_temp": round(float(target_hotend), 1) if target_hotend is not None else None,
        "bed_temp": round(float(bed_temp), 1) if bed_temp is not None else None,
        "target_bed_temp": round(float(target_bed), 1) if target_bed is not None else None,
        "progress": progress,
        "filename": filename,
        "raw": query_data,
    }


def poll_octoprint(
    host: str,
    port: int = 80,
    api_key: Optional[str] = None,
    timeout: float = 4.0,
) -> Dict[str, Any]:
    """Polls OctoPrint REST API for printer state, temperatures, and job progress.

    Endpoints queried:
      - /api/printer -> nozzle & bed temperatures, operational state flags
      - /api/job -> print progress (completion) and filename
    """
    clean_host = validate_printer_target(host, port)
    headers = {}
    if api_key:
        headers["X-Api-Key"] = api_key

    base_url = f"http://{clean_host}:{port}"

    # 1. Printer status & temperatures
    printer_url = f"{base_url}/api/printer"
    printer_data = _fetch_json(printer_url, headers=headers, timeout=timeout)

    temp_obj = printer_data.get("temperature", {})
    tool0 = temp_obj.get("tool0", {})
    hotend_temp = tool0.get("actual")
    target_hotend = tool0.get("target")

    bed_obj = temp_obj.get("bed", {})
    bed_temp = bed_obj.get("actual")
    target_bed = bed_obj.get("target")

    state_obj = printer_data.get("state", {})
    flags = state_obj.get("flags", {})
    if flags.get("printing"):
        state = "printing"
    elif flags.get("paused"):
        state = "paused"
    elif flags.get("error"):
        state = "error"
    elif flags.get("ready") or flags.get("operational"):
        state = "standby"
    else:
        state = "offline"

    # 2. Current job progress
    job_url = f"{base_url}/api/job"
    job_data = _fetch_json(job_url, headers=headers, timeout=timeout)

    file_obj = job_data.get("job", {}).get("file", {})
    filename = file_obj.get("name") or None

    raw_completion = job_data.get("progress", {}).get("completion")
    if raw_completion is not None:
        progress = round(float(raw_completion), 1)
    else:
        progress = 0.0

    return {
        "online": True,
        "state": state,
        "hotend_temp": round(float(hotend_temp), 1) if hotend_temp is not None else None,
        "target_hotend_temp": round(float(target_hotend), 1) if target_hotend is not None else None,
        "bed_temp": round(float(bed_temp), 1) if bed_temp is not None else None,
        "target_bed_temp": round(float(target_bed), 1) if target_bed is not None else None,
        "progress": progress,
        "filename": filename,
        "raw": {"printer": printer_data, "job": job_data},
    }


def sync_printer_telemetry(session: Session, printer: Printer) -> Printer:
    """Syncs live telemetry from the printer according to connection_type and updates DB."""
    conn_type = (printer.connection_type or "offline").lower()

    if conn_type == "offline" or (conn_type != "bambu_cloud" and not printer.ip_address):
        printer.is_online = False
        printer.current_state = "offline"
        session.add(printer)
        session.commit()
        session.refresh(printer)
        return printer

    try:
        if conn_type == "moonraker":
            port = printer.port or 7125
            telemetry = poll_moonraker(printer.ip_address, port=port, api_key=printer.api_key)
        elif conn_type == "octoprint":
            port = printer.port or 80
            telemetry = poll_octoprint(printer.ip_address, port=port, api_key=printer.api_key)
        elif conn_type in ("bambu_local", "bambu"):
            from print_pilot.services.bambu_service import get_bambu_service
            bs = get_bambu_service()
            res = bs.test_connection(
                ip_address=printer.ip_address,
                access_code=printer.api_key or "",
                serial_number=printer.serial_number or "",
                port=printer.port or 8883,
            )
            if not res.get("success"):
                raise RuntimeError(res.get("error", "Bambu Lab connection failed"))
            gcode_st = str(res.get("gcode_state") or "").upper()
            state = "printing" if gcode_st in ("RUNNING", "PREPARE") else ("paused" if gcode_st == "PAUSE" else "standby")
            telemetry = {
                "online": True,
                "state": state,
                "hotend_temp": res.get("nozzle_temp"),
                "target_hotend_temp": res.get("target_nozzle_temp"),
                "bed_temp": res.get("bed_temp"),
                "target_bed_temp": res.get("target_bed_temp"),
                "progress": res.get("print_progress"),
                "filename": res.get("current_job_name"),
            }
            if res.get("ams_trays"):
                printer.ams_data = json.dumps(res["ams_trays"], ensure_ascii=False)
        elif conn_type == "bambu_cloud":
            from print_pilot.services.bambu_service import get_bambu_service
            from print_pilot.services.bambu_client import parse_ams_trays
            bs = get_bambu_service()
            client = bs._cloud_clients.get(printer.id)
            if not client:
                bs.register_and_start(printer)
                client = bs._cloud_clients.get(printer.id)

            if client:
                client.request_pushall()
                latest = client.get_latest_telemetry()
                if not latest and client.is_connected:
                    # Await telemetry arrival up to 1.5s
                    client.wait_for_telemetry(timeout=1.5)
                    latest = client.get_latest_telemetry()

                if latest:
                    gcode_st = str(latest.get("gcode_state") or "").upper()
                    state = "printing" if gcode_st in ("RUNNING", "PREPARE") else ("paused" if gcode_st == "PAUSE" else "standby")
                    has_live = bool("nozzle_temper" in latest or "gcode_state" in latest)
                    telemetry = {
                        "online": bool(client.is_connected and has_live),
                        "state": state,
                        "hotend_temp": latest.get("nozzle_temper"),
                        "target_hotend_temp": latest.get("nozzle_target_temper"),
                        "bed_temp": latest.get("bed_temper"),
                        "target_bed_temp": latest.get("bed_target_temper"),
                        "progress": latest.get("mc_percent"),
                        "filename": latest.get("subtask_name") or latest.get("gcode_file"),
                    }
                    if "ams" in latest:
                        ams_data = dict(latest["ams"]) if isinstance(latest["ams"], dict) else latest["ams"]
                        if isinstance(ams_data, dict) and "tray_now" in latest and "tray_now" not in ams_data:
                            ams_data["tray_now"] = latest["tray_now"]
                        parsed_trays = parse_ams_trays(ams_data)
                        if parsed_trays:
                            if printer.ams_data:
                                try:
                                    prev = json.loads(printer.ams_data)
                                    prev_map = {str(t.get("tray_id")): t.get("assigned_spool_id") for t in prev if t.get("assigned_spool_id")}
                                    for t in parsed_trays:
                                        tid = str(t.get("tray_id"))
                                        if tid in prev_map:
                                            t["assigned_spool_id"] = prev_map[tid]
                                except Exception:
                                    pass
                            printer.ams_data = json.dumps(parsed_trays, ensure_ascii=False)
                else:
                    telemetry = {
                        "online": False,
                        "state": "syncing" if client.is_connected else "offline",
                        "hotend_temp": None,
                        "target_hotend_temp": None,
                        "bed_temp": None,
                        "target_bed_temp": None,
                        "progress": None,
                        "filename": None,
                    }
            else:
                telemetry = {"online": False, "state": "offline"}
        else:
            printer.is_online = False
            printer.current_state = "offline"
            session.add(printer)
            session.commit()
            session.refresh(printer)
            return printer

        printer.is_online = telemetry.get("online", True)
        printer.current_state = telemetry.get("state", "standby")
        printer.hotend_temp = telemetry.get("hotend_temp")
        printer.target_hotend_temp = telemetry.get("target_hotend_temp")
        printer.bed_temp = telemetry.get("bed_temp")
        printer.target_bed_temp = telemetry.get("target_bed_temp")
        printer.print_progress = telemetry.get("progress")
        printer.current_job_name = telemetry.get("filename")
        printer.last_seen = utc_now()

    except Exception as exc:
        logger.exception("Telemetry sync failed for printer %s", printer.id)
        printer.is_online = False
        printer.current_state = "offline"
        session.add(printer)
        session.commit()
        session.refresh(printer)
        raise RuntimeError("Printer telemetry sync failed") from exc

    session.add(printer)
    session.commit()
    session.refresh(printer)
    # Local import: printer_insights depends on this module.
    from print_pilot.services.printer_insights import record_temperatures

    record_temperatures(printer)
    return printer
