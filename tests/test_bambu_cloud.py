"""Unit and Integration Tests for Bambu Cloud REST and Remote MQTT synchronization."""

import json
from unittest.mock import MagicMock, patch
import pytest
from fastapi.testclient import TestClient

from print_pilot.core.models import Printer
from print_pilot.services.bambu_cloud_client import (
    BambuCloudAuth,
    BambuCloudLiveClient,
)
from print_pilot.services.telemetry_service import sync_printer_telemetry


def test_bambu_cloud_urls_and_hosts():
    """Verify endpoint URL and MQTT host resolution across regions."""
    assert BambuCloudAuth.get_base_url("global") == "https://api.bambulab.com"
    assert BambuCloudAuth.get_base_url("china") == "https://api.bambulab.cn"
    assert BambuCloudAuth.get_base_url("unknown") == "https://api.bambulab.com"

    assert BambuCloudAuth.get_mqtt_host("global") == "us.mqtt.bambulab.com"
    assert BambuCloudAuth.get_mqtt_host("china") == "cn.mqtt.bambulab.com"
    assert BambuCloudAuth.get_mqtt_host("unknown") == "us.mqtt.bambulab.com"


def test_bambu_cloud_auth_login_success():
    """Verify successful authentication returns token and user info."""
    mock_resp = MagicMock()
    mock_resp.status_code = 200
    mock_resp.json.return_value = {
        "token": "mock_jwt_token_12345",
        "user": {
            "id": "1000000000",
            "name": "TestMaker",
            "email": "user@example.com",
            "avatar": "https://avatar.url/img.png",
        },
    }

    with patch("httpx.Client.post", return_value=mock_resp):
        res = BambuCloudAuth.login("user@example.com", "secretpass")
        assert res["success"] is True
        assert res["token"] == "mock_jwt_token_12345"
        assert res["user_id"] == "1000000000"
        assert res["username"] == "TestMaker"


def test_bambu_cloud_auth_login_requires_code():
    """Verify 2FA email verification requirement is reported correctly."""
    mock_resp = MagicMock()
    mock_resp.status_code = 401
    mock_resp.json.return_value = {
        "code": 40101,
        "message": "Email verification code required",
    }

    with patch("httpx.Client.post", return_value=mock_resp):
        res = BambuCloudAuth.login("user@example.com", "secretpass")
        assert res["success"] is False
        assert res["requires_code"] is True
        assert "код" in res["error"].lower()


def test_bambu_cloud_auth_login_invalid_password():
    """Verify failed login returns error message."""
    mock_resp = MagicMock()
    mock_resp.status_code = 400
    mock_resp.json.return_value = {
        "code": 1,
        "error": "Incorrect account or password.",
    }

    with patch("httpx.Client.post", return_value=mock_resp):
        res = BambuCloudAuth.login("user@example.com", "wrongpass")
        assert res["success"] is False
        assert res["requires_code"] is False
        assert "Incorrect account or password" in res["error"]


def test_bambu_cloud_auth_get_bind_devices():
    """Verify bound devices parsing from Bambu Cloud REST endpoint."""
    mock_resp = MagicMock()
    mock_resp.status_code = 200
    mock_resp.json.return_value = {
        "devices": [
            {
                "dev_id": "01P000000000001",
                "name": "My Bambu P1S",
                "dev_model_name": "P1S",
                "dev_product_name": "P1S Combo",
                "online": True,
                "print_status": "RUNNING",
                "dev_access_code": "TESTCODE",
                "nozzle_diameter": 0.4,
            }
        ]
    }

    with patch("httpx.Client.get", return_value=mock_resp):
        res = BambuCloudAuth.get_bind_devices("mock_token")
        assert res["success"] is True
        assert len(res["devices"]) == 1
        dev = res["devices"][0]
        assert dev["serial_number"] == "01P000000000001"
        assert dev["online"] is True
        assert dev["model"] == "P1S"
        assert dev["access_code"] == "TESTCODE"


