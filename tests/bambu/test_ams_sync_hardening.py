import json

import pytest
from sqlmodel import select

from print_pilot.core.models import AmsPendingSpool, AmsPrintRun, AmsSpoolBinding, PhysicalSpool, Spool, StockMovement
from print_pilot.services.ams_sync_service import AmsSyncService
from print_pilot.services.bambu_client import complete_ams_snapshot, parse_ams_trays


def tray(slot=0, tag="A1B2C3D4E5F60708", **changes):
    return {
        "unit_id": 0, "tray_id": slot, "tag_uid": tag, "material": "PLA",
        "color_hex": "#112233", "brand": "Fixture brand", "series": "Fixture series",
        "diameter": 1.75, "weight_netto": 1000, "remain": 800,
        **changes,
    }


@pytest.mark.parametrize("unknown", [-1, "?", 101, float("nan"), True, None])
def test_unknown_percent_preserves_stock_and_rfidless_slot_still_updates(session, seed_data, unknown):
    printer_id = seed_data["printer"].id
    AmsSyncService.sync_trays(session, printer_id, [tray(), tray(1, None, remain=800)])
    pending_no_rfid = session.exec(select(AmsPendingSpool).where(AmsPendingSpool.tray_id == 1)).one()
    AmsSyncService.resolve_pending(session, pending_no_rfid.id, "new", attributes={
        "brand": "Fixture brand", "series": "Fixture series", "material": "PLA", "color_name": "#112233",
        "color_hex": "#112233", "weight_netto": 1000,
    })
    AmsSyncService.sync_telemetry(session, printer_id, [
        tray(remain_percent=unknown), tray(1, None, remain_percent=65),
    ])

    physical = session.exec(select(PhysicalSpool).order_by(PhysicalSpool.id)).all()
    assert physical[0].tag_uid == "A1B2C3D4E5F60708"
    assert physical[0].weight_remaining == 800
    assert physical[1].tag_uid is None
    assert physical[1].weight_remaining == 650
    assert session.get(Spool, physical[1].spool_id).weight_remaining == 1450
    changes = session.exec(select(StockMovement).where(StockMovement.delta_grams < 0)).all()
    assert [(row.physical_spool_id, row.delta_grams) for row in changes] == [(physical[1].id, -150)]


def test_zero_gram_measurement_archives_known_physical_and_keeps_binding(session, seed_data):
    printer_id = seed_data["printer"].id
    AmsSyncService.sync_trays(session, printer_id, [tray()])
    spool = session.exec(select(PhysicalSpool)).one()
    # Direct sync_trays input represents a trusted gram measurement; MQTT percent
    # snapshots are not permitted to create this archive transition.
    AmsSyncService.sync_trays(session, printer_id, [tray(remain=0)])
    assert spool.is_archived
    assert session.get(Spool, spool.spool_id).physical_count == 0
    assert session.exec(select(AmsSpoolBinding)).one().is_active
    assert spool.weight_remaining == 0


def test_repeat_rfidless_later_is_idempotent_and_new_confirmation_uses_exact_catalog(session, seed_data):
    printer_id = seed_data["printer"].id
    AmsSyncService.sync_trays(session, printer_id, [tray(), tray(1, None, remain=350)])
    pending = session.exec(select(AmsPendingSpool)).one()
    AmsSyncService.resolve_pending(session, pending.id, "later")
    AmsSyncService.sync_trays(session, printer_id, [tray(1, None, remain=350)])
    assert session.exec(select(AmsPendingSpool)).one().status == "later"
    assert len(session.exec(select(PhysicalSpool)).all()) == 1

    AmsSyncService.resolve_pending(session, pending.id, "new")
    physical = session.exec(select(PhysicalSpool).order_by(PhysicalSpool.id)).all()
    assert physical[0].spool_id == physical[1].spool_id
    assert session.get(Spool, physical[0].spool_id).weight_remaining == 1150

    AmsSyncService.sync_trays(session, printer_id, [tray(2, "E1F2A3B4C5D60718", series="Other series")])
    other = session.exec(select(PhysicalSpool).where(PhysicalSpool.tag_uid == "E1F2A3B4C5D60718")).one()
    assert other.spool_id != physical[0].spool_id


