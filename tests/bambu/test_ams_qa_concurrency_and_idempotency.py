from concurrent.futures import ThreadPoolExecutor
import os
import tempfile
from concurrent.futures import ThreadPoolExecutor
import pytest
from sqlalchemy.exc import IntegrityError
from sqlmodel import Session, create_engine, select

from print_pilot.core.models import (
    AmsPendingSpool,
    AmsSpoolBinding,
    PhysicalSpool,
    Printer,
    Spool,
    SpoolCreate,
    SQLModel,
)
from print_pilot.services.ams_sync_service import AmsSyncService


def test_qa_concurrent_telemetry_sync_threads():
    """Concurrent MQTT telemetry updates from multiple threads maintain transaction isolation and lock order."""
    temp_dir = tempfile.mkdtemp()
    db_path = os.path.join(temp_dir, "test_concurrent.db")
    db_url = f"sqlite:///{db_path}"

    engine = create_engine(
        db_url,
        connect_args={"check_same_thread": False, "timeout": 30.0},
    )

    with engine.connect() as conn:
        conn.exec_driver_sql("PRAGMA journal_mode=WAL")
        conn.exec_driver_sql("PRAGMA busy_timeout=15000")

    SQLModel.metadata.create_all(engine)

    with Session(engine) as init_sess:
        printer = Printer(name="Bambu P1S", model="P1S", kinematics="CoreXY")
        init_sess.add(printer)
        spool = Spool(brand="Bambu", material="PLA", color_name="Black", color_hex="#000000", weight_netto=1000.0, weight_remaining=1000.0)
        init_sess.add(spool)
        init_sess.commit()
        init_sess.refresh(printer)
        init_sess.refresh(spool)
        p_id = printer.id
        s_id = spool.id

        phys = PhysicalSpool(spool_id=s_id, tag_uid="A1B2C3D4E5F60708", weight_netto=1000.0, weight_remaining=1000.0)
        init_sess.add(phys)
        init_sess.commit()

    def sync_worker(percent: int):
        with Session(engine) as sess:
            AmsSyncService.sync_telemetry(sess, p_id, [{
                "unit_id": 0, "tray_id": 0, "tag_uid": "A1B2C3D4E5F60708",
                "remain_percent": percent, "state": "loaded", "material": "PLA", "color_hex": "#000000",
            }])

    with ThreadPoolExecutor(max_workers=5) as pool:
        futures = [pool.submit(sync_worker, pct) for pct in [80, 75, 70, 65, 60]]
        for f in futures:
            f.result()

    with Session(engine) as verify_sess:
        # Exactly one active binding must exist
        bindings = verify_sess.exec(select(AmsSpoolBinding).where(
            AmsSpoolBinding.printer_id == p_id,
            AmsSpoolBinding.is_active.is_(True),
        )).all()
        assert len(bindings) == 1

        phys_row = verify_sess.exec(select(PhysicalSpool).where(PhysicalSpool.tag_uid == "A1B2C3D4E5F60708")).one()
        # Percent-only telemetry does not replace the accounted balance.
        assert phys_row.weight_remaining == 1000.0

    engine.dispose()
    try:
        import shutil
        shutil.rmtree(temp_dir, ignore_errors=True)
    except Exception:
        pass


def test_qa_concurrent_resolve_pending_idempotency(session, seed_data):
    """Simultaneous double-click resolution of pending spool succeeds idempotently without duplicate rows."""
    printer = seed_data["printer"]

    # Generate a pending spool
    AmsSyncService.sync_telemetry(session, printer.id, [{
        "unit_id": 0, "tray_id": 2, "tag_uid": None, "remain_percent": 50,
        "state": "loaded", "material": "PLA", "color_hex": "#3b82f6",
        "sub_brand": "Generic PLA",
    }])

    pending = session.exec(select(AmsPendingSpool).where(AmsPendingSpool.printer_id == printer.id)).one()

    # First resolution: Action "new"
    res1 = AmsSyncService.resolve_pending(
        session, pending.id, "new", attributes={
            "brand": "Polymaker", "material": "PLA", "color_name": "Teal", "weight_netto": 1000,
        },
    )
    assert res1.status == "resolved"
    phys_id = res1.physical_spool_id

    # Second resolution (duplicate network request/double click)
    res2 = AmsSyncService.resolve_pending(
        session, pending.id, "new", attributes={
            "brand": "Polymaker", "material": "PLA", "color_name": "Teal", "weight_netto": 1000,
        },
    )
    assert res2.status == "resolved"
    # Must return the same physical_spool_id
    assert res2.physical_spool_id == phys_id

    # Strictly only ONE physical spool was created
    physicals = session.exec(select(PhysicalSpool)).all()
    assert len(physicals) == 1