def test_bambu_cloud_detect_local_conf(tmp_path, monkeypatch):
    """Verify detection of Bambu Studio configuration files."""
    conf_dir = tmp_path / "BambuStudio"
    user_dir = conf_dir / "user" / "1000000000"
    user_dir.mkdir(parents=True)

    conf_file = conf_dir / "BambuStudio.conf"
    conf_data = {
        "access_code": {
            "01P000000000001": "TESTCODE"
        }
    }
    conf_file.write_text(json.dumps(conf_data), encoding="utf-8")

    monkeypatch.setenv("APPDATA", str(tmp_path))
    res = BambuCloudAuth.detect_local_bambu_studio_conf()
    assert res["found"] is True
    assert "1000000000" in res["account_ids"]
    assert len(res["printers"]) == 1
    assert res["printers"][0]["serial_number"] == "01P000000000001"
    assert res["printers"][0]["access_code"] == "TESTCODE"


def test_bambu_cloud_live_client_telemetry_handling():
    """Verify BambuCloudLiveClient telemetry handling and callback dispatch."""
    received = []

    def on_update(pid, telem):
        received.append((pid, telem))

    client = BambuCloudLiveClient(
        printer_id=1,
        serial_number="01P000000000001",
        account_id="1000000000",
        auth_token="jwt_token_sample",
        on_telemetry_update=on_update,
    )

    report_payload = {
        "nozzle_temper": 220.5,
        "nozzle_target_temper": 220.0,
        "bed_temper": 65.0,
        "bed_target_temper": 65.0,
        "mc_percent": 42,
        "gcode_state": "RUNNING",
        "subtask_name": "Test_Model.gcode",
    }

    client._handle_print_report(report_payload)

    assert len(received) == 1
    pid, data = received[0]
    assert pid == 1
    assert data["nozzle_temper"] == 220.5
    assert data["mc_percent"] == 42
    assert data["source"] == "bambu_cloud"

    # Verify latest telemetry getter
    telem = client.get_latest_telemetry()
    assert telem["nozzle_temper"] == 220.5
    assert telem["gcode_state"] == "RUNNING"


def test_bambu_cloud_api_routes(client: TestClient, session):
    """Verify Bambu Cloud API endpoints for login, devices, and printer binding."""
    # 1. Login endpoint validation
    bad_login = client.post("/api/v1/bambu/cloud/login", json={})
    assert bad_login.status_code == 400

    # 2. Mock login
    with patch("print_pilot.services.bambu_cloud_client.BambuCloudAuth.login") as mock_login:
        mock_login.return_value = {
            "success": True,
            "token": "tok_xyz",
            "user_id": "1000000000",
            "username": "User1",
        }
        res = client.post(
            "/api/v1/bambu/cloud/login",
            json={"account": "test@example.com", "password": "password123"},
        )
        assert res.status_code == 200
        assert res.json()["token"] == "tok_xyz"

    # 3. Devices endpoint
    with patch("print_pilot.services.bambu_cloud_client.BambuCloudAuth.get_bind_devices") as mock_devs:
        mock_devs.return_value = {
            "success": True,
            "devices": [
                {
                    "serial_number": "01P000000000001",
                    "name": "Bambu P1S",
                    "model": "P1S",
                    "online": True,
                }
            ],
        }
        res = client.post("/api/v1/bambu/cloud/devices", json={"token": "tok_xyz"})
        assert res.status_code == 200
        data = res.json()
        assert len(data["devices"]) == 1
        assert data["devices"][0]["serial_number"] == "01P000000000001"

    # 4. Connect printer to cloud
    p = Printer(
        name="Bambu Lab P1S",
        model="P1S Combo",
        connection_type="standalone",
        serial_number="01P000000000001",
    )
    session.add(p)
    session.commit()
    session.refresh(p)

    with patch("print_pilot.services.bambu_cloud_client.BambuCloudAuth.get_bind_devices") as mock_devs, \
         patch("print_pilot.services.bambu_service.BambuService.register_and_start", return_value=True):
        mock_devs.return_value = {
            "success": True,
            "devices": [
                {
                    "serial_number": "01P000000000001",
                    "name": "Bambu Lab P1S",
                    "model": "P1S",
                    "online": True,
                }
            ],
        }

        connect_res = client.post(
            f"/api/v1/printers/{p.id}/bambu/cloud/connect",
            json={
                "token": "valid_token_abc",
                "account_id": "1000000000",
                "serial_number": "01P000000000001",
                "region": "global",
            },
        )
        assert connect_res.status_code == 200
        data = connect_res.json()
        assert data["status"] == "connected"
        assert data["connection_type"] == "bambu_cloud"

        # Verify DB record
        session.refresh(p)
        assert p.connection_type == "bambu_cloud"
        assert p.cloud_user_id == "1000000000"
        assert p.api_key == "valid_token_abc"
        assert p.cloud_region == "global"


