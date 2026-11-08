import sqlite3
from contextlib import closing

import pytest
from pydantic import ValidationError
from sqlalchemy import inspect
from sqlalchemy.exc import IntegrityError
from sqlmodel import Session, create_engine

from print_pilot.core.database import LATEST_SCHEMA_VERSION, init_db, settings
from print_pilot.core.models import (
    AmsPrintRun,
    PhysicalSpool,
    PrintJob,
    PrintJobCreate,
    SchemaVersion,
    Spool,
    SpoolAllocation,
    StockMovement,
)


@pytest.fixture
def legacy_db(tmp_path, monkeypatch):
    monkeypatch.setattr(settings, "seed_demo_data", False)
    path = tmp_path / "legacy-v2.db"
    with closing(sqlite3.connect(path)) as connection, connection:
        connection.executescript(
            """
            CREATE TABLE schemaversion (version INTEGER PRIMARY KEY, applied_at DATETIME NOT NULL);
            INSERT INTO schemaversion VALUES (1, '2026-01-01'), (2, '2026-01-01');

            CREATE TABLE printer (id INTEGER PRIMARY KEY);
            INSERT INTO printer VALUES (1);

            CREATE TABLE spool (
                id INTEGER PRIMARY KEY, brand TEXT NOT NULL, material TEXT NOT NULL,
                color_name TEXT NOT NULL, color_hex TEXT NOT NULL, diameter FLOAT NOT NULL,
                weight_netto FLOAT NOT NULL, spool_tare FLOAT NOT NULL, weight_remaining FLOAT NOT NULL,
                cost_per_kg FLOAT NOT NULL, nozzle_temp_min INTEGER NOT NULL, nozzle_temp_max INTEGER NOT NULL,
                bed_temp INTEGER NOT NULL, dry_temp INTEGER, dry_hours INTEGER, location TEXT, notes TEXT,
                created_at DATETIME NOT NULL, is_archived BOOLEAN NOT NULL, physical_count INTEGER NOT NULL
            );
            INSERT INTO spool VALUES
                (7, 'Legacy', 'PLA', 'Blue', '#123456', 1.75, 1000, 200, 625.5, 20, 200, 220,
                 60, NULL, NULL, NULL, 'Keep catalog balance', '2026-01-01', 0, 1);

            CREATE TABLE physicalspool (
                id INTEGER PRIMARY KEY, spool_id INTEGER NOT NULL REFERENCES spool(id), tag_uid TEXT UNIQUE,
                weight_netto FLOAT NOT NULL, weight_remaining FLOAT NOT NULL, created_at DATETIME NOT NULL,
                CHECK (weight_netto > 0 AND weight_remaining >= 0)
            );
            INSERT INTO physicalspool VALUES (8, 7, 'SYNTHETIC-TAG', 1000, 625.5, '2026-01-01');

            CREATE TABLE printjob (
                id INTEGER PRIMARY KEY, printer_id INTEGER REFERENCES printer(id),
                spool_id INTEGER REFERENCES spool(id), job_name TEXT NOT NULL, print_duration_hours FLOAT NOT NULL,
                weight_used_grams FLOAT NOT NULL, cost_total FLOAT NOT NULL, cost_filament FLOAT,
                cost_machine FLOAT, cost_electricity FLOAT, currency TEXT NOT NULL, cost_settings_json TEXT,
                slicer_name TEXT, layer_height FLOAT, total_layers INTEGER, thumbnail_base64 TEXT,
                spool_allocations_json TEXT, notes TEXT, status TEXT, timestamp DATETIME NOT NULL
            );
            INSERT INTO printjob (id, printer_id, spool_id, job_name, print_duration_hours, weight_used_grams,
                                  cost_total, currency, status, timestamp, spool_allocations_json)
            VALUES (9, 1, 7, 'Legacy job', 2.5, 35.5, 42, 'RUB', 'completed', '2026-01-01',
                    '[{"spool_id":7,"grams_used":35.5,"slot_index":0}]');

            CREATE TABLE stockmovement (
                id INTEGER PRIMARY KEY, spool_id INTEGER NOT NULL, job_id INTEGER, kind TEXT NOT NULL,
                delta_grams FLOAT NOT NULL, balance_grams FLOAT NOT NULL, note TEXT NOT NULL,
                timestamp DATETIME NOT NULL
            );
            INSERT INTO stockmovement VALUES (10, 7, 9, 'print', -35.5, 625.5, 'Legacy job', '2026-01-01');
            """
        )
    return path


