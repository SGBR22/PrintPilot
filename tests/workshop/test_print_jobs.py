import pytest
from sqlmodel import Session
from fastapi.testclient import TestClient

from print_pilot.core.models import PrintJob, PrintJobCreate
from print_pilot.services.job_service import JobService
from print_pilot.services.maintenance_service import MaintenanceService


def test_job_service_logging_and_side_effects(session: Session, seed_data):
    printer = seed_data["printer"]
    spool = seed_data["spool"]
    task = seed_data["task"]

    initial_spool_weight = spool.weight_remaining  # 800.0
    initial_printer_hours = printer.total_print_hours  # 100.0

    job_data = PrintJobCreate(
        printer_id=printer.id,
        spool_id=spool.id,
        job_name="Benchy_Speed_Run.gcode",
        print_duration_hours=2.5,
        weight_used_grams=45.0,
    )

    job = JobService.log_job(session, job_data, machine_hourly_rate=1.50)

    assert job.id is not None
    assert job.job_name == "Benchy_Speed_Run.gcode"

    # Cost calculation: 45g * ($20/kg) / 1000 = $0.90 + (2.5h * $1.50 = $3.75) + (2.5h * 0.35kW * 6.5 = $5.69) = $10.34
    assert job.cost_total == 10.34

    # Check spool deduction
    session.refresh(spool)
    assert spool.weight_remaining == round(initial_spool_weight - 45.0, 2)

    # Check printer runtime
    session.refresh(printer)
    assert printer.total_print_hours == round(initial_printer_hours + 2.5, 2)


@pytest.mark.parametrize("tracked_hours", [0, 0.75])
def test_bambu_accounting_updates_detected_job_once_and_rolls_back_on_overdraw(session, seed_data, tracked_hours):
    printer, spool = seed_data["printer"], seed_data["spool"]
    initial_hours = printer.total_print_hours
    initial_weight = spool.weight_remaining
    detected = PrintJob(
        printer_id=printer.id, job_name="Observed print", notes="bambu:subtask:123",
        status="bambu_pending", print_duration_hours=tracked_hours, weight_used_grams=0,
    )
    session.add(detected)
    session.commit()
    detected_id = detected.id
    payload = PrintJobCreate(
        printer_id=printer.id, spool_id=spool.id, job_name="Filename in slicer",
        print_duration_hours=1, weight_used_grams=initial_weight + 1,
    )
    with pytest.raises(ValueError, match="Insufficient filament"):
        JobService.log_job(session, payload, bambu_job_id=detected_id)
    session.refresh(detected)
    assert detected.status == "bambu_pending"

    payload.weight_used_grams = 12.5
    result = JobService.log_job(session, payload, bambu_job_id=detected_id)
    assert result.id == detected_id and result.status == "completed"
    assert result.job_name == "Observed print" and result.notes == "bambu:subtask:123"
    assert result.cost_total > 0
    with pytest.raises(ValueError, match="уже учтено"):
        JobService.log_job(session, payload, bambu_job_id=detected_id)
    session.refresh(spool)
    assert spool.weight_remaining == initial_weight - 12.5
    session.refresh(printer)
    assert printer.total_print_hours == initial_hours + (0 if tracked_hours else 1)


def test_job_triggers_maintenance_recalculation(session: Session, seed_data):
    printer = seed_data["printer"]
    spool = seed_data["spool"]
    task = seed_data["task"]

    # task: interval 50h, last at 80h. Printer at 100h (20h elapsed -> 40% -> OK)
    assert task.status == "OK"

    # Log a 25 hour job -> printer reaches 125h -> 45h elapsed since 80h -> 45/50 = 90% (SOON!)
    job_data = PrintJobCreate(
        printer_id=printer.id,
        spool_id=spool.id,
        job_name="Massive_Torus_Model.3mf",
        print_duration_hours=25.0,
        weight_used_grams=300.0,
    )
    JobService.log_job(session, job_data)

    session.refresh(task)
    assert task.status == "SOON"


