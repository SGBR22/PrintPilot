"""Bambu MQTT decoder and dashboard endpoints (synthetic payloads, no network)."""

import pytest

from print_pilot.core.models import Printer
from print_pilot.services import bambu_decoder as dec
from print_pilot.services.bambu_service import get_bambu_service

PRINT = {
    "gcode_state": "RUNNING",
    "subtask_name": "benchy.gcode.3mf",
    "mc_percent": 42,
    "mc_remaining_time": 75,
    "layer_num": 120,
    "total_layer_num": 300,
    "nozzle_temper": 219.6,
    "nozzle_target_temper": 220,
    "bed_temper": 60.1,
    "bed_target_temper": 60,
    "chamber_temper": 5,
    "cooling_fan_speed": "15",
    "big_fan1_speed": "8",
    "big_fan2_speed": "0",
    "heatbreak_fan_speed": "15",
    "spd_lvl": 3,
    "spd_mag": 124,
    "stg_cur": 0,
    "nozzle_diameter": "0.4",
    "nozzle_type": "hardened_steel",
    "k": "0.0440",
    "sdcard": True,
    "wifi_signal": "-39dBm",
    "home_flag": 6505880,
    "net": {"info": [{"ip": 3456149696, "mask": 16777215}, {"ip": 0, "mask": 0}]},
    "lights_report": [{"node": "chamber_light", "mode": "on"}],
    "ipcam": {"ipcam_dev": "1", "ipcam_record": "enable", "timelapse": "disable"},
    "hms": [{"attr": 0x03000100, "code": 0x00010001}],
    "print_error": 0,
    "ams": {
        "tray_now": "1",
        "tray_exist_bits": "3",
        "ams": [{
            "id": "0", "humidity": "3", "humidity_raw": "25", "temp": "31.0",
            "tray": [
                {"id": "0", "tray_type": "PETG", "tray_sub_brands": "PETG Basic", "tray_color": "FFFFFFFF",
                 "remain": 40, "tray_weight": "1000", "total_len": 330000, "k": 0.044,
                 "nozzle_temp_min": "230", "nozzle_temp_max": "260", "tag_uid": "92A8583200000100",
                 "tray_uuid": "AF23B8B9F39B49489EF3A01E9CE540F3"},
                {"id": "1", "tray_type": "PLA", "tray_color": "FF0000FF", "remain": 90, "tray_weight": "1000",
                 "tag_uid": "0000000000000000", "tray_uuid": "00000000000000000000000000000000"},
                {"id": "2", "tray_type": "", "tray_color": "00000000", "remain": 0},
            ],
        }],
    },
}

INFO = {"module": [
    {"name": "ota", "product_name": "Bambu Lab P1S", "sn": "01P00C000000000", "sw_ver": "01.10.00.00", "hw_ver": "OTA"},
    {"name": "ams/0", "product_name": "AMS (1)", "sn": "00600A000000000", "sw_ver": "01.00.06.83", "hw_ver": "AMS08"},
]}


def test_fan_gear_is_converted_to_percent():
    assert dec.fan_percent("15") == 100
    assert dec.fan_percent("8") == 53
    assert dec.fan_percent("0") == 0
    assert dec.fan_percent(None) is None
    assert dec.fan_percent("bad") is None


def test_ip_is_little_endian_integer():
    assert dec.decode_ipv4(3456149696) == "192.168.0.206"
    assert dec.decode_ipv4(16777215) == "255.255.255.0"
    assert dec.decode_ipv4(0) is None


@pytest.mark.parametrize("raw,dbm", [("-39dBm", -39), (-70, -70), (None, None), ("n/a", None)])
def test_parse_dbm(raw, dbm):
    assert dec.parse_dbm(raw) == dbm


def test_wifi_quality_is_clamped():
    assert dec.wifi_quality(-30) == 100
    assert dec.wifi_quality(-20) == 100
    assert dec.wifi_quality(-60) == 50
    assert dec.wifi_quality(-120) == 0
    assert dec.wifi_quality(None) is None


def test_dashboard_core_sections():
    d = dec.build_dashboard(1, PRINT, INFO, connected=True)
    assert d["available"] is True and d["connected"] is True
    assert d["device"]["model"] == "Bambu Lab P1S" and d["device"]["firmware"] == "01.10.00.00"
    assert d["state"]["label"] == "Печать" and d["state"]["stage_label"] == "Печать"
    assert d["job"]["progress"] == 42 and d["job"]["remaining_minutes"] == 75
    assert d["job"]["speed_label"] == "Спортивный" and d["job"]["speed_percent"] == 124
    assert d["temperatures"]["nozzle"] == {"current": 219.6, "target": 220.0}
    assert d["fans"] == {"part": 100, "aux": 53, "chamber": 0, "heatbreak": 100}
    assert d["hardware"]["nozzle_type_label"] == "Закалённая сталь"
    assert d["hardware"]["light_on"] is True
    assert d["camera"]["recording"] is True and d["camera"]["timelapse"] is False
    assert d["network"]["ip"] == "192.168.0.206" and d["network"]["wifi_dbm"] == -39
    assert d["hms"][0]["code"] == "0300_0100_0001_0001"
    assert d["hms"][0]["severity"] == "Критично"


