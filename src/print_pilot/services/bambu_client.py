"""Bambu Lab P1S & AMS Local TLS MQTT Client for PrintPilot Studio.

Connects to Bambu Lab printers (P1S, X1C, P1P, A1) via local network port 8883 over TLS.
Works seamlessly in standard Cloud Mode without forcing LAN Only Mode.
Bambu Cloud and Bambu Handy continue operating simultaneously.
"""

from datetime import datetime, timezone
import json
import logging
import os
from pathlib import Path
import re
import socket
import ssl
import threading
import time
from typing import Any, Callable, Dict, List, Optional
import ipaddress

try:
    import paho.mqtt.client as mqtt
    PAHO_AVAILABLE = True
except ImportError:
    PAHO_AVAILABLE = False

logger = logging.getLogger("print_pilot.bambu")


def is_safe_local_host(host: str) -> bool:
    """Validates that target host is a private/local IP or safe local hostname (SSRF guard)."""
    if not host or not isinstance(host, str):
        return False
    host = host.strip()
    # Check IP
    try:
        ip = ipaddress.ip_address(host)
        # Block link-local addresses (such as cloud metadata 169.254.169.254)
        if ip.is_link_local:
            return False
        return ip.is_private or ip.is_loopback
    except ValueError:
        pass
    # Local hostnames (.local or .lan or localhost)
    h_lower = host.lower()
    if h_lower in {"localhost", "127.0.0.1"} or h_lower.endswith(".local") or h_lower.endswith(".lan"):
        return True
    return False


def _hex_mask(value: Any) -> Optional[int]:
    if type(value) is int:
        return value if value >= 0 else None
    try:
        mask = int(str(value), 16)
        return mask if mask >= 0 else None
    except (ValueError, TypeError):
        return None


