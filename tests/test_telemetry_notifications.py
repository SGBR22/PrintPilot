"""Tests for Fleet Telemetry & Moonraker/OctoPrint Integration and Notifications (v0.3.0)."""

import io
import json
import urllib.request
import urllib.error
import pytest
from fastapi.testclient import TestClient
from sqlmodel import Session, create_engine, SQLModel, select

from print_pilot.app import app
from print_pilot.core.database import get_session
from print_pilot.core.models import (
    Printer,
    PrinterCreate,
    Spool,
    SpoolCreate,
    MaintenanceTask,
    MaintenanceTaskCreate,
    PrintJobCreate,
    NotificationSettings,
)
from print_pilot.services.telemetry_service import (
    poll_moonraker,
    poll_octoprint,
    sync_printer_telemetry,
)
from print_pilot.services.notification_service import (
    send_telegram_notification,
    send_webhook_notification,
    notify_print_complete,
    notify_maintenance_overdue,
    notify_spool_depleted,
    send_test_notification,
    load_notification_settings,
    save_notification_settings,
)


class MockHttpResponse:
    def __init__(self, data: dict, status: int = 200, headers: dict = None):
        self.raw_bytes = json.dumps(data).encode("utf-8")
        self.status = status
        self.headers = headers or {"Content-Type": "application/json"}

    def read(self):
        return self.raw_bytes

    def getheader(self, name, default=None):
        return self.headers.get(name, default)

    def __enter__(self):
        return self

    def __exit__(self, exc_type, exc_val, exc_tb):
        pass



# ==============================================================================
# 1. MOONRAKER TELEMETRY TESTS
# ==============================================================================

def test_poll_moonraker_success(monkeypatch):
    """Test Moonraker polling when klippy is ready and printing."""
    server_info_resp = {"result": {"klippy_state": "ready"}}
    printer_query_resp = {
        "result": {
            "status": {
                "extruder": {"temperature": 215.4, "target": 220.0},
                "heater_bed": {"temperature": 60.2, "target": 60.0},
                "print_stats": {"state": "printing", "filename": "Voron_Cube.gcode"},
                "display_status": {"progress": 0.425},
            }
        }
    }

    def mock_fetch_json(url, headers=None, timeout=4.0):
        if "/server/info" in url:
            return server_info_resp
        elif "/printer/objects/query" in url:
            assert "X-Api-Key" in headers
            assert headers["X-Api-Key"] == "secret_klipper_token"
            return printer_query_resp
        raise ValueError(f"Unexpected url {url}")

    import print_pilot.services.telemetry_service as ts
    monkeypatch.setattr(ts, "_fetch_json", mock_fetch_json)

    data = poll_moonraker("192.168.1.100", port=7125, api_key="secret_klipper_token")
    assert data["online"] is True
    assert data["klippy_state"] == "ready"
    assert data["state"] == "printing"
    assert data["hotend_temp"] == 215.4
    assert data["target_hotend_temp"] == 220.0
    assert data["bed_temp"] == 60.2
    assert data["target_bed_temp"] == 60.0
    assert data["progress"] == 42.5
    assert data["filename"] == "Voron_Cube.gcode"


def test_poll_moonraker_not_ready(monkeypatch):
    """Test Moonraker polling when klippy is in error or shutdown."""
    server_info_resp = {"result": {"klippy_state": "error"}}

    def mock_fetch_json(url, headers=None, timeout=4.0):
        return server_info_resp

    import print_pilot.services.telemetry_service as ts
    monkeypatch.setattr(ts, "_fetch_json", mock_fetch_json)

    data = poll_moonraker("192.168.1.100")
    assert data["online"] is True
    assert data["klippy_state"] == "error"
    assert data["state"] == "error"
    assert data["hotend_temp"] is None


# ==============================================================================
# 2. OCTOPRINT TELEMETRY TESTS
# ==============================================================================

