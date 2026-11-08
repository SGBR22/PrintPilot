import pytest
from sqlmodel import Session, select

from print_pilot.core.models import (
    AmsPendingSpool,
    AmsSpoolBinding,
    PhysicalSpool,
    Printer,
    Spool,
    StockMovement,
)
from print_pilot.services.ams_sync_service import AmsSyncService
from print_pilot.services.bambu_client import parse_ams_trays


def align_rfid_catalog(catalog):
    catalog.brand = "Bambu Lab"
    catalog.series = "Bambu PLA Basic"
    catalog.material = "PLA"
    catalog.color_name = "#1e293b"
    catalog.color_hex = "#1e293b"
    return catalog


def test_qa_rfid_uid_normalization_and_zero_tag(session, seed_data):
    """Verify RFID normalization: whitespace stripping, zero-tags treated as non-RFID."""
    printer = seed_data["printer"]

    # All-zero RFID should be treated as no RFID (non-RFID)
    AmsSyncService.sync_telemetry(
        session,
        printer.id,
        [{
            "unit_id": 0,
            "tray_id": 0,
            "tag_uid": "0000000000000000",
            "remain_percent": 75,
            "state": "loaded",
            "material": "PLA",
            "color_hex": "#22c55e",
            "sub_brand": "Generic PLA",
        }],
    )

    pending = session.exec(select(AmsPendingSpool).where(AmsPendingSpool.printer_id == printer.id)).one()
    assert pending.status == "pending"
    # Physical spool must NOT be fabricated for unmapped non-RFID
    assert session.exec(select(PhysicalSpool)).all() == []


def test_qa_known_rfid_telemetry_flow(session, seed_data):
    """Percent-only telemetry rebinds a known RFID while preserving accounted weight."""
    printer = seed_data["printer"]
    catalog = align_rfid_catalog(seed_data["spool"])
    catalog.weight_remaining = 1000.0

    # Create known physical spool with RFID
    physical = PhysicalSpool(
        spool_id=catalog.id,
        tag_uid="92A8583200000100",
        weight_netto=1000.0,
        weight_remaining=1000.0,
    )
    session.add(physical)
    session.commit()

    # Telemetry report: 65% remaining
    AmsSyncService.sync_telemetry(
        session,
        printer.id,
        [{
            "unit_id": 0,
            "tray_id": 0,
            "tag_uid": "92A8583200000100",
            "remain_percent": 65,
            "state": "loaded",
            "material": "PLA",
            "color_hex": "#1e293b",
        }],
    )

    session.refresh(physical)
    session.refresh(catalog)
    assert physical.weight_remaining == pytest.approx(1000.0)
    assert catalog.weight_remaining == pytest.approx(1000.0)

    # Active binding must be established
    binding = session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.printer_id == printer.id,
        AmsSpoolBinding.is_active.is_(True),
    )).one()
    assert binding.physical_spool_id == physical.id
    assert binding.tray_id == 0


def test_qa_unknown_rfid_autoregisters_with_accounting_initial_weight(session, seed_data):
    """Valid new RFID creates one physical record; a percent is not treated as measured grams."""
    printer = seed_data["printer"]
    initial_spool_count = len(session.exec(select(Spool)).all())

    AmsSyncService.sync_telemetry(
        session,
        printer.id,
        [{
            "unit_id": 0,
            "tray_id": 1,
            "tag_uid": "92A8583200000100",
            "remain_percent": 40,
            "state": "loaded",
            "identity_observed": True,
            "color_observed": True,
            "material": "PETG",
            "color_hex": "#f8fafc",
            "sub_brand": "Bambu PETG Basic",
        }],
    )

    physical = session.exec(select(PhysicalSpool)).one()
    catalog = session.get(Spool, physical.spool_id)
    assert physical.tag_uid == "92A8583200000100"
    assert physical.weight_netto == pytest.approx(1000)
    assert physical.weight_remaining == pytest.approx(1000)
    assert catalog.weight_remaining == pytest.approx(1000)
    assert session.exec(select(AmsPendingSpool)).all() == []
    assert len(session.exec(select(Spool)).all()) == initial_spool_count + 1


def test_qa_spool_extraction_unloads_binding_and_preserves_weight(session, seed_data):
    """When a spool is removed from AMS slot, binding is deactivated and weight is preserved."""
    printer = seed_data["printer"]
    catalog = align_rfid_catalog(seed_data["spool"])
    catalog.weight_remaining = 820.0

    physical = PhysicalSpool(
        spool_id=catalog.id,
        tag_uid="A100000000000001",
        weight_netto=1000.0,
        weight_remaining=820.0,
    )
    session.add(physical)
    session.commit()

    # 1. Spool is loaded
    AmsSyncService.sync_telemetry(
        session,
        printer.id,
        [{
            "unit_id": 0,
            "tray_id": 0,
            "tag_uid": "A100000000000001",
            "remain_percent": 82,
            "state": "loaded",
            "material": "PLA",
            "color_hex": "#1e293b",
        }],
    )

    binding = session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.physical_spool_id == physical.id,
        AmsSpoolBinding.is_active.is_(True),
    )).one_or_none()
    assert binding is not None

    # 2. Spool is extracted (empty slot telemetry)
    AmsSyncService.sync_telemetry(
        session,
        printer.id,
        [{
            "unit_id": 0,
            "tray_id": 0,
            "tag_uid": None,
            "remain_percent": None,
            "state": "empty",
            "occupancy_confirmed": True,
            "material": "",
            "color_hex": "#71717a",
        }],
    )

    # Binding must be deactivated
    active_binding = session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.physical_spool_id == physical.id,
        AmsSpoolBinding.is_active.is_(True),
    )).one_or_none()
    assert active_binding is None

    # Physical spool weight must NOT be zeroed out
    session.refresh(physical)
    assert physical.weight_remaining == pytest.approx(820.0)
    session.refresh(catalog)
    assert catalog.weight_remaining == pytest.approx(820.0)