def parse_ams_trays(ams_raw: Any) -> List[Dict[str, Any]]:
    """Decodes Bambu AMS tray telemetry into standardized PrintPilot AMS slot objects.
    Safely unwraps full MQTT payloads, print blocks, ams blocks, and pre-parsed lists.
    Does NOT generate fake materials for empty slots.
    """
    trays = []
    if not ams_raw:
        return trays

    # If already a list of parsed tray objects
    ams_val = None
    if isinstance(ams_raw, list):
        if ams_raw and isinstance(ams_raw[0], dict) and ("slot_name" in ams_raw[0] or "slot_label" in ams_raw[0]):
            return ams_raw
        ams_units = [u for u in ams_raw if isinstance(u, dict)]
        active_tray_now = None
    elif isinstance(ams_raw, dict):
        # 1. Full MQTT packet {"print": {...}}
        if "print" in ams_raw and isinstance(ams_raw["print"], dict):
            inner = ams_raw["print"]
            active_tray_now = inner.get("tray_now")
            ams_val = inner.get("ams")
        # 2. Print block {"ams": {...}, "tray_now": ...}
        elif "ams" in ams_raw and isinstance(ams_raw["ams"], dict):
            active_tray_now = ams_raw.get("tray_now")
            ams_val = ams_raw["ams"]
        else:
            active_tray_now = ams_raw.get("tray_now")
            ams_val = ams_raw

        # Extract unit list from ams_val
        if isinstance(ams_val, dict):
            if "tray_now" in ams_val and active_tray_now is None:
                active_tray_now = ams_val.get("tray_now")
            raw_units = ams_val.get("ams")
            if isinstance(raw_units, list):
                ams_units = [u for u in raw_units if isinstance(u, dict)]
            elif isinstance(raw_units, dict):
                ams_units = [raw_units]
            elif "tray" in ams_val and isinstance(ams_val["tray"], list):
                ams_units = [ams_val]
            else:
                ams_units = []
        elif isinstance(ams_val, list):
            ams_units = [u for u in ams_val if isinstance(u, dict)]
        else:
            ams_units = []
    else:
        return trays

    tray_mask = _hex_mask(ams_val.get("tray_exist_bits")) if isinstance(ams_val, dict) else None
    for ams_unit in ams_units:
        unit_id = str(ams_unit.get("id", "0" if ams_unit is ams_val else ""))
        if not unit_id.isascii() or not unit_id.isdecimal() or len(unit_id) > 2 or int(unit_id) > 25:
            continue
        unit_trays = ams_unit.get("tray") or []
        if not isinstance(unit_trays, list):
            continue
        for tray in unit_trays:
            if not isinstance(tray, dict):
                continue
            tray_id = str(tray.get("id", ""))
            if not tray_id.isascii() or not tray_id.isdecimal() or len(tray_id) > 2:
                continue
            slot_index = int(tray_id)
            slot_label = f"A{slot_index + 1}" if unit_id in ("0", "") else f"{chr(65 + int(unit_id))}{slot_index + 1}"

            # Bambu RGBA color hex (e.g. '00AE42FF' -> '#00AE42')
            raw_color = str(tray.get("tray_color", "") or "").strip("#")
            color_observed = len(raw_color) >= 6 and all(
                char in "0123456789abcdefABCDEF" for char in raw_color[:6]
            )
            if color_observed:
                color_hex = f"#{raw_color[:6].lower()}"
            else:
                color_hex = "#71717a"

            raw_type = str(tray.get("tray_type") or "").strip()
            sub_brand = str(tray.get("tray_sub_brands") or "").strip()
            raw_tag_uid = tray.get("tag_uid")
            # RFID UIDs must arrive as text. Stringifying a JSON number can
            # turn an imprecise/malformed value into a seemingly valid UID.
            tag_uid = raw_tag_uid.strip() if isinstance(raw_tag_uid, str) else ""

            remain_pct = tray.get("remain")
            if remain_pct is not None:
                try:
                    remain_pct = None if isinstance(remain_pct, bool) else float(remain_pct)
                except (ValueError, TypeError, OverflowError):
                    remain_pct = None

            # Detect whether slot is genuinely empty vs loaded with spool
            # Bambu P1S firmware sets remain to -1 for empty/unrecognized slots and tag_uid to '0000000000000000'
            is_zero_tag = (not tag_uid) or tag_uid == "0" or set(tag_uid) == {"0"}
            occupied = None
            if tray_mask is not None and slot_index < 4:
                occupied = bool(tray_mask & (1 << (int(unit_id) * 4 + slot_index)))
            is_empty = occupied is False or (
                occupied is None and (remain_pct is None or remain_pct < 0)
                and is_zero_tag and not sub_brand
            )

            if is_empty:
                material = ""
                state = "empty"
                actual_remain = None
            else:
                material = raw_type.upper()
                state = "loaded"
                # Missing/invalid telemetry is unknown, not an empty spool.
                # Preserve None so inventory sync does not deduct the full balance.
                actual_remain = remain_pct if remain_pct is not None and 0 <= remain_pct <= 100 else None

            # Bambu tray_now "255" or "-1" means idle / no tray currently active in printhead
            is_active = (str(active_tray_now) == tray_id) if (active_tray_now is not None and str(active_tray_now) not in ("255", "-1", "")) else False

            trays.append({
                "id": slot_index,
                "slot_name": slot_label,
                "slot_label": slot_label,
                "unit_id": unit_id,
                "tray_id": tray_id,
                "material": material,
                "tray_type": material,
                "sub_brand": sub_brand,
                "tray_sub_brands": sub_brand,
                "color_hex": color_hex,
                "color_observed": color_observed,
                "tray_color": color_hex,
                "remain": actual_remain,
                "remain_percent": actual_remain,
                "tag_uid": None if is_zero_tag else tag_uid,
                "identity_observed": "tag_uid" in tray or bool(raw_type or sub_brand),
                "occupancy_confirmed": occupied is not None or (
                    remain_pct == -1 and "tag_uid" in tray and is_zero_tag and not raw_type and not sub_brand
                ),
                "is_active": is_active,
                "state": state,
                "nozzle_temp_min": tray.get("nozzle_temp_min"),
                "nozzle_temp_max": tray.get("nozzle_temp_max"),
            })

    return trays


