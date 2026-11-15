import pytest
from fastapi.testclient import TestClient
from sqlmodel import SQLModel, Session, create_engine, select
from sqlalchemy.pool import StaticPool

from print_pilot.app import app
from print_pilot.core.database import get_session
from print_pilot.core.models import Printer, Spool, MaintenanceTask, PrintJob


def test_full_lifecycle_clean_e2e_single_flow(client: TestClient, session: Session):
    """End-to-end atomic run of the full 7-step clean lifecycle."""
    # Step 1: Base is clean
    assert client.get("/api/v1/printers").json() == []
    assert client.get("/api/v1/spools").json() == []
    assert client.get("/api/v1/maintenance").json() == []

    # Step 2: Create printer with total_print_hours=125.5
    create_resp = client.post(
        "/api/v1/printers",
        json={
            "name": "Bambu Lab X1-Carbon",
            "model": "X1C",
            "kinematics": "CoreXY",
            "total_print_hours": 125.5,
        },
    )
    assert create_resp.status_code == 201
    p_data = create_resp.json()
    p_id = p_data["id"]
    assert p_data["total_print_hours"] == 125.5

    tasks = client.get(f"/api/v1/printers/{p_id}/tasks").json()
    assert len(tasks) == 3
    for t in tasks:
        assert t["last_performed_hours"] == 125.5
        assert t["status"] == "OK"

    # Step 3: Update printer hours to 140.0
    patch_p = client.patch(f"/api/v1/printers/{p_id}", json={"total_print_hours": 140.0})
    assert patch_p.status_code == 200
    assert patch_p.json()["total_print_hours"] == 140.0

    # Step 4: Update maintenance interval to 250.0
    task_id = tasks[0]["id"]
    patch_t = client.patch(f"/api/v1/maintenance/{task_id}", json={"interval_hours": 250.0})
    assert patch_t.status_code == 200
    assert patch_t.json()["interval_hours"] == 250.0

    # Step 5: Create spool -> delete spool
    spool_res = client.post(
        "/api/v1/spools",
        json={
            "brand": "Polymaker",
            "material": "PolyLite PLA",
            "color_name": "Teal",
        },
    )
    assert spool_res.status_code == 201
    s_id = spool_res.json()["id"]
    del_s = client.delete(f"/api/v1/spools/{s_id}")
    assert del_s.status_code == 200
    assert client.get("/api/v1/spools").json() == []
    archived_spools = client.get("/api/v1/spools?include_archived=true").json()
    assert [spool["id"] for spool in archived_spools] == [s_id]

    # Step 6: Delete printer -> cascade delete tasks
    del_p = client.delete(f"/api/v1/printers/{p_id}")
    assert del_p.status_code == 200
    assert client.get("/api/v1/maintenance").json() == []

    # Step 7: Database is 100% clean
    assert client.get("/api/v1/printers").json() == []
    assert client.get("/api/v1/spools").json() == []
    assert client.get("/api/v1/maintenance").json() == []
    assert client.get("/api/v1/jobs").json() == []
    assert len(session.exec(select(Printer)).all()) == 0
    archived_spools = session.exec(
        select(Spool).where(Spool.is_archived.is_(True))
    ).all()
    assert [spool.id for spool in archived_spools] == [s_id]
    assert len(session.exec(select(MaintenanceTask)).all()) == 0
    assert len(session.exec(select(PrintJob)).all()) == 0