def test_job_api_endpoints_and_metrics(client: TestClient, seed_data):
    printer_id = seed_data["printer"].id
    spool_id = seed_data["spool"].id

    payload = {
        "printer_id": printer_id,
        "spool_id": spool_id,
        "job_name": "Gridfinity_Box.3mf",
        "print_duration_hours": 1.2,
        "weight_used_grams": 35.0,
    }

    # POST /api/v1/jobs
    resp = client.post("/api/v1/jobs?machine_hourly_rate=2.0", json=payload)
    assert resp.status_code == 201
    job_id = resp.json()["id"]

    # GET /api/v1/jobs
    list_resp = client.get("/api/v1/jobs")
    assert list_resp.status_code == 200
    jobs = list_resp.json()
    assert any(j["id"] == job_id for j in jobs)

    # GET /api/v1/metrics
    metrics_resp = client.get("/api/v1/metrics")
    assert metrics_resp.status_code == 200
    metrics = metrics_resp.json()
    assert metrics["total_printers"] >= 1
    assert metrics["total_jobs"] >= 1
    assert metrics["total_filament_used_grams"] >= 35.0


@pytest.mark.parametrize(
    "updates",
    [
        {"weight_used_grams": -1},
        {"weight_used_grams": 0},
        {"weight_used_grams": "not-a-number"},
        {"print_duration_hours": -1},
    ],
)
def test_job_api_rejects_invalid_quantities_with_422(client, seed_data, updates):
    payload = {
        "printer_id": seed_data["printer"].id,
        "spool_id": seed_data["spool"].id,
        "job_name": "Invalid.gcode",
        "print_duration_hours": 1,
        "weight_used_grams": 10,
        **updates,
    }
    response = client.post("/api/v1/jobs", json=payload)
    assert response.status_code == 422
    assert response.json()["detail"]


@pytest.mark.parametrize(
    "allocation",
    [
        {"spool_id": "not-a-spool", "grams_used": 10, "slot_index": 0},
        {"spool_id": 999999, "grams_used": 10, "slot_index": 0},
        {"spool_id": 1, "grams_used": -1, "slot_index": 0},
        {"spool_id": 1, "grams_used": 10, "slot_index": -1},
    ],
)
def test_job_api_rejects_invalid_allocations_with_422(client, seed_data, allocation):
    response = client.post(
        "/api/v1/jobs",
        json={
            "printer_id": seed_data["printer"].id,
            "job_name": "Invalid allocation.gcode",
            "print_duration_hours": 1,
            "weight_used_grams": 10,
            "spool_allocations": [allocation],
        },
    )
    assert response.status_code == 422
    assert response.json()["detail"]


def test_overdraw_rejection_is_atomic_for_all_allocated_spools(session, seed_data):
    printer = seed_data["printer"]
    spool = seed_data["spool"]
    before_hours = printer.total_print_hours
    before_weight = spool.weight_remaining
    job = PrintJobCreate(
        printer_id=printer.id,
        job_name="Overdraw.gcode",
        print_duration_hours=2,
        weight_used_grams=801,
        spool_allocations=[
            {"spool_id": spool.id, "grams_used": 500},
            {"spool_id": spool.id, "grams_used": 301},
        ],
    )

    with pytest.raises(ValueError, match="(?i)insufficient"):
        JobService.log_job(session, job)

    session.refresh(printer)
    session.refresh(spool)
    assert printer.total_print_hours == before_hours
    assert spool.weight_remaining == before_weight
    assert JobService.list_jobs(session) == []


def test_job_api_maps_spool_overdraw_to_422(client, seed_data):
    response = client.post(
        "/api/v1/jobs",
        json={
            "printer_id": seed_data["printer"].id,
            "job_name": "Overdraw.gcode",
            "print_duration_hours": 1,
            "weight_used_grams": 801,
            "spool_id": seed_data["spool"].id,
        },
    )
    assert response.status_code == 422
    assert "insufficient" in response.json()["detail"].lower()


def test_job_api_requires_allocations_to_match_recorded_quantity(client, seed_data):
    response = client.post(
        "/api/v1/jobs",
        json={
            "printer_id": seed_data["printer"].id,
            "job_name": "Mismatched allocation.gcode",
            "print_duration_hours": 1,
            "weight_used_grams": 10,
            "spool_allocations": [
                {"spool_id": seed_data["spool"].id, "grams_used": 9, "slot_index": 0}
            ],
        },
    )
    assert response.status_code == 422
    assert "match" in response.json()["detail"].lower()
