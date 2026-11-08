import json

import pytest
import pytest
from sqlmodel import select

from print_pilot.core.models import (
    AmsPendingSpool,
    AmsSpoolBinding,
    PhysicalSpool,
    Printer,
    Spool,
    SpoolCreate,
    StockMovement,
)
from print_pilot.services.ams_sync_service import AmsSyncService


def test_qa_two_identical_spools_with_different_remainders(session, seed_data):
    """Two identical spools of same catalog item with different weights track independently without crosstalk."""
    printer = seed_data["printer"]
    catalog = seed_data["spool"]  # 1000g netto PLA
    catalog.material = "PLA"
    catalog.color_name = "#1e293b"
    catalog.color_hex = "#1e293b"
    session.commit()

    spool_low = PhysicalSpool(
        spool_id=catalog.id,
        tag_uid="A1B2C3D4E5F60708",
        weight_netto=1000.0,
        weight_remaining=300.0,
    )
    spool_high = PhysicalSpool(
        spool_id=catalog.id,
        tag_uid="B1C2D3E4F5A60718",
        weight_netto=1000.0,
        weight_remaining=800.0,
    )
    session.add_all([spool_low, spool_high])
    session.commit()

    # Initial aggregation
    AmsSyncService.sync_telemetry(
        session,
        printer.id,
        [
            {"unit_id": 0, "tray_id": 0, "tag_uid": "A1B2C3D4E5F60708", "remain_percent": 30, "state": "loaded", "material": "PLA", "color_hex": "#1e293b"},
            {"unit_id": 0, "tray_id": 1, "tag_uid": "B1C2D3E4F5A60718", "remain_percent": 80, "state": "loaded", "material": "PLA", "color_hex": "#1e293b"},
        ],
    )

    session.refresh(catalog)
    assert catalog.physical_count == 2
    assert catalog.weight_remaining == pytest.approx(1100.0)

    # Percent snapshots are not measurements of accounted stock for already registered RFID spools.
    AmsSyncService.sync_telemetry(
        session,
        printer.id,
        [
            {"unit_id": 0, "tray_id": 0, "tag_uid": "A1B2C3D4E5F60708", "remain_percent": 25, "state": "loaded", "material": "PLA", "color_hex": "#1e293b"},
            {"unit_id": 0, "tray_id": 1, "tag_uid": "B1C2D3E4F5A60718", "remain_percent": 75, "state": "loaded", "material": "PLA", "color_hex": "#1e293b"},
        ],
    )

    session.refresh(spool_low)
    session.refresh(spool_high)
    session.refresh(catalog)

    # Verified: independent tracking, no crosstalk
    assert spool_low.weight_remaining == pytest.approx(300.0)
    assert spool_high.weight_remaining == pytest.approx(800.0)
    assert catalog.weight_remaining == pytest.approx(1100.0)


def test_qa_legacy_catalog_spool_not_hijacked_by_rfid_discovery(session, seed_data):
    """A legacy catalog spool without physical spools is never absorbed by automatic discovery."""
    printer = seed_data["printer"]

    # Create a legacy spool with user-entered balance
    legacy_spool = Spool.model_validate(SpoolCreate(
        brand="Bambu Lab",
        material="PLA",
        color_name="#112233",
        color_hex="#112233",
        weight_netto=1000.0,
        weight_remaining=777.0,  # Custom user balance
    ))
    session.add(legacy_spool)
    session.commit()
    session.refresh(legacy_spool)

    assert legacy_spool.physical_count == 0

    # Auto-discovery via sync_trays (simulating newly discovered RFID)
    AmsSyncService.sync_trays(
        session,
        printer.id,
        [{
            "unit_id": 0,
            "tray_id": 0,
            "tag_uid": "C1D2E3F4A5B60718",
            "remain": 500.0,
            "weight_netto": 1000.0,
            "state": "loaded",
            "material": "PLA",
            "color_hex": "#112233",
            "sub_brand": "Bambu PLA Basic",
        }],
    )

    session.refresh(legacy_spool)
    # The legacy spool must retain its manual balance and NOT be linked
    assert legacy_spool.weight_remaining == pytest.approx(777.0)
    assert legacy_spool.physical_count == 0

    # A separate new catalog item was created for the physical spool
    discovered_physical = session.exec(select(PhysicalSpool).where(PhysicalSpool.tag_uid == "C1D2E3F4A5B60718")).one()
    assert discovered_physical.spool_id != legacy_spool.id