def test_bambu_cloud_test_connection_endpoint(client: TestClient, session):
    """Verify /test-connection endpoint with Bambu Cloud connection type."""
    p = Printer(
        name="Bambu Lab P1S",
        model="P1S Combo",
        connection_type="bambu_cloud",
        serial_number="01P000000000001",
        cloud_user_id="1000000000",
        api_key="valid_token_123",
        cloud_region="global",
    )
    session.add(p)
    session.commit()
    session.refresh(p)

    with patch("print_pilot.services.bambu_cloud_client.BambuCloudAuth.get_bind_devices") as mock_devs:
        mock_devs.return_value = {
            "success": True,
            "devices": [
                {
                    "serial_number": "01P000000000001",
                    "online": True,
                    "name": "Bambu P1S",
                }
            ],
        }

        res = client.post(
            f"/api/v1/printers/{p.id}/test-connection",
            json={
                "connection_type": "bambu_cloud",
                "api_key": "valid_token_123",
                "serial_number": "01P000000000001",
                "cloud_region": "global",
            },
        )
        assert res.status_code == 200
        data = res.json()
        assert data["connected"] is True
        assert data["connection_type"] == "bambu_cloud"
        assert data["device_online"] is True


def test_bambu_cloud_status_endpoint(client: TestClient, session):
    """Verify GET /printers/{id}/bambu/cloud/status returns accurate states."""
    p = Printer(
        name="Bambu Lab P1S",
        model="P1S Combo",
        connection_type="bambu_cloud",
        serial_number="01P000000000001",
        cloud_user_id="1000000000",
        api_key="valid_token_123",
        cloud_region="global",
        is_online=True,
    )
    session.add(p)
    session.commit()
    session.refresh(p)

    # 1. Connected state with active cloud client mock
    from print_pilot.services.bambu_service import get_bambu_service
    bs = get_bambu_service()

    mock_client = MagicMock()
    mock_client.is_connected = True
    mock_client.is_auth_failed = False
    bs._cloud_clients[p.id] = mock_client

    try:
        res = client.get(f"/api/v1/printers/{p.id}/bambu/cloud/status")
        assert res.status_code == 200
        data = res.json()
        assert data["status"] == "connected"
        assert data["is_configured"] is True
        assert data["client_connected"] is True
        assert data["serial_number"] == "01P000000000001"

        # 2. Auth required state when token expires
        mock_client.is_connected = False
        mock_client.is_auth_failed = True

        res2 = client.get(f"/api/v1/printers/{p.id}/bambu/cloud/status")
        assert res2.status_code == 200
        data2 = res2.json()
        assert data2["status"] == "auth_required"
        assert data2["auth_failed"] is True

    finally:
        bs.stop_printer(p.id)


