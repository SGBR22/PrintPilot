import json
import pytest
from unittest.mock import MagicMock, patch
from fastapi.testclient import TestClient

from print_pilot.app import app
from print_pilot.core.models import Printer
from print_pilot.services.bambu_client import (
    is_safe_local_host,
    parse_ams_trays,
    test_bambu_connection,
)
from print_pilot.services.bambu_service import bambu_service, get_bambu_service


def test_ssrf_safe_local_host():
    """Verify that only private LAN hosts/IPs are permitted for Bambu P1S MQTT."""
    # Allowed private IPv4 addresses
    assert is_safe_local_host("192.168.1.100") is True
    assert is_safe_local_host("192.168.0.50") is True
    assert is_safe_local_host("10.0.0.15") is True
    assert is_safe_local_host("172.16.1.20") is True
    assert is_safe_local_host("127.0.0.1") is True
    assert is_safe_local_host("bambu-p1s.local") is True
    assert is_safe_local_host("printer.lan") is True

    # Blocked public / cloud / SSRF metadata IPs
    assert is_safe_local_host("169.254.169.254") is False  # AWS metadata
    assert is_safe_local_host("8.8.8.8") is False          # Public Google DNS
    assert is_safe_local_host("1.1.1.1") is False          # Public Cloudflare
    assert is_safe_local_host("142.250.190.46") is False   # Google Web
    assert is_safe_local_host("example.com") is False      # Non-local domain
    assert is_safe_local_host("") is False


def test_parse_ams_trays_full_report():
    """Verify parsing of realistic Bambu Lab P1S MQTT payload with 4 AMS slots."""
    sample_payload = {
        "print": {
            "ams": {
                "ams": [
                    {
                        "id": "0",
                        "humidity": "4",
                        "temp": "24.0",
                        "tray": [
                            {
                                "id": "0",
                                "tray_color": "000000FF",
                                "tray_type": "PLA",
                                "tray_sub_brands": "Bambu PLA Basic",
                                "remain": 85,
                                "state": 0
                            },
                            {
                                "id": "1",
                                "tray_color": "FFFFFFEE",
                                "tray_type": "PETG",
                                "tray_sub_brands": "eSUN PETG",
                                "remain": 40,
                                "state": 0
                            },
                            {
                                "id": "2",
                                "tray_color": "00A86BFF",
                                "tray_type": "PLA-CF",
                                "tray_sub_brands": "Bambu PLA-CF",
                                "remain": 100,
                                "state": 0
                            },
                            {
                                "id": "3",
                                "tray_color": "FFA500FF",
                                "tray_type": "ABS",
                                "tray_sub_brands": "",
                                "remain": 15,
                                "state": 0
                            }
                        ]
                    }
                ]
            },
            "ams_status": 768,
            "hw_switch_state": 1,
            "tray_now": "1",
            "gcode_state": "RUNNING",
            "mc_percent": 64,
            "nozzle_temper": 220.5,
            "nozzle_target_temper": 220.0,
            "bed_temper": 65.0,
            "bed_target_temper": 65.0,
            "subtask_name": "Gridfinity_Bin_3x2.gcode"
        }
    }

    trays = parse_ams_trays(sample_payload)
    assert len(trays) == 4

    # Tray A1
    assert trays[0]["slot_name"] == "A1"
    assert trays[0]["tray_type"] == "PLA"
    assert trays[0]["tray_sub_brands"] == "Bambu PLA Basic"
    assert trays[0]["tray_color"] == "#000000"
    assert trays[0]["remain"] == 85
    assert trays[0]["is_active"] is False

    # Tray A2 (Active in print: tray_now="1")
    assert trays[1]["slot_name"] == "A2"
    assert trays[1]["tray_type"] == "PETG"
    assert trays[1]["tray_color"] == "#ffffff"
    assert trays[1]["remain"] == 40
    assert trays[1]["is_active"] is True

    # Tray A3
    assert trays[2]["slot_name"] == "A3"
    assert trays[2]["tray_type"] == "PLA-CF"
    assert trays[2]["tray_color"] == "#00a86b"
    assert trays[2]["remain"] == 100

    # Tray A4
    assert trays[3]["slot_name"] == "A4"
    assert trays[3]["tray_type"] == "ABS"
    assert trays[3]["tray_color"] == "#ffa500"
    assert trays[3]["remain"] == 15