def test_qa_deferred_pending_spool_remains_visible_in_sync_api(session, seed_data):
    """Deferred pending spools remain visible with their later status after refresh."""
    printer = seed_data["printer"]

    AmsSyncService.sync_telemetry(session, printer.id, [{
        "unit_id": 0, "tray_id": 3, "tag_uid": None, "remain_percent": 70,
        "state": "loaded", "material": "PLA", "color_hex": "#10b981",
        "sub_brand": "Generic PLA",
    }])

    pending = session.exec(select(AmsPendingSpool).where(AmsPendingSpool.printer_id == printer.id)).one()

    # User clicks "Decide later"
    resolved = AmsSyncService.resolve_pending(session, pending.id, "later")
    assert resolved.status == "later"

    # User checks /bambu/ams/sync: it only selects status == 'pending'
    from print_pilot.api.routes import get_bambu_ams_sync
    sync_resp = get_bambu_ams_sync(printer.id, session)
    assert [(item["id"], item["status"]) for item in sync_resp["pending"]] == [(pending.id, "later")]

    # New telemetry arrives for this same slot:
    AmsSyncService.sync_telemetry(session, printer.id, [{
        "unit_id": 0, "tray_id": 3, "tag_uid": None, "remain_percent": 68,
        "state": "loaded", "material": "PLA", "color_hex": "#10b981",
        "sub_brand": "Generic PLA",
    }])

    session.refresh(pending)
    # Defect demonstrated: pending.status is STILL 'later' because line 235 only resets {'resolved', 'empty'}
    assert pending.status == "later"
    # It remains visible after a fresh report for the same no-RFID slot.
    sync_resp = get_bambu_ams_sync(printer.id, session)
    assert [(item["id"], item["status"]) for item in sync_resp["pending"]] == [(pending.id, "later")]


def test_qa_resolve_new_duplicate_rfid_returns_validation_error(session, seed_data):
    """A duplicate RFID is rejected before unique-constraint IntegrityError."""
    printer = seed_data["printer"]
    catalog = seed_data["spool"]

    # An existing physical spool already has this valid 16-hex RFID.
    existing_phys = PhysicalSpool(
        spool_id=catalog.id, tag_uid="E1F2A3B4C5D60718", weight_netto=1000.0, weight_remaining=500.0
    )
    session.add(existing_phys)
    session.commit()

    # An unknown tray arrives with the same RFID (e.g. pending spool created)
    pending = AmsPendingSpool(
        printer_id=printer.id,
        unit_id=0,
        tray_id=0,
        tray_json='{"unit_id": 0, "tray_id": 0, "tag_uid": "E1F2A3B4C5D60718", "weight_netto": 1000.0, "material": "PLA", "color_hex": "#112233", "sub_brand": "Generic", "source_unit": "percent", "remain_percent": 50}',
        status="pending",
    )
    session.add(pending)
    session.commit()
    session.refresh(pending)

    with pytest.raises(ValueError, match="RFID UID is already registered"):
        AmsSyncService.resolve_pending(
            session,
            pending.id,
            action="new",
            attributes={"brand": "Bambu", "material": "PLA", "color_name": "Blue", "weight_netto": 1000},
        )
    assert len(session.exec(select(PhysicalSpool).where(PhysicalSpool.tag_uid == "E1F2A3B4C5D60718")).all()) == 1