def test_bambu_cloud_status_unconfigured(client: TestClient, session):
    """Verify GET /printers/{id}/bambu/cloud/status returns not_configured for standalone printer."""
    p = Printer(
        name="Ender 3",
        model="Ender 3 Pro",
        connection_type="standalone",
    )
    session.add(p)
    session.commit()
    session.refresh(p)

    res = client.get(f"/api/v1/printers/{p.id}/bambu/cloud/status")
    assert res.status_code == 200
    data = res.json()
    assert data["status"] == "not_configured"
    assert data["is_configured"] is False


def test_bambu_cloud_login_and_bind_endpoint_success(client: TestClient, session):
    """Verify atomic login and bind attaches printer to target ID without creating duplicates."""
    p = Printer(
        name="Bambu Lab P1S",
        model="P1S Combo",
        connection_type="standalone",
        serial_number="01P000000000001",
    )
    session.add(p)
    session.commit()
    session.refresh(p)
    target_id = p.id

    mock_login = {
        "success": True,
        "token": "tok_bambu_live_777",
        "user_id": "1000000000",
        "username": "TestMaker",
        "email": "sergi@example.com",
    }
    mock_devs = {
        "success": True,
        "devices": [
            {
                "serial_number": "01P000000000001",
                "name": "Bambu Lab P1S",
                "dev_model_name": "P1S",
                "online": True,
            }
        ],
    }

    with patch("print_pilot.services.bambu_cloud_client.BambuCloudAuth.login", return_value=mock_login), \
         patch("print_pilot.services.bambu_cloud_client.BambuCloudAuth.get_bind_devices", return_value=mock_devs), \
         patch("print_pilot.services.bambu_service.BambuService.register_and_start", return_value=True):

        res = client.post(
            f"/api/v1/printers/{target_id}/bambu/cloud/login-and-bind",
            json={
                "account": "sergi@example.com",
                "password": "correct_password",
                "region": "global",
                "target_serial": "01P000000000001",
            },
        )
        assert res.status_code == 200
        data = res.json()
        assert data["success"] is True
        assert data["status"] == "connected"
        assert data["user_id"] == "1000000000"
        assert data["username"] == "TestMaker"

        # Verify DB mutation
        session.refresh(p)
        assert p.id == target_id
        assert p.connection_type == "bambu_cloud"
        assert p.cloud_user_id == "1000000000"
        assert p.api_key == "tok_bambu_live_777"
        assert p.serial_number == "01P000000000001"
        assert p.is_online is False
        assert p.current_state == "syncing"

        # Verify no duplicate printer was created in database
        from sqlmodel import select
        all_printers = session.exec(select(Printer)).all()
        assert len(all_printers) == 1


def test_bambu_cloud_login_and_bind_endpoint_requires_code(client: TestClient, session):
    """Verify 2FA verification challenge returns cleanly without raising 500."""
    p = Printer(
        name="Bambu Lab P1S",
        model="P1S Combo",
        connection_type="standalone",
    )
    session.add(p)
    session.commit()
    session.refresh(p)

    mock_login = {
        "success": False,
        "requires_code": True,
        "error": "Требуется код подтверждения из эл. почты",
    }

    with patch("print_pilot.services.bambu_cloud_client.BambuCloudAuth.login", return_value=mock_login):
        res = client.post(
            f"/api/v1/printers/{p.id}/bambu/cloud/login-and-bind",
            json={
                "account": "sergi@example.com",
                "password": "some_password",
            },
        )
        assert res.status_code == 200
        data = res.json()
        assert data["success"] is False
        assert data["requires_code"] is True
        assert "код" in data["error"].lower()


def test_bambu_cloud_login_type_verify_code_handling():
    """Verify HTTP 200 with loginType: verifyCode triggers email verification and does not return success: True with None token."""
    mock_resp = MagicMock()
    mock_resp.status_code = 200
    mock_resp.json.return_value = {
        "loginType": "verifyCode",
    }

    with patch("httpx.Client.post", return_value=mock_resp), \
         patch("print_pilot.services.bambu_cloud_client.BambuCloudAuth.request_email_verification_code", return_value=True) as mock_req:
        res = BambuCloudAuth.login("sergi@example.com", "my_password")
        assert res["success"] is False
        assert res["requires_code"] is True
        assert res["code_type"] == "email"
        assert "код" in res["error"].lower()
        mock_req.assert_called_once_with("sergi@example.com", region="global")