def test_parse_ams_empty_or_offline_payload():
    """Verify that incomplete or empty MQTT payloads do not crash parser."""
    assert parse_ams_trays({}) == []
    assert parse_ams_trays({"print": {}}) == []
    assert parse_ams_trays({"print": {"ams": {}}}) == []


@patch("print_pilot.services.bambu_client.mqtt.Client")
@patch("print_pilot.services.bambu_client._bambu_tls_context")
def test_bambu_connection_probe_success(mock_tls_context, mock_mqtt_cls):
    """Verify test_bambu_connection synchronous probe handshake."""
    mock_instance = MagicMock()
    mock_mqtt_cls.return_value = mock_instance

    def fake_connect(host, port, keepalive):
        if mock_instance.on_connect:
            mock_instance.on_connect(mock_instance, None, None, 0)
        return 0

    mock_instance.connect = fake_connect
    
    # Simulate message arrival on pushall request
    def fake_publish(topic, payload):
        # Trigger on_message with pushall response
        if mock_instance.on_message:
            msg = MagicMock()
            msg.payload.decode.return_value = json.dumps({
                "print": {
                    "sequence_id": "1",
                    "gcode_state": "IDLE",
                    "nozzle_temper": 25.0,
                    "bed_temper": 23.0
                }
            })
            mock_instance.on_message(mock_instance, None, msg)
        res = MagicMock()
        res.rc = 0
        return res

    mock_instance.publish = fake_publish

    res = test_bambu_connection(
        ip_address="192.168.1.55",
        access_code="12345678",
        serial_number="01P00A123456789",
        port=8883,
        timeout=1.0,
    )
    assert res.get("success") is True
    mock_tls_context.assert_called_once_with("01P00A123456789")
    mock_instance.tls_set_context.assert_called_once_with(mock_tls_context.return_value)


@patch("print_pilot.services.bambu_client.mqtt.Client")
def test_bambu_probe_requires_trusted_certificate(mock_mqtt_cls, monkeypatch):
    monkeypatch.delenv("PRINT_PILOT_BAMBU_CERT_DIR", raising=False)
    result = test_bambu_connection("192.168.1.55", "12345678", "01P00A123456789")
    assert not result["success"]
    assert "PRINT_PILOT_BAMBU_CERT_DIR" in result["error"]
    mock_mqtt_cls.assert_not_called()


def test_api_bambu_test_connection_endpoint(client, session):
    """Test POST /api/v1/printers/{id}/test-connection with bambu_local."""
    # Create printer
    p = Printer(
        name="Bambu Lab P1S Studio",
        model="Bambu P1S",
        kinematics="CoreXY",
        connection_type="bambu_local",
        ip_address="192.168.1.88",
        port=8883,
        api_key="12345678",
        serial_number="01P00A123456789"
    )
    session.add(p)
    session.commit()
    session.refresh(p)

    with patch("print_pilot.services.bambu_service.BambuService.test_connection", return_value={"success": True, "gcode_state": "IDLE"}):
        resp = client.post(
            f"/api/v1/printers/{p.id}/test-connection",
            json={
                "connection_type": "bambu_local",
                "ip_address": "192.168.1.88",
                "port": 8883,
                "api_key": "12345678",
                "serial_number": "01P00A123456789"
            }
        )
        assert resp.status_code == 200
        data = resp.json()
        assert data["connected"] is True
        assert data["connection_type"] == "bambu_local"


def test_bambu_service_ams_tray_endpoint(client, session):
    """Test GET /api/v1/printers/{id}/bambu/ams returns parsed trays with warehouse spool match."""

    p = Printer(
        name="Bambu P1S Lab",
        model="Bambu P1S",
        kinematics="CoreXY",
        connection_type="bambu_local",
        ip_address="192.168.1.99",
        port=8883,
        api_key="87654321",
        ams_data=json.dumps([
            {
                "id": 0,
                "slot_name": "A1",
                "tray_color": "#000000",
                "tray_type": "PLA",
                "tray_sub_brands": "PLA Basic",
                "remain": 75,
                "is_active": True
            }
        ])
    )
    session.add(p)
    session.commit()
    session.refresh(p)

    resp = client.get(f"/api/v1/printers/{p.id}/bambu/ams")
    assert resp.status_code == 200
    data = resp.json()
    assert data["printer_id"] == p.id
    assert len(data["ams_trays"]) == 1
    assert data["ams_trays"][0]["slot_name"] == "A1"
    assert data["ams_trays"][0]["remain"] == 75


