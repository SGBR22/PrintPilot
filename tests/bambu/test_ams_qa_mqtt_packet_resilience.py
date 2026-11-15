from datetime import datetime, timedelta, timezone
import json
import pytest
from sqlmodel import select

from print_pilot.core.models import (
    AmsPendingSpool,
    AmsSpoolBinding,
    PhysicalSpool,
    Printer,
    Spool,
    StockMovement,
)
from print_pilot.services.ams_sync_service import AmsSyncService
from print_pilot.services.bambu_service import get_bambu_service


def align_rfid_catalog(catalog):
    catalog.brand = "Bambu Lab"
    catalog.series = "Bambu PLA Basic"
    catalog.material = "PLA"
    catalog.color_name = "#1e293b"
    catalog.color_hex = "#1e293b"
    return catalog


def test_qa_duplicate_mqtt_packets_are_idempotent(session, seed_data):
    """Sending identical MQTT telemetry packets repeatedly does not generate duplicate stock movements."""
    printer = seed_data["printer"]
    catalog = align_rfid_catalog(seed_data["spool"])

    physical = PhysicalSpool(
        spool_id=catalog.id,
        tag_uid="A100000000000010",
        weight_netto=1000.0,
        weight_remaining=800.0,
    )
    session.add(physical)
    session.commit()

    payload = [{
        "unit_id": 0,
        "tray_id": 0,
        "tag_uid": "A100000000000010",
        "remain_percent": 80,
        "state": "loaded",
        "material": "PLA",
        "color_hex": "#1e293b",
    }]

    # First packet: updates to 800g (same as initial, 0 delta)
    AmsSyncService.sync_telemetry(session, printer.id, payload)
    initial_movements = len(session.exec(select(StockMovement).where(StockMovement.spool_id == catalog.id)).all())

    # Second identical packet
    AmsSyncService.sync_telemetry(session, printer.id, payload)
    # Third identical packet
    AmsSyncService.sync_telemetry(session, printer.id, payload)

    final_movements = len(session.exec(select(StockMovement).where(StockMovement.spool_id == catalog.id)).all())
    # No extra stock movements because delta was 0
    assert final_movements == initial_movements

    # Active bindings must strictly remain 1
    bindings = session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.physical_spool_id == physical.id,
        AmsSpoolBinding.is_active.is_(True),
    )).all()
    assert len(bindings) == 1


def test_qa_partial_packet_preserves_other_slots(session, seed_data):
    """A partial MQTT telemetry report containing only Tray 1 does not affect Tray 0 or Tray 2."""
    printer = seed_data["printer"]
    catalog = align_rfid_catalog(seed_data["spool"])

    p0 = PhysicalSpool(spool_id=catalog.id, tag_uid="A100000000000011", weight_netto=1000.0, weight_remaining=900.0)
    p1 = PhysicalSpool(spool_id=catalog.id, tag_uid="A100000000000012", weight_netto=1000.0, weight_remaining=800.0)
    session.add_all([p0, p1])
    session.commit()

    # Load both slots
    AmsSyncService.sync_telemetry(session, printer.id, [
        {"unit_id": 0, "tray_id": 0, "tag_uid": "A100000000000011", "remain_percent": 90, "state": "loaded", "material": "PLA", "color_hex": "#1e293b"},
        {"unit_id": 0, "tray_id": 1, "tag_uid": "A100000000000012", "remain_percent": 80, "state": "loaded", "material": "PLA", "color_hex": "#1e293b"},
    ])

    # Partial report: only Tray 0 is updated
    AmsSyncService.sync_telemetry(session, printer.id, [
        {"unit_id": 0, "tray_id": 0, "tag_uid": "A100000000000011", "remain_percent": 85, "state": "loaded", "material": "PLA", "color_hex": "#1e293b"},
    ])

    # Tray 1 binding must still be active and unchanged
    b1 = session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.physical_spool_id == p1.id,
        AmsSpoolBinding.is_active.is_(True),
    )).one()
    assert b1.tray_id == 1

    session.refresh(p1)
    assert p1.weight_remaining == pytest.approx(800.0)

    session.refresh(p0)
    assert p0.weight_remaining == pytest.approx(900.0)