def _bambu_tls_context(serial: str) -> ssl.SSLContext:
    if not re.fullmatch(r"[A-Z0-9]+", serial):
        raise ValueError("Invalid Bambu serial number")
    directory = os.getenv("PRINT_PILOT_BAMBU_CERT_DIR")
    if not directory:
        raise ValueError("Set PRINT_PILOT_BAMBU_CERT_DIR to the folder with trusted printer certificates")
    certificate = Path(directory) / f"{serial}.pem"
    if not certificate.is_file():
        raise ValueError(f"Missing trusted printer certificate: {serial}.pem")
    context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    context.check_hostname = False  # The trusted printer certificate is selected by serial, not IP.
    context.verify_flags |= ssl.VERIFY_X509_PARTIAL_CHAIN
    context.load_verify_locations(cafile=str(certificate))
    return context
def complete_ams_snapshot(ams_raw: Any, trays: list[dict], known_units: set[int]) -> bool:
    """A partial tray list cannot prove that all loaded AMS slots were measured."""
    if not isinstance(ams_raw, dict) or not trays:
        return False
    unit_mask = _hex_mask(ams_raw.get("ams_exist_bits"))
    observed = {(int(tray["unit_id"]), int(tray["tray_id"])) for tray in trays}
    units = {unit for unit, _ in observed}
    occupied = _hex_mask(ams_raw.get("tray_exist_bits"))
    covered = sum(1 << (unit * 4 + slot) for unit, slot in observed if 0 <= slot < 4)
    if occupied is not None and occupied & ~covered:
        return False
    if unit_mask is None:
        expected_units = known_units or units
    else:
        expected_units = {index for index in range(26) if unit_mask & (1 << index)}
        if unit_mask >> 26:
            return False
    return len(observed) == len(trays) and bool(expected_units) and observed == {
        (unit, tray) for unit in expected_units for tray in range(4)
    }


def test_bambu_connection(
    ip_address: str,
    access_code: str,
    serial_number: str,
    port: int = 8883,
    timeout: float = 5.0,
) -> Dict[str, Any]:
    """Synchronously verifies connectivity to Bambu Lab P1S on port 8883 over TLS.

    Dispatches 'pushall' command and awaits the first telemetry report.
    Returns parsed status report or error details.
    """
    if not PAHO_AVAILABLE:
        return {"success": False, "error": "paho-mqtt library is not installed"}

    if not is_safe_local_host(ip_address):
        return {"success": False, "error": f"Invalid or non-local host: {ip_address}"}

    if not access_code or len(access_code.strip()) < 4:
        return {"success": False, "error": "Access code is required (check P1S screen)"}

    if not serial_number or len(serial_number.strip()) < 6:
        return {"success": False, "error": "Printer serial number is required"}

    serial = serial_number.strip().upper()
    access_code = access_code.strip()

    report_topic = f"device/{serial}/report"
    request_topic = f"device/{serial}/request"

    result_event = threading.Event()
    received_data: Dict[str, Any] = {}
    error_msg: List[str] = []

    try:
        ssl_ctx = _bambu_tls_context(serial)
    except (OSError, ValueError) as exc:
        return {"success": False, "error": str(exc)}

    client_id = f"printpilot_test_{int(time.time())}"
    if hasattr(mqtt, "CallbackAPIVersion"):
        client = mqtt.Client(
            mqtt.CallbackAPIVersion.VERSION2,
            client_id=client_id,
            protocol=mqtt.MQTTv311,
        )
    else:
        client = mqtt.Client(
            client_id=client_id,
            protocol=mqtt.MQTTv311,
        )

    def on_connect(client, userdata, flags, rc_or_reason, *args, **kwargs):
        rc = getattr(rc_or_reason, "value", rc_or_reason)
        if rc == 0:
            client.subscribe(report_topic)
            # Request pushall
            req = {"pushing": {"sequence_id": "1", "command": "pushall"}}
            client.publish(request_topic, json.dumps(req))
        else:
            error_msg.append(f"MQTT connect rejected (code {rc}) - verify Access Code")
            result_event.set()

    def on_disconnect(client, userdata, *args, **kwargs):
        pass

    def on_message(client, userdata, msg, *args, **kwargs):
        try:
            payload = json.loads(msg.payload.decode("utf-8", errors="ignore"))
            print_block = payload.get("print")
            if isinstance(print_block, dict):
                received_data.update(print_block)
                result_event.set()
        except Exception as e:
            logger.warning(f"Failed to decode MQTT payload: {e}")

    client.username_pw_set(username="bblp", password=access_code)
    client.tls_set_context(ssl_ctx)
    client.on_connect = on_connect
    client.on_disconnect = on_disconnect
    client.on_message = on_message

    try:
        client.connect(ip_address, port=port, keepalive=15)
        client.loop_start()

        got_response = result_event.wait(timeout=timeout)
        client.loop_stop()
        client.disconnect()

        if not got_response:
            err = error_msg[0] if error_msg else f"Timeout waiting for response from {ip_address}:{port}"
            return {"success": False, "error": err}

        # Extract telemetry
        gcode_state = received_data.get("gcode_state", "IDLE")
        nozzle_actual = received_data.get("nozzle_temper")
        nozzle_target = received_data.get("nozzle_target_temper")
        bed_actual = received_data.get("bed_temper")
        bed_target = received_data.get("bed_target_temper")
        progress = received_data.get("mc_percent")
        job_name = received_data.get("subtask_name") or received_data.get("gcode_file")

        # Parse AMS
        ams_raw = received_data.get("ams") or {}
        trays = parse_ams_trays(ams_raw)

        return {
            "success": True,
            "serial_number": serial,
            "ip_address": ip_address,
            "gcode_state": gcode_state,
            "nozzle_temp": nozzle_actual,
            "target_nozzle_temp": nozzle_target,
            "bed_temp": bed_actual,
            "target_bed_temp": bed_target,
            "print_progress": progress,
            "current_job_name": job_name,
            "ams_trays": trays,
            "wifi_signal": received_data.get("wifi_signal"),
        }

    except socket.timeout:
        return {"success": False, "error": f"Socket timeout connecting to {ip_address}:{port}"}
    except ConnectionRefusedError:
        return {"success": False, "error": f"Connection refused at {ip_address}:{port} (printer offline?)"}
    except Exception as e:
        return {"success": False, "error": f"Bambu connection error: {str(e)}"}