def test_confirmation_of_binding_cannot_apply_consumption_held_by_pending_print(session, seed_data):
    printer_id = seed_data["printer"].id
    AmsSyncService.sync_trays(session, printer_id, [tray(tag=None, remain=900)])
    original = session.exec(select(AmsPendingSpool)).one()
    AmsSyncService.resolve_pending(session, original.id, "new")
    physical = session.exec(select(PhysicalSpool)).one()
    session.add(AmsPrintRun(
        printer_id=printer_id, run_key="pending-run", job_name="fixture", status="pending",
        snapshots_json=json.dumps({"start": [{"physical_spool_id": physical.id}], "finish": []}),
    ))
    session.commit()
    AmsSyncService.sync_telemetry(session, printer_id, [tray(1, None, remain_percent=80)])
    new_slot = session.exec(select(AmsPendingSpool).where(AmsPendingSpool.tray_id == 1)).one()
    AmsSyncService.resolve_pending(session, new_slot.id, "existing", physical_spool_id=physical.id)

    assert physical.weight_remaining == 900
    assert session.exec(select(StockMovement).where(StockMovement.delta_grams < 0)).first() is None


def test_occupancy_mask_detects_unit_omitted_from_snapshot():
    report = {
        "tray_exist_bits": "11",  # unit 0 tray 0 and unit 1 tray 0
        "ams": [{"id": "0", "tray": [
            {"id": "0", "tag_uid": "A1B2C3D4E5F60708", "remain": 90, "tray_type": "PLA"},
            {"id": "1"}, {"id": "2"}, {"id": "3"},
        ]}],
    }

    assert not complete_ams_snapshot(report, parse_ams_trays(report), {0})


def test_existing_legacy_catalog_uses_recorded_balance_and_retries_idempotently(session, seed_data):
    printer_id = seed_data["printer"].id
    catalog = seed_data["spool"]
    catalog.weight_remaining = 777.125
    session.commit()
    AmsSyncService.sync_telemetry(session, printer_id, [tray(
        tag="C1D2E3F4A5B60718", remain_percent=25, series=None, color_observed=False,
    )])
    pending_id = session.exec(select(AmsPendingSpool)).one().id

    for invalid in ({}, {"spool_id": catalog.id, "physical_spool_id": 1}):
        with pytest.raises(ValueError, match="Select exactly one"):
            AmsSyncService.resolve_pending(session, pending_id, "existing", **invalid)

    resolved = AmsSyncService.resolve_pending(session, pending_id, "existing", spool_id=catalog.id)
    physical_id = resolved.physical_spool_id
    again = AmsSyncService.resolve_pending(session, pending_id, "existing", spool_id=catalog.id)

    assert (again.status, again.physical_spool_id) == ("resolved", physical_id)
    physical = session.exec(select(PhysicalSpool)).one()
    assert (physical.id, physical.spool_id, physical.tag_uid) == (physical_id, catalog.id, "C1D2E3F4A5B60718")
    assert physical.weight_netto == catalog.weight_netto
    assert physical.weight_remaining == catalog.weight_remaining == 777.125
    assert catalog.physical_count == 1
    binding = session.exec(select(AmsSpoolBinding)).one()
    assert binding.is_active
    assert (binding.printer_id, binding.unit_id, binding.tray_id, binding.physical_spool_id) == (
        printer_id, 0, 0, physical_id,
    )
    assert session.exec(select(StockMovement)).first() is None


def test_existing_legacy_catalog_rejects_rfid_assigned_after_pending_was_created(session, seed_data):
    printer_id = seed_data["printer"].id
    catalog = seed_data["spool"]
    AmsSyncService.sync_telemetry(session, printer_id, [tray(
        tag="D1E2F3A4B5C60718", remain_percent=25, series=None, color_observed=False,
    )])
    pending = session.exec(select(AmsPendingSpool)).one()
    AmsSyncService.sync_trays(session, printer_id, [tray(slot=1, tag="D1E2F3A4B5C60718")])

    with pytest.raises(ValueError, match="RFID UID is already registered"):
        AmsSyncService.resolve_pending(session, pending.id, "existing", spool_id=catalog.id)

    assert pending.status == "pending"
    assert session.exec(select(PhysicalSpool)).one().spool_id != catalog.id
    assert catalog.physical_count == 0
    assert catalog.weight_remaining == 800