def test_poll_octoprint_success(monkeypatch):
    """Test OctoPrint polling for printer and job status."""
    printer_resp = {
        "temperature": {
            "tool0": {"actual": 205.1, "target": 210.0},
            "bed": {"actual": 55.4, "target": 60.0},
        },
        "state": {
            "flags": {"printing": True, "paused": False, "ready": False, "error": False}
        },
    }
    job_resp = {
        "job": {"file": {"name": "Benchy_3D.gcode"}},
        "progress": {"completion": 88.5},
    }

    def mock_fetch_json(url, headers=None, timeout=4.0):
        if "/api/printer" in url:
            assert headers.get("X-Api-Key") == "octo_key_123"
            return printer_resp
        elif "/api/job" in url:
            return job_resp
        raise ValueError(f"Unexpected url {url}")

    import print_pilot.services.telemetry_service as ts
    monkeypatch.setattr(ts, "_fetch_json", mock_fetch_json)

    data = poll_octoprint("192.168.1.105", port=80, api_key="octo_key_123")
    assert data["online"] is True
    assert data["state"] == "printing"
    assert data["hotend_temp"] == 205.1
    assert data["target_hotend_temp"] == 210.0
    assert data["bed_temp"] == 55.4
    assert data["target_bed_temp"] == 60.0
    assert data["progress"] == 88.5
    assert data["filename"] == "Benchy_3D.gcode"


# ==============================================================================
# 3. SYNC PRINTER TELEMETRY SERVICE
# ==============================================================================

def test_sync_printer_telemetry_flow(session, monkeypatch):
    """Test sync_printer_telemetry updating database fields for offline and online printers."""
    printer = Printer(
        name="Voron 2.4",
        model="Voron 2.4 350",
        connection_type="moonraker",
        ip_address="192.168.1.50",
        port=7125,
    )
    session.add(printer)
    session.commit()
    session.refresh(printer)

    mock_telemetry = {
        "online": True,
        "state": "printing",
        "hotend_temp": 220.0,
        "target_hotend_temp": 220.0,
        "bed_temp": 60.0,
        "target_bed_temp": 60.0,
        "progress": 55.0,
        "filename": "mount.gcode",
    }

    import print_pilot.services.telemetry_service as ts
    monkeypatch.setattr(ts, "poll_moonraker", lambda host, port, api_key: mock_telemetry)

    updated = sync_printer_telemetry(session, printer)
    assert updated.is_online is True
    assert updated.current_state == "printing"
    assert updated.hotend_temp == 220.0
    assert updated.bed_temp == 60.0
    assert updated.print_progress == 55.0
    assert updated.current_job_name == "mount.gcode"
    assert updated.last_seen is not None

    # Test error handling when connection fails
    def mock_fail(host, port, api_key):
        raise ConnectionRefusedError("Printer unreachable")

    monkeypatch.setattr(ts, "poll_moonraker", mock_fail)
    with pytest.raises(RuntimeError, match="Printer telemetry sync failed"):
        sync_printer_telemetry(session, printer)
    updated_failed = session.get(Printer, printer.id)
    assert updated_failed.is_online is False
    assert updated_failed.current_state == "offline"


# ==============================================================================
# 4. NOTIFICATION SERVICE & SETTINGS TESTS
# ==============================================================================

def test_notification_settings_save_and_load(tmp_path, monkeypatch):
    """Test saving and loading NotificationSettings from disk."""
    import print_pilot.services.notification_service as ns
    fake_file = tmp_path / "notifications.json"
    monkeypatch.setattr(ns, "SETTINGS_FILE", fake_file)
    monkeypatch.setattr(ns, "DATA_DIR", tmp_path)

    default_settings = load_notification_settings()
    assert default_settings.telegram_enabled is False

    custom_settings = NotificationSettings(
        telegram_enabled=True,
        telegram_bot_token="123456:ABC-DEF1234ghIkl-zyx57W2v1u123ew11",
        telegram_chat_id="-100987654321",
        webhook_enabled=True,
        webhook_url="https://hooks.example.com/3dprint",
        notify_on_complete=True,
        notify_on_maint=True,
        notify_on_depleted=True,
    )
    save_notification_settings(custom_settings)
    assert fake_file.exists()

    loaded = load_notification_settings()
    assert loaded.telegram_enabled is True
    assert loaded.telegram_chat_id == "-100987654321"
    assert loaded.webhook_url == "https://hooks.example.com/3dprint"


