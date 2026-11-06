import os
from pathlib import Path

# Enforce strict test isolation BEFORE importing print_pilot modules
os.environ.setdefault("PRINT_PILOT_ENV", "testing")
os.environ.setdefault("PRINT_PILOT_DATABASE_URL", "sqlite:///:memory:")
os.environ.setdefault("PRINT_PILOT_SEED_DEMO_DATA", "false")

import pytest
from datetime import datetime, timezone, timedelta
from sqlmodel import SQLModel, Session, create_engine
from sqlalchemy import event
from sqlalchemy.engine import Engine
from sqlalchemy.pool import StaticPool
from fastapi.testclient import TestClient

from print_pilot.app import app
import print_pilot.app as app_module
from print_pilot.core.database import get_session
from print_pilot.core.models import Spool, Printer, MaintenanceTask

_PROD_DB_PATH = (Path(__file__).resolve().parent.parent / "data" / "print_pilot.db").resolve()


@event.listens_for(Engine, "connect")
def _guard_production_database_connection(dbapi_connection, connection_record):
    """Hard safety barrier: Prevents any test from opening a connection to the production database."""
    cursor = dbapi_connection.cursor()
    dbs = cursor.execute("PRAGMA database_list;").fetchall()
    cursor.close()
    for _, _, file_path in dbs:
        if file_path and Path(file_path).resolve() == _PROD_DB_PATH:
            raise RuntimeError(
                f"CRITICAL TEST GUARD: Test code attempted connection to production database: {file_path}"
            )


@pytest.fixture(autouse=True)
def isolate_database_lifespan(monkeypatch):
    """Prevent TestClient lifespan from initializing the persistent application DB."""
    monkeypatch.setattr(app_module, "init_db", lambda: None)


@pytest.fixture(name="session")
def session_fixture():
    engine = create_engine(
        "sqlite:///:memory:",
        connect_args={"check_same_thread": False},
        poolclass=StaticPool,
    )
    SQLModel.metadata.create_all(engine)
    with Session(engine) as session:
        yield session


@pytest.fixture(name="client")
def client_fixture(session: Session):
    def get_session_override():
        return session

    app.dependency_overrides[get_session] = get_session_override
    with TestClient(app) as test_client:
        yield test_client
    app.dependency_overrides.clear()


@pytest.fixture
def seed_data(session: Session):
    now = datetime.now(timezone.utc)
    printer = Printer(
        name="Test Ender-3",
        model="Ender-3 V3 KE",
        kinematics="Cartesian",
        nozzle_diameter=0.4,
        nozzle_material="Brass",
        total_print_hours=100.0,
    )
    session.add(printer)

    spool = Spool(
        brand="Creality",
        material="Hyper PLA",
        color_name="Black",
        color_hex="#000000",
        diameter=1.75,
        weight_netto=1000.0,
        spool_tare=200.0,
        weight_remaining=800.0,
        cost_per_kg=20.0,
        nozzle_temp_min=200,
        nozzle_temp_max=220,
        bed_temp=60,
    )
    session.add(spool)
    session.commit()
    session.refresh(printer)
    session.refresh(spool)

    task = MaintenanceTask(
        printer_id=printer.id,
        task_type="rails_lube",
        interval_hours=50.0,
        interval_days=30,
        last_performed_hours=80.0,
        last_performed_date=now - timedelta(days=5),
        status="OK",
    )
    session.add(task)
    session.commit()
    session.refresh(task)

    return {"printer": printer, "spool": spool, "task": task}