def test_qa_corrupt_mqtt_percent_is_unknown_and_invalid_identity_is_rejected(session, seed_data):
    """Untrusted percentages fail closed as unknown; malformed identity is rejected."""
    printer = seed_data["printer"]

    # Invalid values are treated as unknown so one corrupt tray does not stop a valid packet.
    for invalid_percent in (150, -5):
        AmsSyncService.sync_telemetry(session, printer.id, [{
            "unit_id": 0, "tray_id": 0, "remain_percent": invalid_percent,
            "state": "loaded", "material": "PLA", "color_hex": "#1e293b",
        }])
    pending = session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer.id,
        AmsPendingSpool.unit_id == 0,
        AmsPendingSpool.tray_id == 0,
    )).one()
    assert json.loads(pending.tray_json)["remain_percent"] is None
    assert session.exec(select(PhysicalSpool)).all() == []

    # 3. Invalid color hex format
    with pytest.raises(ValueError, match="AMS color must be #RRGGBB"):
        AmsSyncService.sync_telemetry(session, printer.id, [{
            "unit_id": 0, "tray_id": 0, "remain_percent": 50, "state": "loaded", "material": "PLA", "color_hex": "blue",
        }])

    # Incomplete material metadata stays pending until the user identifies the spool.
    AmsSyncService.sync_telemetry(session, printer.id, [{
        "unit_id": 0, "tray_id": 0, "remain_percent": 50, "state": "loaded", "material": "", "color_hex": "#1e293b",
    }])
    assert session.exec(select(AmsPendingSpool).where(AmsPendingSpool.printer_id == printer.id)).first() is not None

    # 5. Duplicate slot in single snapshot
    with pytest.raises(ValueError, match="Duplicate AMS slot or RFID UID in one snapshot"):
        AmsSyncService.sync_telemetry(session, printer.id, [
            {"unit_id": 0, "tray_id": 0, "remain_percent": 50, "state": "loaded", "material": "PLA", "color_hex": "#1e293b"},
            {"unit_id": 0, "tray_id": 0, "remain_percent": 40, "state": "loaded", "material": "PLA", "color_hex": "#1e293b"},
        ])


def test_qa_cloud_disconnect_and_reconnect(session, seed_data):
    """Printer offline timeout preserves AMS bindings; reconnect resumes updates."""
    printer = seed_data["printer"]
    catalog = align_rfid_catalog(seed_data["spool"])
    catalog.weight_remaining = 600.0
    bs = get_bambu_service()

    physical = PhysicalSpool(spool_id=catalog.id, tag_uid="A100000000000013", weight_netto=1000.0, weight_remaining=600.0)
    session.add(physical)
    session.commit()

    # Initial sync
    AmsSyncService.sync_telemetry(session, printer.id, [{
        "unit_id": 0, "tray_id": 0, "tag_uid": "A100000000000013", "remain_percent": 60, "state": "loaded", "material": "PLA", "color_hex": "#1e293b",
    }])

    # Simulate stale printer disconnection
    printer.connection_type = "bambu_local"
    printer.last_seen = datetime.now(timezone.utc) - timedelta(minutes=5)
    printer.is_online = True
    session.add(printer)
    session.commit()

    bs.check_stale_printers(session=session)
    session.refresh(printer)
    assert printer.is_online is False
    assert printer.current_state == "offline"

    # Active binding must STILL exist
    binding = session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.physical_spool_id == physical.id,
        AmsSpoolBinding.is_active.is_(True),
    )).one_or_none()
    assert binding is not None

    # Telemetry reconnects: printer comes back online
    AmsSyncService.sync_telemetry(session, printer.id, [{
        "unit_id": 0, "tray_id": 0, "tag_uid": "A100000000000013", "remain_percent": 55, "state": "loaded", "material": "PLA", "color_hex": "#1e293b",
    }])
    session.refresh(physical)
    assert physical.weight_remaining == pytest.approx(600.0)


