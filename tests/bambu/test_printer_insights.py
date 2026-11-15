"""Bed mesh, temperature history and camera endpoints (no real network)."""

import pytest

from print_pilot.core.models import Printer
from print_pilot.services import printer_insights


@pytest.fixture(autouse=True)
def clean_history():
    printer_insights.clear_history()
    yield
    printer_insights.clear_history()


def make_printer(session, **overrides) -> Printer:
    data = dict(
        name="Klipper Voron", model="Voron 2.4", connection_type="moonraker",
        ip_address="192.168.1.50", port=7125, is_online=True,
        hotend_temp=210.0, target_hotend_temp=215.0, bed_temp=60.0, target_bed_temp=60.0,
    )
    data.update(overrides)
    printer = Printer(**data)
    session.add(printer)
    session.commit()
    session.refresh(printer)
    return printer


MESH_STATUS = {
    "bed_mesh": {
        "profile_name": "default",
        "profiles": {"default": {}, "hot": {}},
        "mesh_min": [10.0, 10.0],
        "mesh_max": [230.0, 230.0],
        "probed_matrix": [[0.10, 0.05, 0.0], [0.05, -0.05, -0.10], [0.0, -0.10, -0.20]],
    }
}


def test_parse_bed_mesh_reports_stats():
    result = printer_insights.parse_bed_mesh(MESH_STATUS)
    assert result["available"] is True
    assert result["profile"] == "default"
    assert result["profiles"] == ["default", "hot"]
    assert result["stats"]["min"] == -0.2
    assert result["stats"]["max"] == 0.1
    assert result["stats"]["range"] == 0.3


@pytest.mark.parametrize("status", [{}, {"bed_mesh": {}}, {"bed_mesh": {"probed_matrix": [[0.0, 0.0], [0.0, 0.0]]}}])
def test_parse_bed_mesh_without_mesh_is_unavailable_not_invented(status):
    result = printer_insights.parse_bed_mesh(status)
    assert result["available"] is False
    assert "matrix" not in result


def test_bed_mesh_endpoint_uses_moonraker_data(client, session, monkeypatch):
    printer = make_printer(session)
    seen = {}

    def fake_fetch(url, headers=None, timeout=4.0):
        seen["url"] = url
        return {"result": {"status": MESH_STATUS}}

    monkeypatch.setattr(printer_insights, "_fetch_json", fake_fetch)
    response = client.get(f"/api/v1/printers/{printer.id}/bed-mesh")
    assert response.status_code == 200
    assert response.json()["stats"]["range"] == 0.3
    assert seen["url"] == "http://192.168.1.50:7125/printer/objects/query?bed_mesh"


@pytest.mark.parametrize("conn", ["bambu_local", "bambu_cloud", "octoprint", "offline"])
def test_bed_mesh_unavailable_for_other_printers(client, session, monkeypatch, conn):
    printer = make_printer(session, connection_type=conn)
    monkeypatch.setattr(printer_insights, "_fetch_json", lambda *a, **k: pytest.fail("must not hit network"))
    body = client.get(f"/api/v1/printers/{printer.id}/bed-mesh").json()
    assert body["available"] is False
    assert body["reason"]


def test_bed_mesh_network_failure_is_502(client, session, monkeypatch):
    printer = make_printer(session)

    def boom(*args, **kwargs):
        raise OSError("timeout")

    monkeypatch.setattr(printer_insights, "_fetch_json", boom)
    assert client.get(f"/api/v1/printers/{printer.id}/bed-mesh").status_code == 502


def test_endpoints_404_for_unknown_printer(client):
    for path in ("bed-mesh", "temperature-history", "camera", "camera/snapshot"):
        assert client.get(f"/api/v1/printers/999/{path}").status_code == 404


def test_temperature_history_records_only_real_online_samples(client, session):
    printer = make_printer(session)
    printer_insights.record_temperatures(printer)
    printer.hotend_temp = 212.5
    printer_insights.record_temperatures(printer)

    offline = make_printer(session, name="Off", is_online=False)
    printer_insights.record_temperatures(offline)
    empty = make_printer(session, name="NoTemps", hotend_temp=None, bed_temp=None)
    printer_insights.record_temperatures(empty)

    body = client.get(f"/api/v1/printers/{printer.id}/temperature-history").json()
    assert [s["hotend"] for s in body["samples"]] == [210.0, 212.5]
    assert body["since"] == body["samples"][0]["t"]
    assert client.get(f"/api/v1/printers/{offline.id}/temperature-history").json()["samples"] == []
    assert client.get(f"/api/v1/printers/{empty.id}/temperature-history").json()["samples"] == []


def test_temperature_history_is_bounded(session):
    printer = make_printer(session)
    for _ in range(printer_insights.HISTORY_LIMIT + 25):
        printer_insights.record_temperatures(printer)
    assert len(printer_insights.get_temperature_history(printer.id)["samples"]) == printer_insights.HISTORY_LIMIT


def test_camera_unavailable_for_bambu(client, session):
    printer = make_printer(session, connection_type="bambu_local")
    body = client.get(f"/api/v1/printers/{printer.id}/camera").json()
    assert body["available"] is False
    assert client.get(f"/api/v1/printers/{printer.id}/camera/snapshot").status_code == 404


def test_camera_snapshot_rejects_foreign_host(client, session, monkeypatch):
    printer = make_printer(session)
    webcams = {"result": {"webcams": [{"enabled": True, "snapshot_url": "http://169.254.169.254/latest/meta-data"}]}}
    monkeypatch.setattr(printer_insights, "_fetch_json", lambda *a, **k: webcams)
    response = client.get(f"/api/v1/printers/{printer.id}/camera/snapshot")
    assert response.status_code == 404
    assert "вне хоста" in response.json()["detail"]


class _Response:
    def __init__(self, content_type, body):
        self._content_type, self._body = content_type, body
        self.headers = self

    def get_content_type(self):
        return self._content_type

    def read(self, limit):
        return self._body

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False


def _opener(response, opened):
    class Opener:
        def open(self, request, timeout):
            opened["url"] = request.full_url
            return response

    return lambda: Opener()


def test_camera_snapshot_proxies_image(client, session, monkeypatch):
    printer = make_printer(session)
    webcams = {"result": {"webcams": [{"enabled": True, "snapshot_url": "/webcam/?action=snapshot"}]}}
    monkeypatch.setattr(printer_insights, "_fetch_json", lambda *a, **k: webcams)
    opened = {}
    monkeypatch.setattr(printer_insights, "_get_isolated_opener", _opener(_Response("image/jpeg", b"\xff\xd8jpeg"), opened))

    response = client.get(f"/api/v1/printers/{printer.id}/camera/snapshot")
    assert response.status_code == 200
    assert response.headers["content-type"] == "image/jpeg"
    assert response.content == b"\xff\xd8jpeg"
    assert opened["url"] == "http://192.168.1.50:7125/webcam/?action=snapshot"


def test_camera_snapshot_rejects_non_image(client, session, monkeypatch):
    printer = make_printer(session)
    webcams = {"result": {"webcams": [{"snapshot_url": "/snap"}]}}
    monkeypatch.setattr(printer_insights, "_fetch_json", lambda *a, **k: webcams)
    monkeypatch.setattr(printer_insights, "_get_isolated_opener", _opener(_Response("text/html", b"<html>"), {}))
    assert client.get(f"/api/v1/printers/{printer.id}/camera/snapshot").status_code == 404
