"""Tests for printer deletion endpoint with cascading task cleanup and job unlinking."""

from sqlmodel import Session, select
from fastapi.testclient import TestClient

from print_pilot.core.models import Printer, MaintenanceTask, PrintJob, Spool


def test_delete_printer_not_found(client: TestClient):
    """Attempting to delete a non-existent printer should return 404."""
    resp = client.delete("/api/v1/printers/999999")
    assert resp.status_code == 404
    assert resp.json()["detail"] == "Printer not found"


def test_delete_printer_simple(client: TestClient, session: Session):
    """Deleting a standalone printer removes it from the database."""
    printer = Printer(
        name="Standalone Ender",
        model="Ender-3",
        kinematics="Cartesian",
        nozzle_diameter=0.4,
    )
    session.add(printer)
    session.commit()
    session.refresh(printer)
    printer_id = printer.id

    resp = client.delete(f"/api/v1/printers/{printer_id}")
    assert resp.status_code == 200
    data = resp.json()
    assert data == {"status": "deleted", "id": printer_id}

    # Verify deleted from DB
    session.expire_all()
    assert session.get(Printer, printer_id) is None


def test_delete_printer_cascades_maintenance_tasks(client: TestClient, session: Session, seed_data):
    """Deleting a printer must cascade-delete all its associated maintenance tasks."""
    printer = seed_data["printer"]
    task = seed_data["task"]

    # Add a second maintenance task
    task2 = MaintenanceTask(
        printer_id=printer.id,
        task_type="belt_tension",
        interval_hours=100.0,
        status="OK",
    )
    session.add(task2)
    session.commit()
    session.refresh(task2)

    # Ensure tasks are present before deletion
    tasks_before = session.exec(select(MaintenanceTask).where(MaintenanceTask.printer_id == printer.id)).all()
    assert len(tasks_before) == 2

    # Delete printer
    resp = client.delete(f"/api/v1/printers/{printer.id}")
    assert resp.status_code == 200
    assert resp.json() == {"status": "deleted", "id": printer.id}

    # Verify printer is deleted
    session.expire_all()
    assert session.get(Printer, printer.id) is None

    # Verify associated maintenance tasks are cascade deleted
    tasks_after = session.exec(select(MaintenanceTask).where(MaintenanceTask.printer_id == printer.id)).all()
    assert len(tasks_after) == 0


def test_delete_printer_unlinks_print_jobs(client: TestClient, session: Session, seed_data):
    """Deleting a printer should unlink historical print jobs (printer_id=None) preserving cost history."""
    printer = seed_data["printer"]
    spool = seed_data["spool"]

    # Create two jobs associated with the printer
    job1 = PrintJob(
        printer_id=printer.id,
        spool_id=spool.id,
        job_name="Benchy.gcode",
        print_duration_hours=1.5,
        weight_used_grams=25.0,
        cost_total=3.50,
    )
    job2 = PrintJob(
        printer_id=printer.id,
        spool_id=spool.id,
        job_name="Voron_Cube.gcode",
        print_duration_hours=0.8,
        weight_used_grams=15.0,
        cost_total=2.10,
    )
    session.add(job1)
    session.add(job2)
    session.commit()
    session.refresh(job1)
    session.refresh(job2)

    job1_id = job1.id
    job2_id = job2.id

    # Delete the printer
    resp = client.delete(f"/api/v1/printers/{printer.id}")
    assert resp.status_code == 200
    assert resp.json() == {"status": "deleted", "id": printer.id}

    # Verify printer is gone
    session.expire_all()
    assert session.get(Printer, printer.id) is None

    # Verify jobs still exist in DB, but with printer_id = None
    refreshed_job1 = session.get(PrintJob, job1_id)
    refreshed_job2 = session.get(PrintJob, job2_id)
    assert refreshed_job1 is not None
    assert refreshed_job1.printer_id is None
    assert refreshed_job1.cost_total == 3.50

    assert refreshed_job2 is not None
    assert refreshed_job2.printer_id is None
    assert refreshed_job2.cost_total == 2.10

    # Workshop metrics endpoint should still function smoothly
    metrics_resp = client.get("/api/v1/metrics")
    assert metrics_resp.status_code == 200
    metrics = metrics_resp.json()
    assert metrics["total_jobs"] >= 2
