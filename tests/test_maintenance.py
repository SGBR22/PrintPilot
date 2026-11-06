from datetime import datetime, timezone, timedelta
from sqlmodel import Session
from fastapi.testclient import TestClient

from print_pilot.core.models import MaintenanceTask, Printer, MaintenanceTaskCreate
from print_pilot.services.maintenance_service import MaintenanceService


def test_maintenance_status_hours_calculation():
    now = datetime.now(timezone.utc)
    printer = Printer(
        name="Test P1P",
        model="P1P",
        kinematics="CoreXY",
        total_print_hours=200.0,
    )

    # 1. OK status: interval 100h, last at 150h (50h elapsed -> 50% < 80%)
    task = MaintenanceTask(
        printer_id=1,
        task_type="rails_lube",
        interval_hours=100.0,
        interval_days=None,
        last_performed_hours=150.0,
        last_performed_date=now,
    )
    assert MaintenanceService.calculate_status(task, printer, current_time=now) == "OK"

    # 2. SOON status: last at 115h (85h elapsed -> 85% >= 80% and < 100%)
    task.last_performed_hours = 115.0
    assert MaintenanceService.calculate_status(task, printer, current_time=now) == "SOON"

    # 3. OVERDUE status: last at 90h (110h elapsed -> 110% >= 100%)
    task.last_performed_hours = 90.0
    assert MaintenanceService.calculate_status(task, printer, current_time=now) == "OVERDUE"


def test_maintenance_status_days_calculation():
    printer = Printer(
        name="Test Mini",
        model="Prusa Mini+",
        kinematics="Cartesian",
        total_print_hours=50.0,
    )
    now = datetime.now(timezone.utc)

    # Interval 30 days:
    # 10 days ago -> OK
    task = MaintenanceTask(
        printer_id=1,
        task_type="silica_gel",
        interval_hours=None,
        interval_days=30,
        last_performed_hours=50.0,
        last_performed_date=now - timedelta(days=10),
    )
    assert MaintenanceService.calculate_status(task, printer, current_time=now) == "OK"

    # 25 days ago -> 25/30 = 83.3% -> SOON
    task.last_performed_date = now - timedelta(days=25)
    assert MaintenanceService.calculate_status(task, printer, current_time=now) == "SOON"

    # 31 days ago -> 31/30 = 103% -> OVERDUE
    task.last_performed_date = now - timedelta(days=31)
    assert MaintenanceService.calculate_status(task, printer, current_time=now) == "OVERDUE"


def test_complete_maintenance(session: Session, seed_data):
    printer = seed_data["printer"]
    task = seed_data["task"]

    # Advance printer hours so task becomes overdue
    printer.total_print_hours = 150.0  # interval was 50h, last at 80h -> 70h elapsed (OVERDUE)
    session.add(printer)
    session.commit()

    refreshed = MaintenanceService.refresh_task_status(session, task, printer=printer)
    assert refreshed.status == "OVERDUE"

    # Complete the maintenance
    completed = MaintenanceService.complete_task(session, task.id)
    assert completed.status == "OK"
    assert completed.last_performed_hours == 150.0


def test_maintenance_api_endpoints(client: TestClient, seed_data):
    task_id = seed_data["task"].id

    # GET /api/v1/maintenance
    resp = client.get("/api/v1/maintenance")
    assert resp.status_code == 200
    tasks = resp.json()
    assert len(tasks) >= 1

    # POST /api/v1/maintenance/{task_id}/complete
    comp_resp = client.post(f"/api/v1/maintenance/{task_id}/complete")
    assert comp_resp.status_code == 200
    data = comp_resp.json()
    assert data["status"] == "OK"
    assert data["id"] == task_id
