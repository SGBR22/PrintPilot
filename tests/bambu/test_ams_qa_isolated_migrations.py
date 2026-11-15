import os
import shutil
import sqlite3
import tempfile
import pytest
from pathlib import Path
from sqlmodel import Session, create_engine, select

from print_pilot.core.database import LATEST_SCHEMA_VERSION, init_db
from print_pilot.core.models import (
    AmsPendingSpool,
    AmsSpoolBinding,
    PhysicalSpool,
    Printer,
    PrintJob,
    SchemaVersion,
    Spool,
)
from print_pilot.services.ams_sync_service import AmsSyncService


@pytest.fixture
def isolated_legacy_db():
    """Creates a temporary, isolated legacy SQLite database representing Schema v1."""
    temp_dir = tempfile.mkdtemp()
    db_path = Path(temp_dir) / "legacy_test.db"

    conn = sqlite3.connect(db_path)
    cursor = conn.cursor()

    # Create v1 schema (without physicalspool, amsspoolbinding, amspendingspool, schemaversion)
    cursor.execute("""
        CREATE TABLE printer (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            model TEXT NOT NULL,
            kinematics TEXT NOT NULL DEFAULT 'CoreXY',
            nozzle_diameter REAL NOT NULL DEFAULT 0.4,
            nozzle_material TEXT NOT NULL DEFAULT 'Hardened Steel',
            total_print_hours REAL NOT NULL DEFAULT 0.0,
            created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
        )
    """)

    cursor.execute("""
        CREATE TABLE spool (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            brand TEXT NOT NULL,
            material TEXT NOT NULL,
            color_name TEXT NOT NULL,
            color_hex TEXT NOT NULL DEFAULT '#3b82f6',
            diameter REAL NOT NULL DEFAULT 1.75,
            weight_netto REAL NOT NULL DEFAULT 1000.0,
            spool_tare REAL NOT NULL DEFAULT 220.0,
            weight_remaining REAL NOT NULL DEFAULT 1000.0,
            cost_per_kg REAL NOT NULL DEFAULT 25.0,
            nozzle_temp_min INTEGER NOT NULL DEFAULT 200,
            nozzle_temp_max INTEGER NOT NULL DEFAULT 220,
            bed_temp INTEGER NOT NULL DEFAULT 60,
            dry_temp INTEGER DEFAULT 50,
            dry_hours INTEGER DEFAULT 6,
            location TEXT DEFAULT 'Drybox 1',
            notes TEXT,
            created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
        )
    """)

    cursor.execute("""
        CREATE TABLE printjob (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            printer_id INTEGER NOT NULL,
            spool_id INTEGER NOT NULL,
            job_name TEXT NOT NULL,
            print_duration_hours REAL NOT NULL,
            weight_used_grams REAL NOT NULL,
            cost_total REAL NOT NULL,
            timestamp TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
        )
    """)

    # Seed legacy rows
    cursor.execute("""
        INSERT INTO printer (name, model, total_print_hours)
        VALUES ('Legacy Voron', 'Voron 2.4', 150.0)
    """)
    cursor.execute("""
        INSERT INTO spool (brand, material, color_name, color_hex, weight_netto, weight_remaining, location)
        VALUES ('eSUN', 'PLA+', 'Fire Red', '#dc2626', 1000.0, 742.50, 'Shelf A')
    """)
    cursor.execute("""
        INSERT INTO printjob (printer_id, spool_id, job_name, print_duration_hours, weight_used_grams, cost_total)
        VALUES (1, 1, 'Legacy_Part.gcode', 3.5, 85.0, 150.0)
    """)

    conn.commit()
    conn.close()

    yield db_path

    # Cleanup
    shutil.rmtree(temp_dir, ignore_errors=True)