def test_bambu_cloud_login_with_access_token_and_jwt_claims():
    """Verify modern Bambu Cloud response with accessToken extracts token and decodes UID from claims."""
    import base64
    payload_b64 = base64.urlsafe_b64encode(b'{"sub": "1000000000", "name": "TestMaker"}').decode().rstrip("=")
    fake_jwt = f"eyJhbGciOiJIUzI1NiJ9.{payload_b64}.signature"

    mock_resp = MagicMock()
    mock_resp.status_code = 200
    mock_resp.json.return_value = {
        "accessToken": fake_jwt,
    }

    with patch("httpx.Client.post", return_value=mock_resp):
        res = BambuCloudAuth.login("sergi@example.com", "my_password")
        assert res["success"] is True
        assert res["token"] == fake_jwt
        assert res["user_id"] == "1000000000"
        assert res["username"] == "TestMaker"


def test_bambu_cloud_safe_token_handling_none_or_empty():
    """Verify get_bind_devices and get_profile never raise AttributeError when token is None or empty."""
    res1 = BambuCloudAuth.get_bind_devices(None)
    assert res1["success"] is False
    assert "Токен" in res1["error"]

    res2 = BambuCloudAuth.get_bind_devices("")
    assert res2["success"] is False

    res3 = BambuCloudAuth.get_profile(None)
    assert res3["success"] is False

    res4 = BambuCloudAuth.get_profile("")
    assert res4["success"] is False


def test_bambu_cloud_status_differentiates_mqtt_and_telemetry(session):
    """Verify status is 'syncing' when MQTT is connected but no telemetry has arrived, and 'connected' once telemetry report arrives."""
    p = Printer(
        name="Bambu Lab P1S",
        model="P1S Combo",
        connection_type="bambu_cloud",
        serial_number="01P000000000001",
        cloud_user_id="1000000000",
        api_key="valid_token_123",
        cloud_region="global",
        is_online=True,
    )
    session.add(p)
    session.commit()
    session.refresh(p)

    from print_pilot.services.bambu_service import get_bambu_service
    bs = get_bambu_service()

    mock_client = MagicMock()
    mock_client.is_connected = True
    mock_client.is_auth_failed = False
    mock_client.has_telemetry = False
    bs._cloud_clients[p.id] = mock_client

    try:
        # 1. Connected to MQTT but no telemetry packet yet -> status is "syncing"
        res_syncing = bs.get_cloud_status(p.id, session=session)
        assert res_syncing["status"] == "syncing"
        assert res_syncing["client_connected"] is True
        assert res_syncing["has_telemetry"] is False

        # 2. Telemetry packet arrives -> status transitions to "connected"
        mock_client.has_telemetry = True
        res_connected = bs.get_cloud_status(p.id, session=session)
        assert res_connected["status"] == "connected"
        assert res_connected["client_connected"] is True
        assert res_connected["has_telemetry"] is True
    finally:
        bs.stop_printer(p.id)