def test_telegram_and_webhook_dispatch(monkeypatch):
    """Verify telegram and webhook isolated requests are formed correctly."""
    captured_requests = []

    class MockOpener:
        def open(self, req, timeout=5.0):
            captured_requests.append(req)
            return MockHttpResponse({"ok": True, "result": {"message_id": 42}})

    import print_pilot.services.notification_service as ns
    monkeypatch.setattr(ns, "_get_isolated_opener", lambda: MockOpener())

    # 1. Telegram
    tg_res = send_telegram_notification(
        bot_token="12345:TOKEN",
        chat_id="999888",
        message_html="<b>Test</b>",
    )
    assert tg_res["success"] is True
    assert len(captured_requests) == 1
    assert "api.telegram.org/bot12345:TOKEN/sendMessage" in captured_requests[0].full_url
    tg_body = json.loads(captured_requests[0].data.decode("utf-8"))
    assert tg_body["chat_id"] == "999888"
    assert tg_body["text"] == "<b>Test</b>"
    assert tg_body["parse_mode"] == "HTML"

    # 2. Webhook
    wh_res = send_webhook_notification(
        webhook_url="https://example.com/webhook",
        event_type="test_event",
        payload={"key": "val"},
    )
    assert wh_res["success"] is True
    assert len(captured_requests) == 2
    assert captured_requests[1].full_url == "https://example.com/webhook"
    wh_body = json.loads(captured_requests[1].data.decode("utf-8"))
    assert wh_body["event"] == "test_event"
    assert wh_body["payload"] == {"key": "val"}


def test_notification_triggers(monkeypatch):
    """Verify notify_print_complete, notify_maintenance_overdue, notify_spool_depleted."""
    sent_messages = []

    def mock_send_tg(token, chat_id, msg, timeout=5.0):
        sent_messages.append({"channel": "telegram", "msg": msg})
        return {"success": True}

    def mock_send_wh(url, event_type, payload, timeout=5.0):
        sent_messages.append({"channel": "webhook", "event": event_type, "payload": payload})
        return {"success": True}

    import print_pilot.services.notification_service as ns
    monkeypatch.setattr(ns, "send_telegram_notification", mock_send_tg)
    monkeypatch.setattr(ns, "send_webhook_notification", mock_send_wh)

    settings = NotificationSettings(
        telegram_enabled=True,
        telegram_bot_token="TOKEN",
        telegram_chat_id="CHAT_ID",
        webhook_enabled=True,
        webhook_url="https://hooks.com",
        notify_on_complete=True,
        notify_on_maint=True,
        notify_on_depleted=True,
    )

    # Print complete
    notify_print_complete({
        "job_name": "Gridfinity_Box.3mf",
        "printer_name": "Bambu P1S",
        "print_duration_hours": 3.2,
        "weight_used_grams": 65.0,
        "cost_total": 1.95,
    }, notification_settings=settings)

    # Maintenance overdue
    notify_maintenance_overdue("Voron 2.4", "rails_lube", notification_settings=settings)

    # Spool depleted (< 150g)
    notify_spool_depleted("Bambu PLA Matte", 120.0, notification_settings=settings)

    # Test ping
    send_test_notification(notification_settings=settings)

    assert len(sent_messages) == 8  # 4 events x 2 channels (tg + wh)
    assert any("Gridfinity_Box.3mf" in str(m) for m in sent_messages)
    assert any("rails_lube" in str(m) for m in sent_messages)
    assert any("120.0 g" in str(m) for m in sent_messages)
    assert any("Test Notification" in str(m) for m in sent_messages)


# ==============================================================================
# 5. REST API ENDPOINTS INTEGRATION TESTS
# ==============================================================================