def test_v2_inventory_upgrade_preserves_records_and_creates_indexes(legacy_db):
    engine = create_engine(f"sqlite:///{legacy_db}")
    try:
        init_db(engine)
        init_db(engine)
        with Session(engine) as session:
            spool = session.get(Spool, 7)
            assert (spool.series, spool.weight_remaining, spool.physical_count) == (None, 625.5, 1)
            physical = session.get(PhysicalSpool, 8)
            assert (physical.tag_uid, physical.weight_remaining, physical.is_archived) == ("SYNTHETIC-TAG", 625.5, False)
            job = session.get(PrintJob, 9)
            assert (job.job_name, job.weight_used_grams, job.idempotency_key) == ("Legacy job", 35.5, None)
            assert job.spool_allocations_json == '[{"spool_id":7,"grams_used":35.5,"slot_index":0}]'
            movement = session.get(StockMovement, 10)
            assert (movement.job_id, movement.balance_grams, movement.physical_spool_id) == (9, 625.5, None)
            assert LATEST_SCHEMA_VERSION == 3
            assert session.get(SchemaVersion, LATEST_SCHEMA_VERSION) is not None

            running = AmsPrintRun(run_key="start-1", printer_id=1, job_name="New job")
            session.add(running)
            session.commit()
            assert running.snapshots_json == running.allocations_json == "[]"
            assert running.confirmed_at is None and running.print_job_id is None

            session.add(AmsPrintRun(run_key="start-2", printer_id=1, job_name="Duplicate active run"))
            with pytest.raises(IntegrityError):
                session.commit()
            session.rollback()

            session.add(AmsPrintRun(run_key="start-2", printer_id=1, job_name="Awaiting review", status="pending"))
            session.commit()
            session.add(AmsPrintRun(run_key="start-2", printer_id=1, job_name="Duplicate key", status="completed"))
            with pytest.raises(IntegrityError):
                session.commit()

        indexes = inspect(engine)
        assert any(index["column_names"] == ["idempotency_key"] and index["unique"]
                   for index in indexes.get_indexes("printjob"))
        assert any(index["column_names"] == ["physical_spool_id"]
                   for index in indexes.get_indexes("stockmovement"))
        assert any(fk["constrained_columns"] == ["physical_spool_id"] and fk["referred_table"] == "physicalspool"
                   for fk in indexes.get_foreign_keys("stockmovement"))
    finally:
        engine.dispose()

    backup_path, = (legacy_db.parent / "backups").glob("pre-studio-schema-*.db")
    with closing(sqlite3.connect(backup_path)) as backup:
        assert backup.execute("SELECT MAX(version) FROM schemaversion").fetchone() == (2,)
        assert backup.execute("SELECT weight_remaining FROM spool WHERE id = 7").fetchone() == (625.5,)


def test_failed_v3_upgrade_rolls_back_columns_and_version(legacy_db):
    # A partially upgraded database with conflicting keys cannot create the unique index.
    with closing(sqlite3.connect(legacy_db)) as connection, connection:
        connection.execute("ALTER TABLE printjob ADD COLUMN idempotency_key TEXT")
        connection.execute("UPDATE printjob SET idempotency_key = 'duplicate'")
        connection.execute(
            "INSERT INTO printjob (job_name, print_duration_hours, weight_used_grams, cost_total, currency, "
            "timestamp, idempotency_key) VALUES ('Second job', 1, 1, 1, 'RUB', '2026-01-01', 'duplicate')"
        )
    engine = create_engine(f"sqlite:///{legacy_db}")
    try:
        with pytest.raises(RuntimeError, match="migration failed for printjob"):
            init_db(engine)
        schema = inspect(engine)
        assert not schema.has_table("amsprintrun")
        assert "series" not in {column["name"] for column in schema.get_columns("spool")}
        with Session(engine) as session:
            assert session.get(SchemaVersion, LATEST_SCHEMA_VERSION) is None
    finally:
        engine.dispose()


def test_allocation_supports_legacy_catalog_physical_and_slot_addresses():
    assert SpoolAllocation(spool_id=7, grams_used=10).slot_index == 0
    assert SpoolAllocation(physical_spool_id=8, grams_used=10).spool_id is None
    assert SpoolAllocation(unit_id=0, tray_id=0, grams_used=10).tray_id == 0
    with pytest.raises(ValidationError, match="Provide spool_id"):
        SpoolAllocation(unit_id=0, grams_used=10)


@pytest.mark.parametrize("grams", [0, -1, float("inf"), float("nan")])
def test_allocation_rejects_nonpositive_or_nonfinite_grams(grams):
    with pytest.raises(ValidationError, match="grams_used"):
        SpoolAllocation(spool_id=7, grams_used=grams)


def test_job_input_normalizes_optional_idempotency_key():
    payload = {"printer_id": 1, "job_name": "Job", "print_duration_hours": 0, "weight_used_grams": 1}
    assert PrintJobCreate(**payload).idempotency_key is None
    assert PrintJobCreate(**payload, idempotency_key="  run-1 ").idempotency_key == "run-1"
    with pytest.raises(ValidationError, match="idempotency_key"):
        PrintJobCreate(**payload, idempotency_key="  ")