def test_sync_printer_telemetry_bambu_cloud_does_not_force_offline(session):
    """Verify sync_printer_telemetry does not mark a bambu_cloud printer offline due to absence of local ip_address."""
    p = Printer(
        name="Bambu Lab P1S",
        model="P1S Combo",
        connection_type="bambu_cloud",
        serial_number="01P000000000001",
        cloud_user_id="1000000000",
        api_key="valid_token_123",
        cloud_region="global",
        ip_address=None,
        is_online=True,
        current_state="standby",
    )
    session.add(p)
    session.commit()
    session.refresh(p)

    from print_pilot.services.bambu_service import get_bambu_service
    bs = get_bambu_service()
    mock_client = MagicMock()
    mock_client.is_connected = True
    mock_client.get_latest_telemetry.return_value = {
        "nozzle_temper": 220.0,
        "bed_temper": 60.0,
        "mc_percent": 45,
        "gcode_state": "RUNNING",
    }
    bs._cloud_clients[p.id] = mock_client

    try:
        from print_pilot.services.telemetry_service import sync_printer_telemetry
        updated_p = sync_printer_telemetry(session, p)
        assert updated_p.is_online is True
        assert updated_p.current_state != "offline"
        mock_client.request_pushall.assert_called_once()
    finally:
        bs.stop_printer(p.id)


def test_bambu_service_records_each_observed_print_once(session):
    from datetime import timedelta
    from sqlmodel import select
    from print_pilot.core.models import PrintJob, Printer
    from print_pilot.services.bambu_service import BambuService

    printer = Printer(name="Test P1S", model="P1S")
    session.add(printer)
    session.commit()
    printer_id = printer.id
    for run in ("101", "102"):
        for state in ("RUNNING", "RUNNING", "PAUSE", "RUNNING", "FINISH", "FINISH", "RUNNING"):
            if state == "PAUSE":
                job = session.exec(select(PrintJob).where(PrintJob.notes == f"bambu:subtask:{run}")).one()
                job.timestamp -= timedelta(hours=1)
                session.commit()
            BambuService()._on_telemetry_received(printer_id, {
                "subtask_id": run, "subtask_name": "same.3mf", "gcode_state": state,
            }, session=session)
    jobs = session.exec(select(PrintJob).where(PrintJob.printer_id == printer_id)).all()
    assert len(jobs) == 2
    assert all(job.status == "bambu_pending" and job.spool_id is None for job in jobs)
    assert [job.print_duration_hours for job in jobs] == [1, 1]
    assert session.get(Printer, printer_id).total_print_hours == 2


def test_bambu_service_ams_tray_now_mapped_correctly(session):
    """Verify live AMS telemetry passes tray_now to parse_ams_trays to set is_active on the current tray."""
    p = Printer(
        name="Bambu Lab P1S",
        model="P1S Combo",
        connection_type="bambu_cloud",
        serial_number="01P000000000001",
    )
    session.add(p)
    session.commit()
    session.refresh(p)

    from print_pilot.services.bambu_service import get_bambu_service
    bs = get_bambu_service()

    telemetry = {
        "ams": {
            "ams": [
                {
                    "id": "0",
                    "tray": [
                        {"id": "0", "tray_color": "FF0000FF", "tray_sub_brands": "PLA"},
                        {"id": "1", "tray_color": "00FF00FF", "tray_sub_brands": "PETG"},
                    ],
                }
            ]
        },
        "tray_now": "0",
        "gcode_state": "RUNNING",
    }

    try:
        bs._on_telemetry_received(p.id, telemetry, session=session)
        session.refresh(p)
        trays = json.loads(p.ams_data)
        assert len(trays) == 2
        assert trays[0]["is_active"] is True
        assert trays[1]["is_active"] is False
    finally:
        bs.stop_printer(p.id)