# Prevent pytest from treating test_bambu_connection as a test function
test_bambu_connection.__test__ = False


class BambuLiveClient:
    """Persistent, resilient background client for real-time Bambu Lab telemetry."""

    def __init__(
        self,
        printer_id: int,
        ip_address: str,
        access_code: str,
        serial_number: str,
        port: int = 8883,
        on_telemetry_update: Optional[Callable[[int, Dict[str, Any]], None]] = None,
    ):
        self.printer_id = printer_id
        self.ip_address = ip_address.strip()
        self.access_code = access_code.strip()
        self.serial_number = serial_number.strip().upper()
        self.port = port
        self.on_telemetry_update = on_telemetry_update

        self._stop_event = threading.Event()
        self._connected_event = threading.Event()
        self._thread: Optional[threading.Thread] = None
        self._client: Optional[Any] = None
        self._is_connected = False
        self._latest_telemetry: Dict[str, Any] = {}
        self._latest_info: Dict[str, Any] = {}
        self._lock = threading.Lock()

    @property
    def is_connected(self) -> bool:
        return self._is_connected

    def get_latest_telemetry(self) -> Dict[str, Any]:
        with self._lock:
            return dict(self._latest_telemetry)

    def get_latest_info(self) -> Dict[str, Any]:
        """Last `get_version` reply (module firmware / hardware versions)."""
        with self._lock:
            return dict(self._latest_info)

    def start(self):
        if not PAHO_AVAILABLE or not is_safe_local_host(self.ip_address):
            return
        if self._thread and self._thread.is_alive():
            return
        self._stop_event.clear()
        self._connected_event.clear()
        self._thread = threading.Thread(target=self._run_loop, name=f"BambuClient-{self.printer_id}", daemon=True)
        self._thread.start()

    def stop(self):
        self._stop_event.set()
        self._connected_event.set()
        if self._client:
            try:
                self._client.loop_stop()
                self._client.disconnect()
            except Exception:
                pass
        self._is_connected = False
        if self._thread and self._thread.is_alive():
            self._thread.join(timeout=2.0)

    def _run_loop(self):
        backoff = 2.0
        while not self._stop_event.is_set():
            try:
                self._connected_event.clear()
                ssl_ctx = _bambu_tls_context(self.serial_number)

                if hasattr(mqtt, "CallbackAPIVersion"):
                    client = mqtt.Client(
                        mqtt.CallbackAPIVersion.VERSION2,
                        client_id=f"pp_live_{self.printer_id}_{int(time.time())}",
                        protocol=mqtt.MQTTv311,
                    )
                else:
                    client = mqtt.Client(
                        client_id=f"pp_live_{self.printer_id}_{int(time.time())}",
                        protocol=mqtt.MQTTv311,
                    )
                client.username_pw_set(username="bblp", password=self.access_code)
                client.tls_set_context(ssl_ctx)

                def on_connect(c, ud, flags, rc_or_reason, *args, **kwargs):
                    rc = getattr(rc_or_reason, "value", rc_or_reason)
                    if rc == 0:
                        self._is_connected = True
                        self._connected_event.set()
                        c.subscribe(f"device/{self.serial_number}/report")
                        c.publish(f"device/{self.serial_number}/request", json.dumps({"pushing": {"sequence_id": "1", "command": "pushall"}}))
                        c.publish(f"device/{self.serial_number}/request", json.dumps({"info": {"sequence_id": "2", "command": "get_version"}}))
                    else:
                        self._is_connected = False
                        self._connected_event.clear()

                def on_disconnect(c, ud, *args, **kwargs):
                    self._is_connected = False
                    self._connected_event.clear()

                def on_message(c, ud, msg, *args, **kwargs):
                    try:
                        if getattr(msg, "retain", False) is True or getattr(msg, "dup", False) is True:
                            return
                        payload = json.loads(msg.payload.decode("utf-8", errors="ignore"))
                        info_block = payload.get("info")
                        if isinstance(info_block, dict) and "module" in info_block:
                            with self._lock:
                                self._latest_info = info_block
                        print_block = payload.get("print")
                        if isinstance(print_block, dict):
                            self._handle_print_report(print_block)
                    except Exception as e:
                        logger.debug(f"Telemetry parse error: {e}")

                client.on_connect = on_connect
                client.on_disconnect = on_disconnect
                client.on_message = on_message

                self._client = client
                client.connect(self.ip_address, port=self.port, keepalive=20)
                client.loop_start()

                # Await initial connection event
                if not self._connected_event.wait(timeout=8.0) and not self._is_connected:
                    client.loop_stop()
                    client.disconnect()
                    if not self._stop_event.is_set():
                        self._stop_event.wait(backoff)
                        backoff = min(backoff * 1.5, 30.0)
                    continue

                backoff = 2.0

                while not self._stop_event.is_set() and self._is_connected:
                    # Periodically request pushall every 30s to keep telemetry alive
                    if self._stop_event.wait(30.0):
                        break
                    if self._is_connected and not self._stop_event.is_set():
                        try:
                            client.publish(f"device/{self.serial_number}/request", json.dumps({"pushing": {"sequence_id": "1", "command": "pushall"}}))
                        except Exception:
                            break

                client.loop_stop()
                client.disconnect()

            except Exception as e:
                self._is_connected = False
                logger.debug(f"Bambu MQTT client error: {e}")

            if not self._stop_event.is_set():
                self._stop_event.wait(backoff)
                backoff = min(backoff * 1.5, 30.0)

    def _handle_print_report(self, data: Dict[str, Any]):
        with self._lock:
            # Merge incremental data
            self._latest_telemetry.update(data)
            self._latest_telemetry["last_seen"] = datetime.now(timezone.utc).isoformat()
            telemetry = {**self._latest_telemetry, "_fresh_fields": tuple(data)}

        if self.on_telemetry_update:
            try:
                self.on_telemetry_update(self.printer_id, telemetry)
            except Exception as e:
                logger.error(f"Error in on_telemetry_update callback: {e}")