def test_p1s_chamber_placeholder_is_not_shown_as_a_reading():
    d = dec.build_dashboard(1, PRINT, INFO)
    assert d["temperatures"]["chamber"] == {"available": False, "current": None}


def test_chamber_is_reported_for_models_with_a_sensor():
    info = {"module": [{"name": "ota", "product_name": "Bambu Lab X1 Carbon"}]}
    d = dec.build_dashboard(1, PRINT, info)
    assert d["temperatures"]["chamber"] == {"available": True, "current": 5.0}


def test_flags_match_verified_bits():
    flags = dec.decode_flags(6505880)
    assert flags["voltage_220v"] is True and flags["auto_recovery"] is True
    assert flags["homed_x"] is False and flags["wired_network"] is False
    assert dec.decode_flags(None) == {}


def test_ams_trays_humidity_and_active_slot():
    ams = dec.build_dashboard(1, PRINT, INFO)["ams"]
    unit = ams["units"][0]
    assert unit["humidity_percent"] == 25 and unit["humidity_level"] == 3 and unit["temperature"] == 31.0
    petg, pla, empty = unit["trays"]
    assert petg["material"] == "PETG" and petg["rfid"] is True
    assert petg["remaining_g_estimate"] == 400 and petg["length_m"] == 330.0
    assert pla["rfid"] is False and pla["uuid"] is None and pla["is_active"] is True
    assert empty["state"] == "empty"
    assert ams["active_label"] == "AMS 1 · слот 2"


def test_no_telemetry_is_reported_not_invented():
    d = dec.build_dashboard(7, {}, None, connected=True)
    assert d["available"] is False and "reason" in d
    assert "temperatures" not in d


def test_idle_printer_has_no_remaining_time_or_error():
    idle = {**PRINT, "gcode_state": "IDLE", "mc_remaining_time": 0, "print_error": 0}
    d = dec.build_dashboard(1, idle, INFO)
    assert d["job"]["remaining_minutes"] is None and d["state"]["error"] is None


def test_print_error_is_formatted():
    d = dec.build_dashboard(1, {**PRINT, "print_error": 0x03008003}, INFO)
    assert d["state"]["error"]["code"] == "0300-8003"


def test_raw_view_masks_secrets_and_flattens():
    raw = dec.build_raw_view({"nozzle_temper": 20, "net": {"info": [{"ip": 5}]}, "access_code": "123", "ssid": "home"}, INFO)
    assert raw["fields"]["print.nozzle_temper"] == 20
    assert raw["fields"]["print.net.info[0].ip"] == 5
    assert raw["fields"]["print.access_code"] == "<скрыто>" and raw["fields"]["print.ssid"] == "<скрыто>"
    assert raw["fields"]["info.module[0].sw_ver"] == "01.10.00.00"
    assert raw["count"] == len(raw["fields"])


# ------------------------------------------------------------------ endpoints
def make_printer(session, **overrides) -> Printer:
    data = dict(name="P1S", model="Bambu Lab P1S", connection_type="bambu_local",
                ip_address="192.168.0.206", serial_number="01P00C000000000", is_online=True)
    data.update(overrides)
    printer = Printer(**data)
    session.add(printer)
    session.commit()
    session.refresh(printer)
    return printer


def test_dashboard_endpoint_decodes_live_snapshot(client, session, monkeypatch):
    printer = make_printer(session)
    monkeypatch.setattr(get_bambu_service(), "get_live_snapshot",
                        lambda pid: {"print": PRINT, "info": INFO, "connected": True})
    response = client.get(f"/api/v1/printers/{printer.id}/bambu/dashboard")
    assert response.status_code == 200
    assert response.json()["fans"]["aux"] == 53


def test_dashboard_endpoint_without_telemetry_is_unavailable(client, session, monkeypatch):
    printer = make_printer(session)
    monkeypatch.setattr(get_bambu_service(), "get_live_snapshot",
                        lambda pid: {"print": {}, "info": {}, "connected": False})
    body = client.get(f"/api/v1/printers/{printer.id}/bambu/dashboard").json()
    assert body["available"] is False


def test_raw_endpoint_masks_secrets(client, session, monkeypatch):
    printer = make_printer(session)
    monkeypatch.setattr(get_bambu_service(), "get_live_snapshot",
                        lambda pid: {"print": {**PRINT, "access_code": "secret"}, "info": INFO, "connected": True})
    body = client.get(f"/api/v1/printers/{printer.id}/bambu/raw").json()
    assert body["fields"]["print.access_code"] == "<скрыто>"
    assert "secret" not in str(body)


def test_dashboard_is_bambu_only(client, session):
    printer = make_printer(session, connection_type="moonraker", name="Voron")
    assert client.get(f"/api/v1/printers/{printer.id}/bambu/dashboard").status_code == 400
    assert client.get("/api/v1/printers/9999/bambu/dashboard").status_code == 404
