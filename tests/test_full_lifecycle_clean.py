import pytest
from fastapi.testclient import TestClient
from sqlmodel import SQLModel, Session, create_engine, select
from sqlalchemy.pool import StaticPool

from print_pilot.app import app
from print_pilot.core.database import get_session
from print_pilot.core.models import Printer, Spool, MaintenanceTask, PrintJob


@pytest.fixture(scope="class")
def clean_client():
    engine = create_engine(
        "sqlite:///:memory:",
        connect_args={"check_same_thread": False},
        poolclass=StaticPool,
    )
    SQLModel.metadata.create_all(engine)

    def get_session_override():
        with Session(engine) as session:
            yield session

    app.dependency_overrides[get_session] = get_session_override
    with TestClient(app) as client:
        yield client, engine
    app.dependency_overrides.clear()


class TestFullLifecycleClean:
    created_printer_id = None
    created_task_id = None

    def test_01_clean_database_initial(self, clean_client):
        """Тест 1: База чистая (0 принтеров, 0 катушек, 0 задач ТО)."""
        client, engine = clean_client
        # API verification
        assert client.get("/api/v1/printers").json() == []
        assert client.get("/api/v1/spools").json() == []
        assert client.get("/api/v1/maintenance").json() == []

        # Direct DB verification
        with Session(engine) as session:
            assert len(session.exec(select(Printer)).all()) == 0
            assert len(session.exec(select(Spool)).all()) == 0
            assert len(session.exec(select(MaintenanceTask)).all()) == 0

    def test_02_create_printer_auto_maintenance(self, clean_client):
        """Тест 2: Создать принтер с ручной наработкой total_print_hours=125.5 -> ровно 3 задачи ТО."""
        client, engine = clean_client
        payload = {
            "name": "Voron 2.4 Test",
            "model": "Voron 2.4 R2",
            "kinematics": "CoreXY",
            "nozzle_diameter": 0.4,
            "nozzle_material": "Hardened Steel",
            "total_print_hours": 125.5,
        }
        resp = client.post("/api/v1/printers", json=payload)
        assert resp.status_code == 201
        printer_data = resp.json()
        assert printer_data["name"] == "Voron 2.4 Test"
        assert printer_data["total_print_hours"] == 125.5
        printer_id = printer_data["id"]
        assert printer_id is not None
        TestFullLifecycleClean.created_printer_id = printer_id

        # Verify auto-generated maintenance tasks
        tasks_resp = client.get(f"/api/v1/printers/{printer_id}/tasks")
        assert tasks_resp.status_code == 200
        tasks = tasks_resp.json()
        assert len(tasks) == 3

        task_map = {t["task_type"]: t for t in tasks}
        assert set(task_map.keys()) == {"rails_lube", "belt_tension", "nozzle_check"}

        # 1) rails_lube: 150h, 90d, last_performed_hours=125.5, status OK
        rails = task_map["rails_lube"]
        assert rails["interval_hours"] == 150.0
        assert rails["interval_days"] == 90
        assert rails["last_performed_hours"] == 125.5
        assert rails["status"] == "OK"
        TestFullLifecycleClean.created_task_id = rails["id"]

        # 2) belt_tension: 300h, 120d, last_performed_hours=125.5, status OK
        belt = task_map["belt_tension"]
        assert belt["interval_hours"] == 300.0
        assert belt["interval_days"] == 120
        assert belt["last_performed_hours"] == 125.5
        assert belt["status"] == "OK"

        # 3) nozzle_check: 200h, 60d, last_performed_hours=125.5, status OK
        nozzle = task_map["nozzle_check"]
        assert nozzle["interval_hours"] == 200.0
        assert nozzle["interval_days"] == 60
        assert nozzle["last_performed_hours"] == 125.5
        assert nozzle["status"] == "OK"

    def test_03_update_printer_total_hours(self, clean_client):
        """Тест 3: Обновить наработку принтера через PATCH /api/v1/printers/{id} на 140.0."""
        client, engine = clean_client
        printer_id = TestFullLifecycleClean.created_printer_id
        assert printer_id is not None

        resp = client.patch(f"/api/v1/printers/{printer_id}", json={"total_print_hours": 140.0})
        assert resp.status_code == 200
        assert resp.json()["total_print_hours"] == 140.0

        # Check GET printer
        get_res = client.get(f"/api/v1/printers/{printer_id}")
        assert get_res.status_code == 200
        assert get_res.json()["total_print_hours"] == 140.0

    def test_04_update_maintenance_interval(self, clean_client):
        """Тест 4: Обновить интервал ТО через PATCH /api/v1/maintenance/{task_id} на interval_hours=250.0."""
        client, engine = clean_client
        task_id = TestFullLifecycleClean.created_task_id
        assert task_id is not None

        resp = client.patch(f"/api/v1/maintenance/{task_id}", json={"interval_hours": 250.0})
        assert resp.status_code == 200
        task_data = resp.json()
        assert task_data["interval_hours"] == 250.0
        assert task_data["status"] == "OK"

    def test_05_create_and_delete_spool(self, clean_client):
        """Тест 5: Создать катушку -> удалить катушку."""
        client, engine = clean_client
        spool_payload = {
            "brand": "eSUN",
            "material": "PLA+",
            "color_name": "Cold White",
            "color_hex": "#ffffff",
            "weight_netto": 1000.0,
            "weight_remaining": 1000.0,
        }
        create_resp = client.post("/api/v1/spools", json=spool_payload)
        assert create_resp.status_code == 201
        spool_id = create_resp.json()["id"]

        # Delete spool
        del_resp = client.delete(f"/api/v1/spools/{spool_id}")
        assert del_resp.status_code == 200

        # Verify spool list is empty
        list_resp = client.get("/api/v1/spools")
        assert list_resp.status_code == 200
        assert list_resp.json() == []
        archived_resp = client.get("/api/v1/spools?include_archived=true")
        assert [spool["id"] for spool in archived_resp.json()] == [spool_id]

    def test_06_delete_printer_cascades_maintenance(self, clean_client):
        """Тест 6: Удалить принтер -> проверить каскадное удаление всех связанных задач ТО."""
        client, engine = clean_client
        printer_id = TestFullLifecycleClean.created_printer_id
        assert printer_id is not None

        del_resp = client.delete(f"/api/v1/printers/{printer_id}")
        assert del_resp.status_code == 200

        # Check printer is deleted
        get_p = client.get(f"/api/v1/printers/{printer_id}")
        assert get_p.status_code == 404

        # Check all maintenance tasks were cascade deleted
        maint_resp = client.get("/api/v1/maintenance")
        assert maint_resp.status_code == 200
        assert maint_resp.json() == []

    def test_07_final_clean_database_verified(self, clean_client):
        """Тест 7: Проверить, что после теста база снова абсолютно чистая (0 записей)."""
        client, engine = clean_client
        # API verification
        assert client.get("/api/v1/printers").json() == []
        assert client.get("/api/v1/spools").json() == []
        assert client.get("/api/v1/maintenance").json() == []
        assert client.get("/api/v1/jobs").json() == []

        # Direct DB verification
        with Session(engine) as session:
            assert len(session.exec(select(Printer)).all()) == 0
            archived_spools = session.exec(
                select(Spool).where(Spool.is_archived.is_(True))
            ).all()
            assert len(archived_spools) == 1
            assert len(session.exec(select(MaintenanceTask)).all()) == 0
            assert len(session.exec(select(PrintJob)).all()) == 0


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
