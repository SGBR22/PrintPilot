import pytest
from sqlmodel import select

from print_pilot.core.models import AmsPendingSpool, PhysicalSpool, Printer, Spool
from print_pilot.services.ams_sync_service import AmsSyncService
from print_pilot.services.bambu_client import parse_ams_trays


def raw_tray(tag_uid: str, remain: int, tray_id: str = "0") -> dict:
    return {
        "id": tray_id,
        "tag_uid": tag_uid,
        "remain": str(remain),
        "tray_type": "PLA",
        "tray_sub_brands": "Bambu PLA Basic",
        "tray_color": "112233FF",
    }


@pytest.mark.parametrize("remain", [-1, 0, None])
def test_manual_ams_material_is_loaded_without_rfid_or_brand(remain):
    tray = parse_ams_trays({"ams": [{"id": "0", "tray": [{
        "id": "1", "tray_type": "petg", "tag_uid": "0000000000000000", "remain": remain,
    }]}]})[0]
    assert tray["state"] == "loaded"
    assert tray["material"] == "PETG"
    assert tray["remain_percent"] == (0 if remain == 0 else None)


def test_parser_preserves_rfid_and_percent_without_claiming_grams():
    parsed = parse_ams_trays({"ams": [{"id": "0", "tray": [raw_tray("RFID-1", 63)]}]})

    assert len(parsed) == 1
    assert parsed[0]["tag_uid"] == "RFID-1"
    assert parsed[0]["remain_percent"] == 63
    assert parsed[0]["remain"] == 63  # raw parser value is still percent


@pytest.mark.parametrize("raw_remain", [None, "invalid", "-1"])
def test_parser_keeps_unavailable_weight_unknown_for_recognized_rfid(raw_remain):
    parsed = parse_ams_trays({"ams": [{"id": "0", "tray": [raw_tray("RFID-1", raw_remain)]}]})

    assert parsed[0]["tag_uid"] == "RFID-1"
    assert parsed[0]["state"] == "loaded"
    assert parsed[0]["remain_percent"] is None


def test_live_percentage_maps_to_grams_only_for_known_physical_spool(session, seed_data):
    printer = seed_data["printer"]
    physical = PhysicalSpool(spool_id=seed_data["spool"].id, tag_uid="RFID-KNOWN",
                             weight_netto=1000, weight_remaining=900)
    session.add(physical)
    session.commit()

    AmsSyncService.sync_telemetry(
        session, printer.id,
        [{"unit_id": 0, "tray_id": 0, "tag_uid": "RFID-KNOWN", "remain_percent": 63,
          "state": "loaded", "material": "PLA", "color_hex": "#112233"}],
    )

    session.refresh(physical)
    assert physical.weight_remaining == pytest.approx(630)
    assert session.get(Spool, seed_data["spool"].id).weight_remaining == pytest.approx(630)


def test_unknown_live_rfid_creates_pending_without_fabricated_weight(session, seed_data):
    printer = seed_data["printer"]
    AmsSyncService.sync_telemetry(
        session, printer.id,
        [{"unit_id": 0, "tray_id": 1, "tag_uid": "RFID-UNKNOWN", "remain_percent": 63,
          "state": "loaded", "material": "PLA", "color_hex": "#112233"}],
    )

    pending = session.exec(select(AmsPendingSpool)).one()
    assert pending.status == "pending"
    assert session.exec(select(PhysicalSpool)).all() == []
    assert len(session.exec(select(Spool)).all()) == 1  # fixture only


def test_pending_gram_measurement_is_preserved_when_creating_new_spool(session, seed_data):
    printer = seed_data["printer"]
    AmsSyncService.sync_trays(session, printer.id, [{
        "unit_id": 0, "tray_id": 2, "tag_uid": None, "remain": 300,
        "weight_netto": 1000, "state": "loaded", "material": "PLA",
        "color_hex": "#112233",
    }])
    pending = session.exec(select(AmsPendingSpool)).one()

    AmsSyncService.resolve_pending(session, pending.id, "new", attributes={
        "brand": "New", "material": "PLA", "color_name": "Blue",
    })

    physical = session.exec(select(PhysicalSpool)).one()
    assert physical.weight_remaining == pytest.approx(300)


def test_pending_gram_measurement_updates_selected_existing_spool(session, seed_data):
    printer = seed_data["printer"]
    existing = PhysicalSpool(spool_id=seed_data["spool"].id, tag_uid=None,
                             weight_netto=1000, weight_remaining=800)
    session.add(existing)
    session.commit()
    AmsSyncService.sync_trays(session, printer.id, [{
        "unit_id": 0, "tray_id": 2, "tag_uid": None, "remain": 300,
        "weight_netto": 1000, "state": "loaded", "material": "PLA",
        "color_hex": "#112233",
    }])
    pending = session.exec(select(AmsPendingSpool)).one()

    AmsSyncService.resolve_pending(session, pending.id, "existing", physical_spool_id=existing.id)

    session.refresh(existing)
    assert existing.weight_remaining == pytest.approx(300)


def test_bind_legacy_warehouse_spool_without_creating_second_catalog_entry(session, seed_data):
    printer = seed_data["printer"]
    spool = seed_data["spool"]
    AmsSyncService.sync_telemetry(session, printer.id, [{
        "tray_id": 0, "material": "PLA", "color_hex": "#112233", "remain_percent": 30,
    }])
    pending = session.exec(select(AmsPendingSpool)).one()
    for _ in range(2):
        AmsSyncService.resolve_pending(session, pending.id, "existing", physical_spool_id=-spool.id)
    physical = session.exec(select(PhysicalSpool)).one()
    assert physical.spool_id == spool.id
    assert physical.weight_remaining == 300
    assert spool.physical_count == 1


def test_partial_live_snapshot_does_not_deactivate_other_slots(session, seed_data):
    printer = seed_data["printer"]
    known = PhysicalSpool(spool_id=seed_data["spool"].id, tag_uid="RFID-KNOWN",
                          weight_netto=1000, weight_remaining=1000)
    session.add(known)
    session.commit()
    AmsSyncService.sync_telemetry(session, printer.id, [
        {"unit_id": 0, "tray_id": 0, "tag_uid": "RFID-KNOWN", "remain_percent": 100,
         "state": "loaded", "material": "PLA", "color_hex": "#112233"},
    ])

    AmsSyncService.sync_telemetry(session, printer.id, [
        {"unit_id": 0, "tray_id": 1, "tag_uid": "RFID-UNKNOWN", "remain_percent": 50,
         "state": "loaded", "material": "PLA", "color_hex": "#112233"},
    ])

    from print_pilot.core.models import AmsSpoolBinding
    binding = session.exec(select(AmsSpoolBinding)).one()
    assert binding.is_active is True
    assert binding.tray_id == 0