def test_qa_migration_preserves_data_and_creates_backup(isolated_legacy_db):
    """Upgrading legacy SQLite database safely creates a backup and preserves all pre-existing rows."""
    db_url = f"sqlite:///{isolated_legacy_db.as_posix()}"
    engine = create_engine(db_url, connect_args={"check_same_thread": False})

    # Run database initialization and migrations
    init_db(engine)

    # 1. Verify backup was created in backups/
    backup_dir = isolated_legacy_db.parent / "backups"
    assert backup_dir.exists()
    backup_files = list(backup_dir.glob("pre-studio-schema-*.db"))
    assert len(backup_files) == 1

    # Verify backup contains original data
    with sqlite3.connect(backup_files[0]) as backup_conn:
        b_cur = backup_conn.cursor()
        b_spool = b_cur.execute("SELECT brand, material, weight_remaining FROM spool WHERE id=1").fetchone()
        assert b_spool == ("eSUN", "PLA+", 742.50)

    # 2. Verify migrated database has new schema and preserved rows
    with Session(engine) as session:
        spool = session.get(Spool, 1)
        assert spool is not None
        assert spool.brand == "eSUN"
        assert spool.material == "PLA+"
        assert spool.weight_remaining == pytest.approx(742.50)
        assert spool.location == "Shelf A"
        assert spool.physical_count == 0  # Added migration column with default 0
        assert spool.is_archived is False  # Added migration column with default False

        printer = session.get(Printer, 1)
        assert printer is not None
        assert printer.name == "Legacy Voron"
        assert printer.total_print_hours == 150.0
        assert printer.connection_type == "offline"

        job = session.get(PrintJob, 1)
        assert job is not None
        assert job.job_name == "Legacy_Part.gcode"
        assert job.weight_used_grams == 85.0

        # Schema version table updated
        versions = session.exec(select(SchemaVersion)).all()
        assert {v.version for v in versions} == {1, 2, 3}

        # 3. New AMS operations function properly on migrated database
        AmsSyncService.sync_telemetry(session, printer.id, [{
            "unit_id": 0, "tray_id": 0, "tag_uid": "MIGRATED-RFID",
            "remain_percent": 80, "state": "loaded", "material": "PLA", "color_hex": "#112233",
        }])

        pending = session.exec(select(AmsPendingSpool).where(AmsPendingSpool.printer_id == printer.id)).one()
        assert pending.status == "pending"

    engine.dispose()


def test_qa_migration_idempotent_on_repeated_runs(isolated_legacy_db):
    """Running init_db multiple times does not duplicate backups or corrupt schema."""
    db_url = f"sqlite:///{isolated_legacy_db.as_posix()}"
    engine = create_engine(db_url, connect_args={"check_same_thread": False})

    # Run 1
    init_db(engine)
    backup_dir = isolated_legacy_db.parent / "backups"
    assert len(list(backup_dir.glob("pre-studio-schema-*.db"))) == 1

    # Run 2 (subsequent start)
    init_db(engine)
    # No second backup should be created because schema is already at latest version
    assert len(list(backup_dir.glob("pre-studio-schema-*.db"))) == 1

    with Session(engine) as session:
        spools = session.exec(select(Spool)).all()
        assert len(spools) == 1
        assert spools[0].weight_remaining == pytest.approx(742.50)

    engine.dispose()


def test_qa_future_schema_version_rejected(isolated_legacy_db):
    """Attempting to open a database from a newer PrintPilot version raises a hard error."""
    db_url = f"sqlite:///{isolated_legacy_db.as_posix()}"
    engine = create_engine(db_url, connect_args={"check_same_thread": False})

    # Initialize to current version
    init_db(engine)

    # Simulate database written by future version (e.g. version 99)
    with Session(engine) as session:
        session.add(SchemaVersion(version=99))
        session.commit()

    engine.dispose()

    # Re-opening with current codebase must raise RuntimeError
    engine2 = create_engine(db_url, connect_args={"check_same_thread": False})
    with pytest.raises(RuntimeError, match="Database was created by a newer PrintPilot version"):
        init_db(engine2)
    engine2.dispose()
