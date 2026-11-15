from sqlmodel import select

from print_pilot.core.models import AmsPendingSpool, AmsSpoolBinding, PhysicalSpool, Spool
from print_pilot.services.ams_sync_service import AmsSyncService


def unknown_tray(tray_id: int = 0) -> dict:
    return {
        "unit_id": 0,
        "tray_id": tray_id,
        "tag_uid": None,
        "remain": None,
        "remain_percent": 63,
        "source_unit": "percent",
        "weight_netto": None,
        "pending_only": True,
        "state": "loaded",
        "material": "PLA",
        "color_hex": "#112233",
        "sub_brand": "Generic PLA",
    }


def test_sync_api_returns_pending_without_inventing_inventory(client, session, seed_data):
    printer = seed_data["printer"]
    AmsSyncService.sync_telemetry(session, printer.id, [{
        **unknown_tray(), "weight_netto": None,
    }])

    response = client.get(f"/api/v1/printers/{printer.id}/bambu/ams/sync")

    assert response.status_code == 200
    data = response.json()
    assert data["source"] == "TELEMETRY_P1S"
    assert len(data["pending"]) == 1
    assert data["pending"][0]["remain_percent"] == 63
    assert data["pending"][0]["slot_label"] == "A1"
    assert data["available_physical_spools"] == []
    assert session.exec(select(PhysicalSpool)).all() == []


def test_resolve_api_creates_physical_spool_using_measured_percentage(client, session, seed_data):
    printer = seed_data["printer"]
    AmsSyncService.sync_telemetry(session, printer.id, [unknown_tray()])
    pending_id = session.exec(select(AmsPendingSpool)).one().id

    response = client.post(
        f"/api/v1/printers/{printer.id}/bambu/ams/pending/{pending_id}",
        json={"action": "new", "attributes": {
            "brand": "Generic", "material": "PLA", "color_name": "Blue",
            "weight_netto": 1000,
        }},
    )

    assert response.status_code == 200
    assert response.json()["status"] == "resolved"
    physical = session.exec(select(PhysicalSpool)).one()
    assert physical.weight_remaining == 630
    assert session.get(Spool, physical.spool_id).weight_remaining == 630
    assert client.get(f"/api/v1/printers/{printer.id}/bambu/ams/sync").json()["pending"] == []


def test_resolve_api_binds_existing_physical_spool(client, session, seed_data):
    printer = seed_data["printer"]
    catalog = seed_data["spool"]
    physical = PhysicalSpool(spool_id=catalog.id, weight_netto=1000, weight_remaining=800)
    session.add(physical)
    session.commit()
    session.refresh(physical)
    AmsSyncService.sync_telemetry(session, printer.id, [unknown_tray()])
    pending_id = session.exec(select(AmsPendingSpool)).one().id

    available = client.get(f"/api/v1/printers/{printer.id}/bambu/ams/sync").json()["available_physical_spools"]
    assert available == [{
        "id": physical.id, "spool_id": catalog.id, "brand": catalog.brand,
        "material": catalog.material, "color_name": catalog.color_name,
        "color_hex": catalog.color_hex, "rfid_uid": None,
        "initial_weight": 1000, "remaining_weight": 800,
    }]
    response = client.post(
        f"/api/v1/printers/{printer.id}/bambu/ams/pending/{pending_id}",
        json={"action": "existing", "physical_spool_id": physical.id},
    )

    assert response.status_code == 200
    session.refresh(physical)
    assert physical.weight_remaining == 630
    binding = session.exec(select(AmsSpoolBinding)).one()
    assert binding.physical_spool_id == physical.id
    assert binding.is_active is True


def test_resolve_api_rejects_cross_printer_pending_and_invalid_payload(client, session, seed_data):
    printer = seed_data["printer"]
    AmsSyncService.sync_telemetry(session, printer.id, [unknown_tray()])
    pending_id = session.exec(select(AmsPendingSpool)).one().id

    assert client.post(f"/api/v1/printers/999/bambu/ams/pending/{pending_id}", json={"action": "later"}).status_code == 404
    assert client.post(f"/api/v1/printers/{printer.id}/bambu/ams/pending/{pending_id}", json={"action": "invalid"}).status_code == 400


def test_sync_api_unknown_printer_is_404(client):
    assert client.get("/api/v1/printers/999/bambu/ams/sync").status_code == 404
