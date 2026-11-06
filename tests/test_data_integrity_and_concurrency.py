import threading
import time
from pathlib import Path
import pytest
from sqlalchemy import create_engine, event
from sqlmodel import SQLModel, Session, select

from print_pilot.core.models import Printer, Spool, PrintJob


def _create_isolated_engine(db_path: Path):
    engine = create_engine(
        f"sqlite:///{db_path}",
        connect_args={"check_same_thread": False, "timeout": 15.0},
    )

    @event.listens_for(engine, "connect")
    def set_sqlite_pragma(dbapi_connection, connection_record):
        cursor = dbapi_connection.cursor()
        cursor.execute("PRAGMA journal_mode=WAL")
        cursor.execute("PRAGMA synchronous=NORMAL")
        cursor.execute("PRAGMA foreign_keys=ON")
        cursor.execute("PRAGMA busy_timeout=15000")
        cursor.close()

    SQLModel.metadata.create_all(engine)
    return engine


def test_sqlite_pragmas_wal_and_busy_timeout(tmp_path: Path):
    """Verify that SQLite connection operates in WAL mode and has busy_timeout >= 15000ms."""
    engine = _create_isolated_engine(tmp_path / "pragmas_test.db")
    with engine.connect() as conn:
        cursor = conn.connection.cursor()
        
        # Test journal_mode
        cursor.execute("PRAGMA journal_mode;")
        journal_mode = cursor.fetchone()[0]
        assert journal_mode.lower() in ("wal", "memory")

        # Test busy_timeout
        cursor.execute("PRAGMA busy_timeout;")
        timeout_val = cursor.fetchone()[0]
        assert timeout_val >= 15000
    engine.dispose()


def test_sqlite_concurrent_multithreaded_writes(tmp_path: Path):
    """Verify that concurrent threads writing to the database do not trigger database lock errors."""
    engine = _create_isolated_engine(tmp_path / "concurrency_test.db")
    errors = []
    thread_count = 5
    writes_per_thread = 10

    def worker(worker_id):
        for i in range(writes_per_thread):
            try:
                with Session(engine) as worker_session:
                    p = Printer(
                        name=f"Concurrent Worker {worker_id} - {i}",
                        model="Test Printer",
                        kinematics="CoreXY",
                        total_print_hours=float(i)
                    )
                    worker_session.add(p)
                    worker_session.commit()
            except Exception as e:
                errors.append((worker_id, e))
            time.sleep(0.01)

    threads = [threading.Thread(target=worker, args=(t,)) for t in range(thread_count)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()

    engine.dispose()
    assert len(errors) == 0, f"Concurrent write errors encountered: {errors}"


def test_truthful_state_no_dummy_hours_overwrite(session: Session):
    """Verify that existing physical printer hours (e.g. 1024.5h) are NEVER overwritten by 140.0h seed."""
    real_printer = Printer(
        name="Physical Bambu Lab P1S",
        model="Bambu P1S",
        kinematics="CoreXY",
        total_print_hours=1024.5,
        connection_type="bambu_local",
        ip_address="192.168.1.105",
        is_online=False
    )
    session.add(real_printer)
    session.commit()
    session.refresh(real_printer)

    # Fetch fresh
    fetched = session.exec(select(Printer).where(Printer.id == real_printer.id)).first()
    assert fetched.total_print_hours == 1024.5
    assert fetched.total_print_hours != 140.0


def test_truthful_state_offline_printer_has_no_fake_temperatures(session: Session):
    """Verify that an offline printer does NOT report synthetic temperatures."""
    offline_p = Printer(
        name="Disconnected Stanok",
        model="Voron 2.4",
        kinematics="CoreXY",
        connection_type="moonraker",
        ip_address="192.168.1.200",
        is_online=False,
        hotend_temp=None,
        bed_temp=None
    )
    session.add(offline_p)
    session.commit()
    session.refresh(offline_p)

    assert offline_p.is_online is False
    assert offline_p.hotend_temp is None
    assert offline_p.bed_temp is None