def test_parse_ams_trays_no_fake_materials_for_empty_slots():
    """Verify empty AMS slots (-1 remain, zero tag_uid) do not receive fake PLA materials."""
    from print_pilot.services.bambu_client import parse_ams_trays
    raw_payload = {
        "print": {
            "ams": {
                "ams": [
                    {
                        "id": "0",
                        "tray": [
                            {"id": "0", "tray_type": "PETG", "tray_sub_brands": "PETG Basic", "remain": 39, "tag_uid": "TEST-RFID-0001"},
                            {"id": "1", "tray_type": "PLA", "tray_sub_brands": "", "remain": -1, "tag_uid": "0000000000000000"},
                            {"id": "2", "tray_type": "PLA", "tray_sub_brands": "", "remain": -1, "tag_uid": "0000000000000000"},
                            {"id": "3", "tray_type": "PLA", "tray_sub_brands": "PLA Basic", "remain": 0, "tag_uid": "TEST-RFID-0002"},
                        ]
                    }
                ]
            },
            "tray_now": "0"
        }
    }
    trays = parse_ams_trays(raw_payload)
    assert len(trays) == 4
    # Slot A1: Loaded PETG
    assert trays[0]["slot_label"] == "A1"
    assert trays[0]["material"] == "PETG"
    assert trays[0]["state"] == "loaded"
    assert trays[0]["remain"] == 39
    assert trays[0]["is_active"] is True

    # Slot A2: Empty, no fake PLA
    assert trays[1]["slot_label"] == "A2"
    assert trays[1]["material"] == ""
    assert trays[1]["state"] == "empty"
    assert trays[1]["remain"] is None

    # Slot A3: Empty, no fake PLA
    assert trays[2]["slot_label"] == "A3"
    assert trays[2]["material"] == ""
    assert trays[2]["state"] == "empty"
    assert trays[2]["remain"] is None

    # Slot A4: Empty spool (0%)
    assert trays[3]["slot_label"] == "A4"
    assert trays[3]["material"] == "PLA"
    assert trays[3]["remain"] == 0


def test_bambu_telemetry_preserves_manual_hours_with_unverified_time(session):
    p = Printer(
        name="Bambu Lab P1S",
        model="P1S Combo",
        connection_type="bambu_cloud",
        serial_number="01P000000000001",
        total_print_hours=140.0,
    )
    session.add(p)
    session.commit()
    session.refresh(p)

    from print_pilot.services.bambu_service import get_bambu_service
    bs = get_bambu_service()

    telemetry = {
        "nozzle_temper": 215.0,
        "bed_temper": 60.0,
        "gcode_state": "RUNNING",
        "total_print_time": 600,
    }
    try:
        bs._on_telemetry_received(p.id, telemetry, session=session)
        session.refresh(p)
        assert p.hotend_temp == 215.0
        assert p.bed_temp == 60.0
        assert p.total_print_hours == 140.0
    finally:
        bs.stop_printer(p.id)


def test_bambu_cloud_diagnostics_exposure(client: TestClient, session):
    """Verify GET /api/v1/printers/{id}/bambu/cloud/status exposes safe diagnostics."""
    p = Printer(
        name="Bambu Lab P1S",
        model="P1S Combo",
        connection_type="bambu_cloud",
        serial_number="01P000000000001",
        cloud_user_id="1000000000",
        api_key="valid_token_123",
        cloud_region="global",
    )
    session.add(p)
    session.commit()
    session.refresh(p)

    from print_pilot.services.bambu_service import get_bambu_service
    bs = get_bambu_service()
    mock_client = MagicMock()
    mock_client.is_connected = True
    mock_client.has_telemetry = True
    mock_client.is_auth_failed = False
    mock_client.get_diagnostics.return_value = {
        "mqtt_connected": True,
        "broker": "us.mqtt.bambulab.com:8883",
        "report_topic": "device/01P000000000001/report",
        "last_connack": {"rc": 0, "status": "Granted QoS (0)"},
        "last_suback": {"mid": 1, "status": "Subscribed"},
        "messages_count": 42,
    }
    bs._cloud_clients[p.id] = mock_client

    try:
        res = client.get(f"/api/v1/printers/{p.id}/bambu/cloud/status")
        assert res.status_code == 200
        data = res.json()
        assert "diagnostics" in data
        diag = data["diagnostics"]
        assert diag["mqtt_connected"] is True
        assert diag["last_connack"]["rc"] == 0
        assert diag["messages_count"] == 42
        # Verify no token in diagnostics
        assert "valid_token_123" not in str(data)
    finally:
        bs.stop_printer(p.id)