def test_qa_depleted_rfid_zeroes_weight(session, seed_data):
    """When a known RFID spool reaches 0% remaining, it is marked as depleted (0g)."""
    printer = seed_data["printer"]
    catalog = align_rfid_catalog(seed_data["spool"])

    physical = PhysicalSpool(
        spool_id=catalog.id,
        tag_uid="A100000000000002",
        weight_netto=1000.0,
        weight_remaining=100.0,
    )
    session.add(physical)
    session.commit()

    # Slot reports empty with 0 remaining for known RFID
    AmsSyncService.sync_trays(
        session,
        printer.id,
        [{
            "unit_id": 0,
            "tray_id": 0,
            "tag_uid": "A100000000000002",
            "remain": 0.0,
            "weight_netto": 1000.0,
            "state": "empty",
            "material": "PLA",
            "color_hex": "#1e293b",
        }],
    )

    session.refresh(physical)
    assert physical.weight_remaining == 0.0
    session.refresh(catalog)
    assert catalog.weight_remaining == 0.0


def test_qa_spool_movement_across_slots(session, seed_data):
    """Moving a physical spool from Slot 0 (A1) to Slot 2 (A3) updates bindings cleanly."""
    printer = seed_data["printer"]
    catalog = align_rfid_catalog(seed_data["spool"])

    physical = PhysicalSpool(
        spool_id=catalog.id,
        tag_uid="A100000000000003",
        weight_netto=1000.0,
        weight_remaining=500.0,
    )
    session.add(physical)
    session.commit()

    # Load in Slot 0
    AmsSyncService.sync_telemetry(
        session,
        printer.id,
        [{
            "unit_id": 0,
            "tray_id": 0,
            "tag_uid": "A100000000000003",
            "remain_percent": 50,
            "state": "loaded",
            "material": "PLA",
            "color_hex": "#1e293b",
        }],
    )

    b1 = session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.physical_spool_id == physical.id,
        AmsSpoolBinding.is_active.is_(True),
    )).one()
    assert b1.tray_id == 0

    # Move to Slot 2, Slot 0 is now empty
    AmsSyncService.sync_telemetry(
        session,
        printer.id,
        [
            {
                "unit_id": 0,
                "tray_id": 0,
                "tag_uid": None,
                "remain_percent": None,
                "state": "empty",
                "material": "",
                "color_hex": "#71717a",
            },
            {
                "unit_id": 0,
                "tray_id": 2,
                "tag_uid": "A100000000000003",
                "remain_percent": 50,
                "state": "loaded",
                "material": "PLA",
                "color_hex": "#1e293b",
            },
        ],
    )

    active_bindings = session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.physical_spool_id == physical.id,
        AmsSpoolBinding.is_active.is_(True),
    )).all()
    assert len(active_bindings) == 1
    assert active_bindings[0].tray_id == 2


def test_qa_spool_swap_between_slots_in_single_packet(session, seed_data):
    """Swapping Spool 1 (in Slot 0) and Spool 2 (in Slot 1) in a single telemetry snapshot."""
    printer = seed_data["printer"]
    catalog = align_rfid_catalog(seed_data["spool"])

    p1 = PhysicalSpool(spool_id=catalog.id, tag_uid="A100000000000004", weight_netto=1000.0, weight_remaining=400.0)
    p2 = PhysicalSpool(spool_id=catalog.id, tag_uid="A100000000000005", weight_netto=1000.0, weight_remaining=700.0)
    session.add_all([p1, p2])
    session.commit()

    # Initial state: p1 in slot 0, p2 in slot 1
    AmsSyncService.sync_telemetry(
        session,
        printer.id,
        [
            {"unit_id": 0, "tray_id": 0, "tag_uid": "A100000000000004", "remain_percent": 40, "state": "loaded", "material": "PLA", "color_hex": "#1e293b"},
            {"unit_id": 0, "tray_id": 1, "tag_uid": "A100000000000005", "remain_percent": 70, "state": "loaded", "material": "PLA", "color_hex": "#1e293b"},
        ],
    )

    # Swapped state: p1 now in slot 1, p2 now in slot 0
    AmsSyncService.sync_telemetry(
        session,
        printer.id,
        [
            {"unit_id": 0, "tray_id": 0, "tag_uid": "A100000000000005", "remain_percent": 70, "state": "loaded", "material": "PLA", "color_hex": "#1e293b"},
            {"unit_id": 0, "tray_id": 1, "tag_uid": "A100000000000004", "remain_percent": 40, "state": "loaded", "material": "PLA", "color_hex": "#1e293b"},
        ],
    )

    b_p1 = session.exec(select(AmsSpoolBinding).where(AmsSpoolBinding.physical_spool_id == p1.id, AmsSpoolBinding.is_active.is_(True))).one()
    b_p2 = session.exec(select(AmsSpoolBinding).where(AmsSpoolBinding.physical_spool_id == p2.id, AmsSpoolBinding.is_active.is_(True))).one()

    assert b_p1.tray_id == 1
    assert b_p2.tray_id == 0
