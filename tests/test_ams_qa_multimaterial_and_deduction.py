import pytest
from sqlmodel import select

from print_pilot.core.models import (
    AmsSpoolBinding,
    PhysicalSpool,
    Printer,
    PrintJob,
    PrintJobCreate,
    Spool,
    SpoolAllocation,
    StockMovement,
)
from print_pilot.services.ams_sync_service import AmsSyncService
from print_pilot.services.job_service import JobService
from print_pilot.services.print_automation import PrintAutomationService


def align_rfid_catalog(catalog):
    catalog.brand = "Bambu Lab"
    catalog.series = "Bambu PLA Basic"
    catalog.material = "PLA"
    catalog.color_name = "#1e293b"
    catalog.color_hex = "#1e293b"
    return catalog


def test_qa_multimaterial_job_deduction_and_idempotency(session, seed_data):
    """Multi-material print job allocates across multiple spools idempotently."""
    printer = seed_data["printer"]
    spool1 = seed_data["spool"]  # 1000g remaining

    # Create second spool for multi-color print
    spool2 = Spool(
        brand="Bambu Lab",
        material="PLA",
        color_name="Jade White",
        color_hex="#ffffff",
        weight_netto=1000.0,
        weight_remaining=1000.0,
    )
    session.add(spool2)
    session.commit()
    session.refresh(spool2)

    allocations = [
        {"spool_id": spool1.id, "grams_used": 60.0},
        {"spool_id": spool2.id, "grams_used": 40.0},
    ]

    idemp_key = "job_qa_multi_001"

    # Complete print job (100% progress)
    job, movements = PrintAutomationService.record_completed_print_job(
        session=session,
        printer_id=printer.id,
        model_name="Dual_Color_Bench.3mf",
        total_grams=100.0,
        duration_hours=2.5,
        status="success",
        progress_percent=100.0,
        spool_allocations=allocations,
        idempotency_key=idemp_key,
    )

    assert job is not None
    assert len(movements) == 2

    session.refresh(spool1)
    session.refresh(spool2)
    assert spool1.weight_remaining == pytest.approx(740.0)
    assert spool2.weight_remaining == pytest.approx(960.0)

    # Re-submitting the exact same job with the same idempotency key must not double-deduct
    job_dup, movements_dup = PrintAutomationService.record_completed_print_job(
        session=session,
        printer_id=printer.id,
        model_name="Dual_Color_Bench.3mf",
        total_grams=100.0,
        duration_hours=2.5,
        status="success",
        progress_percent=100.0,
        spool_allocations=allocations,
        idempotency_key=idemp_key,
    )
    assert job_dup.id == job.id
    assert movements_dup == []

    session.refresh(spool1)
    session.refresh(spool2)
    assert spool1.weight_remaining == pytest.approx(740.0)
    assert spool2.weight_remaining == pytest.approx(960.0)


def test_qa_ams_telemetry_does_not_restore_job_deduction(session, seed_data):
    """A linked physical deduction remains authoritative over a stale absolute AMS report."""
    printer = seed_data["printer"]
    catalog = align_rfid_catalog(seed_data["spool"])
    catalog.weight_remaining = 1000.0

    # Physical spool bound in AMS slot 0
    physical = PhysicalSpool(
        spool_id=catalog.id,
        tag_uid="A100000000000006",
        weight_netto=1000.0,
        weight_remaining=1000.0,
    )
    session.add(physical)
    session.commit()

    # Telemetry sync establishes 1000g
    AmsSyncService.sync_telemetry(session, printer.id, [{
        "unit_id": 0, "tray_id": 0, "tag_uid": "A100000000000006", "remain_percent": 100,
        "state": "loaded", "material": "PLA", "color_hex": "#1e293b",
    }])

    session.refresh(catalog)
    session.refresh(physical)
    assert catalog.weight_remaining == pytest.approx(1000.0)
    assert physical.weight_remaining == pytest.approx(1000.0)

    # Print job finishes and deducts 150g via JobService
    allocation = SpoolAllocation(
        spool_id=catalog.id, physical_spool_id=physical.id,
        unit_id=0, tray_id=0, grams_used=150.0,
    )
    job_in = PrintJobCreate(
        printer_id=printer.id,
        spool_id=catalog.id,
        job_name="Phone_Stand.3mf",
        print_duration_hours=1.0,
        weight_used_grams=150.0,
        spool_allocations=[allocation],
    )
    JobService.log_job(session, job_in)

    session.refresh(catalog)
    session.refresh(physical)
    # Both the physical balance and aggregate are deducted atomically:
    assert catalog.weight_remaining == pytest.approx(850.0)
    assert physical.weight_remaining == pytest.approx(850.0)

    # Now, printer sends AMS telemetry (which has coarse percentage, still reporting 100% or 95%)
    # Suppose telemetry reports 100% (or un-updated AMS status):
    AmsSyncService.sync_telemetry(session, printer.id, [{
        "unit_id": 0, "tray_id": 0, "tag_uid": "A100000000000006", "remain_percent": 100,
        "state": "loaded", "material": "PLA", "color_hex": "#1e293b",
    }])

    session.refresh(catalog)
    assert catalog.weight_remaining == pytest.approx(850.0)
    assert physical.weight_remaining == pytest.approx(850.0)