def test_qa_spool_swap_while_disconnected(session, seed_data):
    """Spool swapped during offline period is cleanly recognized when printer reconnects."""
    printer = seed_data["printer"]
    catalog = align_rfid_catalog(seed_data["spool"])

    p_old = PhysicalSpool(spool_id=catalog.id, tag_uid="A100000000000014", weight_netto=1000.0, weight_remaining=400.0)
    p_new = PhysicalSpool(spool_id=catalog.id, tag_uid="A100000000000015", weight_netto=1000.0, weight_remaining=900.0)
    session.add_all([p_old, p_new])
    session.commit()

    # Initial: OLD is in slot 0
    AmsSyncService.sync_telemetry(session, printer.id, [{
        "unit_id": 0, "tray_id": 0, "tag_uid": "A100000000000014", "remain_percent": 40, "state": "loaded", "material": "PLA", "color_hex": "#1e293b",
    }])

    # Disconnect
    printer.is_online = False
    session.add(printer)
    session.commit()

    # Reconnect with NEW spool in slot 0
    AmsSyncService.sync_telemetry(session, printer.id, [{
        "unit_id": 0, "tray_id": 0, "tag_uid": "A100000000000015", "remain_percent": 90, "state": "loaded", "material": "PLA", "color_hex": "#1e293b",
    }])

    # OLD spool must be unbound, its remaining weight preserved
    b_old = session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.physical_spool_id == p_old.id,
        AmsSpoolBinding.is_active.is_(True),
    )).one_or_none()
    assert b_old is None
    session.refresh(p_old)
    assert p_old.weight_remaining == pytest.approx(400.0)

    # NEW spool is actively bound
    b_new = session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.physical_spool_id == p_new.id,
        AmsSpoolBinding.is_active.is_(True),
    )).one()
    assert b_new.tray_id == 0


@pytest.mark.parametrize(("material", "color", "color_observed"), [
    ("PETG", "#ffffff", True),
    ("PLA", "#000000", True),
    ("PLA", "#ffffff", False),
])
def test_qa_defect_blind_binding_non_rfid_material_mismatch(
    session, seed_data, material, color, color_observed,
):
    """A conflicting or unverifiable untagged tray cannot spend the old spool."""
    printer = seed_data["printer"]
    catalog_pla = seed_data["spool"]
    catalog_pla.material = "PLA"
    catalog_pla.color_hex = "#ffffff"

    p_pla = PhysicalSpool(spool_id=catalog_pla.id, tag_uid=None, weight_netto=1000.0, weight_remaining=800.0)
    session.add(p_pla)
    session.commit()

    AmsSyncService.sync_trays(session, printer.id, [{
        "unit_id": 0, "tray_id": 0, "tag_uid": None, "remain": 800.0,
        "weight_netto": 1000.0, "state": "loaded", "material": "PLA", "color_hex": "#ffffff",
        "physical_spool_id": p_pla.id,
    }])
    AmsSyncService.sync_telemetry(session, printer.id, [{
        "unit_id": 0, "tray_id": 0, "tag_uid": None, "remain_percent": 80,
        "state": "loaded", "material": "PLA", "color_hex": "#ffffff", "color_observed": True,
    }])
    assert session.exec(select(AmsSpoolBinding)).one().is_active
    assert session.exec(select(AmsPendingSpool)).first() is None

    observation = {
        "unit_id": 0, "tray_id": 0, "tag_uid": None, "remain_percent": 50,
        "state": "loaded", "material": material, "color_hex": color,
        "color_observed": color_observed,
    }
    AmsSyncService.sync_telemetry(session, printer.id, [observation])
    AmsSyncService.sync_telemetry(session, printer.id, [observation])

    session.refresh(p_pla)
    assert p_pla.weight_remaining == pytest.approx(800.0)
    assert session.get(Spool, p_pla.spool_id).weight_remaining == pytest.approx(800.0)
    assert session.exec(select(AmsSpoolBinding)).one().is_active is False
    pending = session.exec(select(AmsPendingSpool)).one()
    assert (pending.status, pending.unit_id, pending.tray_id) == ("pending", 0, 0)
    assert pending.physical_spool_id is None
    assert session.exec(select(StockMovement).where(
        StockMovement.physical_spool_id == p_pla.id,
    )).first() is None