def test_qa_sync_keeps_archived_catalog_rfid_in_manual_review(session, seed_data):
    """An archived RFID match is not rebound or updated by telemetry."""
    printer = seed_data["printer"]
    catalog = seed_data["spool"]
    catalog.material = "PLA"
    catalog.color_name = "#1e293b"
    catalog.color_hex = "#1e293b"
    session.commit()

    physical = PhysicalSpool(
        spool_id=catalog.id,
        tag_uid="D1E2F3A4B5C60718",
        weight_netto=1000.0,
        weight_remaining=500.0,
    )
    session.add(physical)
    session.commit()

    # Archive the catalog spool
    catalog.is_archived = True
    session.add(catalog)
    session.commit()

    AmsSyncService.sync_telemetry(
        session,
        printer.id,
        [{
            "unit_id": 0,
            "tray_id": 0,
            "tag_uid": "D1E2F3A4B5C60718",
            "remain_percent": 40,
            "state": "loaded",
            "material": "PLA",
            "color_hex": "#1e293b",
        }],
    )
    pending = session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer.id,
        AmsPendingSpool.tray_id == 0,
        AmsPendingSpool.status == "pending",
    )).one()
    assert json.loads(pending.tray_json)["rfid_issue"] == "catalog_conflict"
    assert pending.physical_spool_id is None
    session.refresh(catalog)
    session.refresh(physical)
    assert catalog.is_archived is True
    assert catalog.weight_remaining == pytest.approx(800.0)
    assert physical.weight_remaining == pytest.approx(500.0)
    assert session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.printer_id == printer.id,
        AmsSpoolBinding.tray_id == 0,
        AmsSpoolBinding.is_active.is_(True),
    )).first() is None


def test_qa_legacy_catalog_spool_can_be_bound_to_ams(session, seed_data):
    """A legacy catalog balance can become one physical instance when explicitly bound."""
    printer = seed_data["printer"]

    # Create a legacy Spool in the vault (e.g. manually added by user in Spool Vault)
    manual_spool = Spool.model_validate(SpoolCreate(
        brand="Devil Design",
        material="PETG",
        color_name="Ruby Red",
        color_hex="#ef4444",
        weight_netto=1000.0,
        weight_remaining=950.0,
    ))
    session.add(manual_spool)
    session.commit()
    session.refresh(manual_spool)

    # An unknown spool arrives in AMS
    AmsSyncService.sync_telemetry(
        session,
        printer.id,
        [{
            "unit_id": 0,
            "tray_id": 0,
            "tag_uid": None,
            "remain_percent": 90,
            "state": "loaded",
            "material": "PETG",
            "color_hex": "#ef4444",
            "sub_brand": "Generic PETG",
        }],
    )

    pending_id = session.exec(select(AmsPendingSpool)).one().id

    from print_pilot.api.routes import get_bambu_ams_sync
    sync = get_bambu_ams_sync(printer.id, session)
    assert manual_spool.id in [item["spool_id"] for item in sync["available_catalog_spools"]]

    resolved = AmsSyncService.resolve_pending(
        session, pending_id, "existing", spool_id=manual_spool.id,
    )
    resolved_id = resolved.physical_spool_id
    replay = AmsSyncService.resolve_pending(
        session, pending_id, "existing", spool_id=manual_spool.id,
    )
    assert (replay.status, replay.physical_spool_id) == ("resolved", resolved_id)
    physical = session.exec(select(PhysicalSpool).where(
        PhysicalSpool.spool_id == manual_spool.id,
    )).one()
    assert physical.id == resolved_id
    assert physical.weight_netto == pytest.approx(1000.0)
    assert physical.weight_remaining == pytest.approx(950.0)
    binding = session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.printer_id == printer.id,
        AmsSpoolBinding.physical_spool_id == physical.id,
        AmsSpoolBinding.is_active.is_(True),
    )).one()
    assert binding.tray_id == 0
    session.refresh(manual_spool)
    assert manual_spool.weight_remaining == pytest.approx(950.0)
    assert manual_spool.physical_count == 1
    assert session.exec(select(StockMovement).where(StockMovement.spool_id == manual_spool.id)).first() is None