def test_api_printer_sync_and_test_connection(client, session, monkeypatch):
    """Test POST /api/v1/printers/{id}/sync and POST /api/v1/printers/{id}/test-connection."""
    printer = Printer(
        name="Voron Trident",
        model="Trident 300",
        connection_type="moonraker",
        ip_address="192.168.1.77",
        port=7125,
    )
    session.add(printer)
    session.commit()
    session.refresh(printer)

    mock_telemetry = {
        "online": True,
        "klippy_state": "ready",
        "state": "standby",
        "hotend_temp": 24.5,
        "target_hotend_temp": 0.0,
        "bed_temp": 23.0,
        "target_bed_temp": 0.0,
        "progress": 0.0,
        "filename": None,
    }

    import print_pilot.api.routes as routes
    import print_pilot.services.telemetry_service as ts
    monkeypatch.setattr(routes, "poll_moonraker", lambda host, port, api_key: mock_telemetry)
    monkeypatch.setattr(ts, "poll_moonraker", lambda host, port, api_key: mock_telemetry)

    # Test test-connection endpoint
    res_test = client.post(f"/api/v1/printers/{printer.id}/test-connection")
    assert res_test.status_code == 200
    data_test = res_test.json()
    assert data_test["connected"] is True
    assert data_test["connection_type"] == "moonraker"
    assert data_test["telemetry"]["hotend_temp"] == 24.5

    # Test sync endpoint
    res_sync = client.post(f"/api/v1/printers/{printer.id}/sync")
    assert res_sync.status_code == 200
    synced = res_sync.json()
    assert synced["is_online"] is True
    assert synced["hotend_temp"] == 24.5
    assert synced["current_state"] == "standby"

    def fail_poll(*_args, **_kwargs):
        raise ConnectionRefusedError("Printer unreachable")

    monkeypatch.setattr(ts, "poll_moonraker", fail_poll)
    failed_sync = client.post(f"/api/v1/printers/{printer.id}/sync")
    assert failed_sync.status_code == 502
    assert failed_sync.json()["detail"] == "Printer telemetry sync failed"
    session.refresh(printer)
    assert printer.is_online is False


def test_api_notification_settings_endpoints(client, tmp_path, monkeypatch):
    """Test GET & POST /api/v1/settings/notifications and POST /api/v1/notifications/test."""
    import print_pilot.services.notification_service as ns
    fake_file = tmp_path / "notifications.json"
    monkeypatch.setattr(ns, "SETTINGS_FILE", fake_file)
    monkeypatch.setattr(ns, "DATA_DIR", tmp_path)

    # GET default
    res = client.get("/api/v1/settings/notifications")
    assert res.status_code == 200
    assert res.json()["telegram_enabled"] is False

    # POST new settings
    new_payload = {
        "telegram_enabled": True,
        "telegram_bot_token": "token123",
        "telegram_chat_id": "chat123",
        "webhook_enabled": True,
        "webhook_url": "https://example.com/api",
        "notify_on_complete": True,
        "notify_on_maint": True,
        "notify_on_depleted": True,
    }
    post_res = client.post("/api/v1/settings/notifications", json=new_payload)
    assert post_res.status_code == 200
    assert post_res.json()["telegram_enabled"] is True

    # Test notifications ping endpoint
    test_res = client.post("/api/v1/notifications/test", json=new_payload)
    assert test_res.status_code == 200
    assert "telegram" in test_res.json()
    assert "webhook" in test_res.json()


def test_api_job_triggers_notifications_and_depletion(client, session, monkeypatch):
    """Verify POST /api/v1/jobs triggers notifications and flags depleted spools (<150g)."""
    printer = Printer(name="Bambu X1C", model="X1-Carbon", total_print_hours=10.0)
    session.add(printer)
    session.commit()
    session.refresh(printer)

    # Spool with 200g remaining; job will use 100g -> drops to 100g (< 150g)
    spool = Spool(
        brand="eSUN",
        material="PLA+",
        color_name="Fire Red",
        weight_remaining=200.0,
        cost_per_kg=22.0,
    )
    session.add(spool)
    session.commit()
    session.refresh(spool)

    dispatched = []

    def mock_notify_complete(job_data):
        dispatched.append(("complete", job_data))

    def mock_notify_depleted(name, rem):
        dispatched.append(("depleted", name, rem))

    import print_pilot.api.routes as routes
    monkeypatch.setattr(routes, "notify_print_complete", mock_notify_complete)
    monkeypatch.setattr(routes, "notify_spool_depleted", mock_notify_depleted)

    job_data = {
        "printer_id": printer.id,
        "spool_id": spool.id,
        "job_name": "Low_Spool_Model.gcode",
        "print_duration_hours": 2.5,
        "weight_used_grams": 100.0,
    }

    resp = client.post("/api/v1/jobs", json=job_data)
    assert resp.status_code == 201

    # Verify both print complete and spool depletion alerts fired
    events = [d[0] for d in dispatched]
    assert "complete" in events
    assert "depleted" in events
    depleted_event = [d for d in dispatched if d[0] == "depleted"][0]
    assert "eSUN PLA+" in depleted_event[1]
    assert depleted_event[2] == 100.0  # 200g - 100g = 100g
