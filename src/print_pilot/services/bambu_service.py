"""Bambu Lab Lifecycle & Telemetry Manager for PrintPilot Studio.

Manages background MQTT live connections for Bambu Lab P1S/AMS printers
supporting both Local TLS MQTT (port 8883) and Bambu Cloud MQTT (us.mqtt.bambulab.com:8883).
Synchronizes hardware readings directly with the SQLite database without faking data.
"""

from datetime import datetime, timezone
import json
import logging
from typing import Any, Dict, List, Optional
from sqlmodel import Session, select

from print_pilot.core.database import engine
from print_pilot.core.models import Printer, PrintJob
from print_pilot.services.bambu_client import BambuLiveClient, test_bambu_connection, parse_ams_trays
from print_pilot.services.bambu_cloud_client import BambuCloudLiveClient, BambuCloudAuth
from print_pilot.services.ams_sync_service import AmsSyncService

logger = logging.getLogger("print_pilot.bambu_service")


class BambuService:
    @staticmethod
    def _track_print(session: Session, printer: Printer, telemetry: Dict[str, Any]):
        task_id = str(telemetry.get("subtask_id") or "").strip()
        status = {
            "PREPARE": "bambu_printing", "RUNNING": "bambu_printing",
            "PAUSE": "bambu_paused", "FINISH": "bambu_pending",
            "FAILED": "bambu_failed",
        }.get(str(telemetry.get("gcode_state") or "").upper())
        if not status or task_id in {"", "0", "-1"} or len(task_id) > 128:
            return

        marker = f"bambu:subtask:{task_id}"
        job = session.exec(select(PrintJob).where(
            PrintJob.printer_id == printer.id, PrintJob.notes == marker,
        )).first()
        if job:
            if job.status in {"bambu_printing", "bambu_paused"}:
                if status == "bambu_pending":
                    # shortcut: elapsed telemetry time includes pauses, replace it when firmware exposes measured duration.
                    started = job.timestamp.replace(tzinfo=timezone.utc)
                    elapsed = (printer.last_seen - started).total_seconds()
                    job.print_duration_hours = max(0.0, round(elapsed / 3600, 4))
                    printer.total_print_hours = round(printer.total_print_hours + job.print_duration_hours, 4)
                job.status = status
                session.add(job)
            return

        name = telemetry.get("subtask_name") or telemetry.get("gcode_file")
        if name and status in {"bambu_printing", "bambu_paused"}:
            session.add(PrintJob(
                printer_id=printer.id, job_name=str(name), notes=marker, status=status,
                print_duration_hours=0, weight_used_grams=0,
            ))

    def __init__(self):
        self._clients: Dict[int, BambuLiveClient] = {}
        self._cloud_clients: Dict[int, BambuCloudLiveClient] = {}
        self._ams_cache: Dict[int, List[Dict[str, Any]]] = {}

    def test_local_connection(
        self,
        ip_address: str,
        access_code: str,
        serial_number: str,
        port: int = 8883,
    ) -> Dict[str, Any]:
        """Direct test of P1S local TLS MQTT connection."""
        return test_bambu_connection(
            ip_address=ip_address,
            access_code=access_code,
            serial_number=serial_number,
            port=port,
            timeout=5.0,
        )

    # Backward compatibility alias
    test_connection = test_local_connection

    def register_and_start(self, printer: Printer) -> bool:
        """Starts background MQTT streaming for a configured Bambu printer (local or cloud)."""
        if not printer.id or not printer.serial_number:
            return False

        # Ensure old client is stopped first
        self.stop_printer(printer.id)

        conn_type = (printer.connection_type or "").lower()

        # 1. Cloud connection
        if conn_type == "bambu_cloud":
            if not printer.api_key or not printer.cloud_user_id:
                logger.warning(f"Printer #{printer.id} missing Bambu Cloud token or user ID")
                return False

            client = BambuCloudLiveClient(
                printer_id=printer.id,
                serial_number=printer.serial_number,
                account_id=printer.cloud_user_id,
                auth_token=printer.api_key,
                region=printer.cloud_region or "global",
                on_telemetry_update=self._on_telemetry_received,
            )
            self._cloud_clients[printer.id] = client
            client.start()
            logger.info(f"Started Bambu Cloud live client for printer #{printer.id} ({printer.name})")
            return True

        # 2. Local network connection
        elif conn_type in ("bambu_local", "bambu"):
            if not printer.ip_address or not printer.api_key:
                logger.warning(f"Printer #{printer.id} missing local IP or Access Code")
                return False

            client = BambuLiveClient(
                printer_id=printer.id,
                ip_address=printer.ip_address,
                access_code=printer.api_key,
                serial_number=printer.serial_number,
                port=printer.port or 8883,
                on_telemetry_update=self._on_telemetry_received,
            )
            self._clients[printer.id] = client
            client.start()
            logger.info(f"Started Bambu Local live client for printer #{printer.id} ({printer.name})")
            return True

        return False

    def start_all_configured(self):
        """Scans database and activates live streaming for all configured Bambu printers."""
        try:
            with Session(engine) as session:
                printers = session.exec(
                    select(Printer).where(
                        Printer.connection_type.in_(["bambu_local", "bambu", "bambu_cloud"])
                    )
                ).all()
                for p in printers:
                    self.register_and_start(p)
        except Exception as e:
            logger.error(f"Error starting configured Bambu printers: {e}")

    def check_stale_printers(self, session: Optional[Session] = None):
        """Marks printers offline if background telemetry connection was lost or timed out."""
        now = datetime.now(timezone.utc)

        def _check(sess: Session):
            printers = sess.exec(
                select(Printer).where(
                    Printer.connection_type.in_(["bambu_local", "bambu", "bambu_cloud"])
                )
            ).all()
            for p in printers:
                # Check both local and cloud clients
                local_client = self._clients.get(p.id)
                cloud_client = self._cloud_clients.get(p.id)
                client_connected = (
                    (local_client and local_client.is_connected)
                    or (cloud_client and cloud_client.is_connected)
                )

                is_stale = True
                if client_connected and p.last_seen:
                    delta = (now - p.last_seen).total_seconds()
                    if delta < 60.0:
                        is_stale = False

                if is_stale and p.is_online:
                    p.is_online = False
                    p.current_state = "offline"
                    sess.add(p)
            sess.commit()

        try:
            if session is not None:
                _check(session)
            else:
                with Session(engine) as sess:
                    _check(sess)
        except Exception as e:
            logger.debug(f"Error checking stale Bambu printers: {e}")

    def stop_printer(self, printer_id: int):
        if printer_id in self._clients:
            self._clients[printer_id].stop()
            del self._clients[printer_id]
        if printer_id in self._cloud_clients:
            self._cloud_clients[printer_id].stop()
            del self._cloud_clients[printer_id]
        self._ams_cache.pop(printer_id, None)

    def get_cloud_client(self, printer_id: int) -> Optional[BambuCloudLiveClient]:
        """Returns active Bambu Cloud live client for printer ID if running."""
        return self._cloud_clients.get(printer_id)

    def get_local_telemetry(self, printer_id: int) -> Dict[str, Any]:
        client = self._clients.get(printer_id)
        return client.get_latest_telemetry() if client else {}

    def get_live_snapshot(self, printer_id: int) -> Dict[str, Any]:
        """Raw MQTT `print` and `info` blocks from whichever live client runs (local or cloud)."""
        client = self._clients.get(printer_id) or self._cloud_clients.get(printer_id)
        if not client:
            return {"print": {}, "info": {}, "connected": False}
        return {
            "print": client.get_latest_telemetry(),
            "info": client.get_latest_info(),
            "connected": bool(client.is_connected),
        }

    def get_cloud_status(self, printer_id: int, session: Optional[Session] = None) -> Dict[str, Any]:
        """Returns structured status of Bambu Cloud connection and authentication for a printer."""
        def _build(p: Optional[Printer]) -> Dict[str, Any]:
            if not p:
                return {
                    "printer_id": printer_id,
                    "connection_type": "standalone",
                    "is_configured": False,
                    "status": "not_configured",
                    "device_online": False,
                    "client_connected": False,
                    "auth_failed": False,
                }

            is_cloud = (p.connection_type or "").lower() == "bambu_cloud"
            is_configured = bool(p.api_key and p.cloud_user_id and p.serial_number)
            if not is_cloud or not is_configured:
                return {
                    "printer_id": p.id,
                    "connection_type": p.connection_type or "standalone",
                    "is_configured": False,
                    "status": "not_configured",
                    "device_online": False,
                    "client_connected": False,
                    "auth_failed": False,
                    "serial_number": p.serial_number,
                    "cloud_user_id": p.cloud_user_id,
                    "cloud_region": p.cloud_region or "global",
                    "last_seen": p.last_seen.isoformat() if p.last_seen else None,
                }

            cloud_client = self._cloud_clients.get(p.id)
            client_connected = bool(cloud_client and cloud_client.is_connected)
            auth_failed = bool(cloud_client and cloud_client.is_auth_failed)
            has_telemetry = bool(cloud_client and cloud_client.has_telemetry)

            if auth_failed:
                status = "auth_required"
            elif client_connected and has_telemetry:
                status = "connected"
            elif client_connected:
                status = "syncing"
            elif p.is_online:
                status = "syncing"
            else:
                status = "offline"

            return {
                "printer_id": p.id,
                "connection_type": "bambu_cloud",
                "is_configured": True,
                "status": status,
                "client_connected": client_connected,
                "has_telemetry": has_telemetry,
                "auth_failed": auth_failed,
                "device_online": bool(p.is_online),
                "serial_number": p.serial_number,
                "cloud_user_id": p.cloud_user_id,
                "cloud_region": p.cloud_region or "global",
                "last_seen": p.last_seen.isoformat() if p.last_seen else None,
                "current_state": p.current_state,
                "print_progress": p.print_progress,
                "total_print_hours": p.total_print_hours,
                "diagnostics": cloud_client.get_diagnostics() if cloud_client else {},
            }

        if session is not None:
            printer = session.get(Printer, printer_id)
            return _build(printer)
        with Session(engine) as sess:
            printer = sess.get(Printer, printer_id)
            return _build(printer)

    def get_ams_trays(self, printer_id: int, session: Optional[Session] = None) -> List[Dict[str, Any]]:
        """Returns cached AMS trays or decodes from database."""
        def _extract(sess: Session):
            printer = sess.get(Printer, printer_id)
            if printer and printer.ams_data:
                try:
                    trays = json.loads(printer.ams_data)
                    self._ams_cache[printer_id] = trays
                    return trays
                except Exception:
                    pass
            return self._ams_cache.get(printer_id, [])

        if session is not None:
            return _extract(session)

        if printer_id in self._ams_cache:
            return self._ams_cache[printer_id]

        with Session(engine) as sess:
            return _extract(sess)

    def _on_telemetry_received(
        self,
        printer_id: int,
        telemetry: Dict[str, Any],
        session: Optional[Session] = None,
    ):
        """Persists incoming live telemetry (from local or cloud) to SQLite."""
        def _process(sess: Session):
            printer = sess.get(Printer, printer_id)
            if not printer:
                return

            printer.is_online = True
            printer.last_seen = datetime.now(timezone.utc)

            # State mapping (only update if gcode_state present in update)
            raw_gcode = telemetry.get("gcode_state")
            if raw_gcode:
                gcode_state = str(raw_gcode).upper()
                if gcode_state in {"RUNNING", "PREPARE"}:
                    printer.current_state = "printing"
                elif gcode_state in {"PAUSE"}:
                    printer.current_state = "paused"
                elif gcode_state in {"IDLE", "FINISH"}:
                    printer.current_state = "standby"
                elif gcode_state in {"FAILED"}:
                    printer.current_state = "error"

            # Temperatures (only update if present)
            if "nozzle_temper" in telemetry and telemetry["nozzle_temper"] is not None:
                printer.hotend_temp = float(telemetry["nozzle_temper"])
            if "nozzle_target_temper" in telemetry and telemetry["nozzle_target_temper"] is not None:
                printer.target_hotend_temp = float(telemetry["nozzle_target_temper"])
            if "bed_temper" in telemetry and telemetry["bed_temper"] is not None:
                printer.bed_temp = float(telemetry["bed_temper"])
            if "bed_target_temper" in telemetry and telemetry["bed_target_temper"] is not None:
                printer.target_bed_temp = float(telemetry["bed_target_temper"])

            # Progress & job
            if "mc_percent" in telemetry and telemetry["mc_percent"] is not None:
                printer.print_progress = float(telemetry["mc_percent"])
            subtask = telemetry.get("subtask_name") or telemetry.get("gcode_file")
            if subtask:
                printer.current_job_name = str(subtask)

            # AMS Data
            ams_raw = telemetry.get("ams")
            if ams_raw:
                ams_data = dict(ams_raw) if isinstance(ams_raw, dict) else ams_raw
                if isinstance(ams_data, dict) and "tray_now" in telemetry and "tray_now" not in ams_data:
                    ams_data["tray_now"] = telemetry["tray_now"]
                trays = parse_ams_trays(ams_data)
                if trays:
                    # Preserve any explicit warehouse spool bindings if present
                    prev_map = {}
                    if printer.ams_data:
                        try:
                            prev_trays = json.loads(printer.ams_data)
                            prev_map = {(str(t.get("unit_id", 0)), str(t.get("tray_id"))): t for t in prev_trays}
                            for t in trays:
                                key = (str(t.get("unit_id", 0)), str(t.get("tray_id")))
                                previous = prev_map.get(key, {})
                                if t.get("state") != "empty" and all(t.get(field) == previous.get(field) for field in ("material", "color_hex", "tag_uid")):
                                    if previous.get("assigned_spool_id"):
                                        t["assigned_spool_id"] = previous["assigned_spool_id"]
                        except (ValueError, TypeError, AttributeError):
                            prev_map = {}

                    AmsSyncService.sync_telemetry(
                        sess, printer_id, [t for t in trays if t.get("material") or t.get("state") == "empty"], commit=False
                    )
                    prev_map.update({(str(t.get("unit_id", 0)), str(t.get("tray_id"))): t for t in trays})
                    trays = list(prev_map.values())
                    self._ams_cache[printer_id] = trays
                    printer.ams_data = json.dumps(trays, ensure_ascii=False)

            sess.add(printer)
            # Serialize the job lookup and insert with the telemetry write.
            sess.flush()
            self._track_print(sess, printer, telemetry)
            sess.commit()

        try:
            if session is not None:
                _process(session)
            else:
                with Session(engine) as sess:
                    _process(sess)
        except Exception as e:
            if session is not None:
                session.rollback()
            logger.error(f"Error persisting Bambu telemetry for printer #{printer_id}: {e}")


# Singleton instance
bambu_service = BambuService()


def get_bambu_service() -> BambuService:
    return bambu_service