def test_assign_ams_spool_endpoint(client: TestClient, session):
    """Test POST /api/v1/printers/{id}/bambu/ams/assign-spool explicitly links an inventory spool."""
    from print_pilot.core.models import Spool

    printer = Printer(
        name="P1S Workshop",
        model="P1S Combo",
        kinematics="CoreXY",
        connection_type="bambu_local",
        ip_address="192.168.1.10",
        api_key="12345678",
        serial_number="01P00A111222333"
    )
    spool = Spool(
        brand="Bambu Lab",
        material="PETG",
        color_name="Translucent Orange",
        color_hex="#ff8c00",
        diameter=1.75,
        weight_netto=1000.0,
        spool_tare=240.0,
        weight_remaining=850.0,
        cost_per_kg=22.0
    )
    session.add(printer)
    session.add(spool)
    session.commit()
    session.refresh(printer)
    session.refresh(spool)

    # 1. Assign spool to tray 0 (A1)
    resp = client.post(
        f"/api/v1/printers/{printer.id}/bambu/ams/assign-spool",
        json={"tray_id": "0", "spool_id": spool.id}
    )
    assert resp.status_code == 200
    data = resp.json()
    assert data["status"] == "assigned"
    assert data["slot_label"] == "A1"
    assert data["spool_id"] == spool.id

    # Verify spool location updated
    session.refresh(spool)
    assert spool.location == "AMS Slot A1"

    # 2. Verify GET /bambu/ams reflects the assignment
    ams_resp = client.get(f"/api/v1/printers/{printer.id}/bambu/ams")
    assert ams_resp.status_code == 200
    ams_data = ams_resp.json()
    assert ams_data["trays"][0]["assigned_spool_id"] == spool.id
    assert ams_data["trays"][0]["matched_spool_brand"] == "Bambu Lab"

    # 3. Unassign spool
    unassign_resp = client.post(
        f"/api/v1/printers/{printer.id}/bambu/ams/assign-spool",
        json={"tray_id": "0", "spool_id": None}
    )
    assert unassign_resp.status_code == 200
    assert unassign_resp.json()["status"] == "unassigned"


def test_bambu_stale_printers_watchdog(session):
    """Test that check_stale_printers marks offline when connection or heartbeat is lost."""
    from datetime import datetime, timezone, timedelta
    from print_pilot.services.bambu_service import bambu_service

    old_time = datetime.now(timezone.utc) - timedelta(seconds=120)
    p = Printer(
        name="Stale Bambu P1S",
        model="P1S Combo",
        kinematics="CoreXY",
        connection_type="bambu_local",
        ip_address="192.168.1.111",
        api_key="12345678",
        serial_number="01P00A999888777",
        is_online=True,
        current_state="standby",
        last_seen=old_time
    )
    session.add(p)
    session.commit()
    session.refresh(p)

    # Watchdog should mark printer offline because no active client and last_seen is stale (>60s)
    bambu_service.check_stale_printers(session=session)

    session.refresh(p)
    assert p.is_online is False
    assert p.current_state == "offline"


def test_update_printer_total_hours_recalculates_maintenance(client: TestClient, session):
    """Test that PATCH /api/v1/printers/{id} with total_print_hours updates maintenance tasks."""
    from print_pilot.core.models import MaintenanceTask

    printer = Printer(
        name="Bambu Lab P1S Real",
        model="P1S Combo",
        kinematics="CoreXY",
        total_print_hours=140.0
    )
    session.add(printer)
    session.commit()
    session.refresh(printer)

    task = MaintenanceTask(
        printer_id=printer.id,
        task_type="rails_lube",
        interval_hours=50.0,
        last_performed_hours=100.0,
        status="OK"
    )
    session.add(task)
    session.commit()
    session.refresh(task)

    # At 140h with last performed 100h and interval 50h, 40h elapsed -> still OK
    # Now patch printer total_print_hours to 160.0h (60h elapsed > 50h interval -> OVERDUE)
    resp = client.patch(
        f"/api/v1/printers/{printer.id}",
        json={"total_print_hours": 160.0}
    )
    assert resp.status_code == 200
    assert resp.json()["total_print_hours"] == 160.0

    session.refresh(task)
    assert task.status == "OVERDUE"
