import hashlib
import os
from pathlib import Path
import pytest
import sqlite3
from sqlalchemy import create_engine
from sqlmodel import Session, select

from print_pilot.core.database import init_db
from print_pilot.core.models import Printer, Spool, PrintJob, MaintenanceTask


def _get_db_state(db_path: Path):
    """Read row counts and content hash without mutating the file."""
    assert db_path.exists(), f"Database file does not exist: {db_path}"
    # Read-only sqlite connection using URI
    uri = f"file:{db_path.resolve()}?mode=ro"
    conn = sqlite3.connect(uri, uri=True)
    cursor = conn.cursor()

    counts = {}
    for table in ["printer", "spool", "printjob", "maintenancetask", "stockmovement"]:
        try:
            cursor.execute(f"SELECT count(*) FROM {table};")
            counts[table] = cursor.fetchone()[0]
        except Exception:
            counts[table] = 0

    cursor.execute("SELECT id, name, model FROM printer;")
    printers = cursor.fetchall()
    conn.close()

    content_hash = hashlib.sha256(db_path.read_bytes()).hexdigest()
    return counts, printers, content_hash


def test_production_db_guard_raises_on_attempted_connection(tmp_path, monkeypatch):
    """Verify the production DB guard using a synthetic path, never the user's database."""
    import conftest

    protected_path = (tmp_path / "synthetic-protected.db").resolve()
    monkeypatch.setattr(conftest, "_PROD_DB_PATH", protected_path)
    engine = create_engine(f"sqlite:///{protected_path}")
    with pytest.raises(RuntimeError, match="CRITICAL TEST GUARD"):
        with engine.connect() as conn:
            conn.execute("SELECT 1")
    engine.dispose()


def test_database_integrity_check_uses_isolated_synthetic_fixture(tmp_path):
    """Verify the integrity checks against deterministic test data without reading production state."""
    test_path = tmp_path / "synthetic-integrity.db"
    with sqlite3.connect(test_path) as connection:
        connection.executescript(
            """
            CREATE TABLE printer (id INTEGER PRIMARY KEY, name TEXT, model TEXT);
            CREATE TABLE spool (id INTEGER PRIMARY KEY);
            CREATE TABLE printjob (id INTEGER PRIMARY KEY);
            CREATE TABLE maintenancetask (id INTEGER PRIMARY KEY);
            CREATE TABLE stockmovement (id INTEGER PRIMARY KEY);
            INSERT INTO printer VALUES (1, 'Bambu Lab P1S', 'P1S Combo');
            INSERT INTO spool VALUES (1), (2), (3), (4), (5), (6);
            INSERT INTO printjob VALUES (1);
            INSERT INTO maintenancetask VALUES (1), (2), (3);
            """
        )
    before_hash = hashlib.sha256(test_path.read_bytes()).hexdigest()
    counts, printers, content_hash = _get_db_state(test_path)

    # Must contain exactly 1 printer
    assert counts["printer"] == 1, f"Expected exactly 1 printer, found {counts['printer']}"
    assert printers[0][0] == 1
    assert printers[0][1] == "Bambu Lab P1S"

    # Must not contain any Concurrent Worker or Test Printer entries
    for p_id, p_name, _ in printers:
        assert "concurrent" not in p_name.lower(), f"Pollution detected: {p_name}"
        assert "test printer" not in p_name.lower(), f"Pollution detected: {p_name}"

    # Verify associated user data exists and is linked to Printer 1
    assert counts["spool"] == 6
    assert counts["printjob"] == 1
    assert counts["maintenancetask"] == 3
    assert content_hash == before_hash


def test_init_db_does_not_seed_demo_data_when_flag_disabled(tmp_path: Path):
    """Verify that init_db() on an empty database does not seed demo records when seed_demo_data is False."""
    test_db = tmp_path / "clean_empty.db"
    test_engine = create_engine(
        f"sqlite:///{test_db}",
        connect_args={"check_same_thread": False, "timeout": 15.0},
    )

    # Ensure demo seeding is disabled
    from print_pilot.config import settings
    original_seed_flag = settings.seed_demo_data
    try:
        settings.seed_demo_data = False
        init_db(test_engine)

        with Session(test_engine) as session:
            printers = session.exec(select(Printer)).all()
            spools = session.exec(select(Spool)).all()
            assert len(printers) == 0, "Printers were unexpectedly seeded into empty database"
            assert len(spools) == 0, "Spools were unexpectedly seeded into empty database"
    finally:
        settings.seed_demo_data = original_seed_flag
        test_engine.dispose()
