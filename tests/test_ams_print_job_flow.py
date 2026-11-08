import json
from concurrent.futures import ThreadPoolExecutor
from datetime import timedelta
from threading import Barrier

import pytest
from sqlmodel import SQLModel, Session, create_engine, select

from print_pilot.core.models import (
    AmsPrintRun, AmsSpoolBinding, PhysicalSpool, PrintJob, PrintJobCreate,
    Printer, Spool, StockMovement, utc_now,
)
from print_pilot.services.job_service import JobService
from print_pilot.services.print_automation import PrintAutomationService


def add_catalog(session, color, remaining, *, material="PLA"):
    catalog = Spool(brand="Test", material=material, color_name=color, weight_remaining=remaining)
    session.add(catalog)
    session.flush()
    return catalog


def bind(session, printer, catalog, *, unit, tray, remaining):
    physical = PhysicalSpool(spool_id=catalog.id, weight_remaining=remaining)
    session.add(physical)
    session.flush()
    session.add(AmsSpoolBinding(
        printer_id=printer.id, unit_id=unit, tray_id=tray, physical_spool_id=physical.id,
    ))
    return physical


def request(printer, allocations, **kwargs):
    return PrintJobCreate(
        printer_id=printer.id,
        job_name="AMS test",
        print_duration_hours=1,
        weight_used_grams=sum(a["grams_used"] for a in allocations),
        spool_allocations=allocations,
        **kwargs,
    )


def test_ams_job_resolves_exact_slot_and_deducts_each_material_once(session, seed_data):
    printer = seed_data["printer"]
    pla = add_catalog(session, "White", 500)
    petg = add_catalog(session, "Green", 80, material="PETG")
    untouched = bind(session, printer, pla, unit=0, tray=2, remaining=300)
    selected = bind(session, printer, pla, unit=1, tray=2, remaining=200)
    secondary = bind(session, printer, petg, unit=1, tray=3, remaining=80)
    session.commit()

    job = JobService.log_job(session, request(printer, [
        {"unit_id": 1, "tray_id": 2, "grams_used": 20},
        {"physical_spool_id": selected.id, "grams_used": 5},
        {"spool_id": petg.id, "physical_spool_id": secondary.id, "unit_id": 1, "tray_id": 3, "grams_used": 7},
    ]))

    assert job.spool_id == pla.id
    assert selected.weight_remaining == 175
    assert untouched.weight_remaining == 300
    assert pla.weight_remaining == 475
    assert pla.physical_count == 2
    assert secondary.weight_remaining == petg.weight_remaining == 73
    assert json.loads(job.spool_allocations_json)[0]["physical_spool_id"] == selected.id
    movements = session.exec(select(StockMovement).order_by(StockMovement.id)).all()
    assert [(m.job_id, m.spool_id, m.physical_spool_id, m.delta_grams, m.balance_grams) for m in movements] == [
        (job.id, pla.id, selected.id, -25, 175),
        (job.id, petg.id, secondary.id, -7, 73),
    ]


def test_ams_job_rejects_wrong_printer_wrong_slot_or_ambiguous_catalog(session, seed_data):
    printer = seed_data["printer"]
    other_printer = Printer(name="Another printer", model="Test")
    session.add(other_printer)
    catalog = add_catalog(session, "White", 100)
    physical = bind(session, printer, catalog, unit=0, tray=2, remaining=100)
    session.commit()

    cases = [
        (other_printer, {"physical_spool_id": physical.id, "unit_id": 0, "tray_id": 2}, "active AMS binding"),
        (printer, {"physical_spool_id": physical.id, "unit_id": 0, "tray_id": 1}, "active AMS binding"),
        (printer, {"spool_id": seed_data["spool"].id, "physical_spool_id": physical.id,
                   "unit_id": 0, "tray_id": 2}, "requested catalog spool"),
        (printer, {"spool_id": catalog.id}, "exact AMS allocation"),
    ]
    for target, allocation, error in cases:
        with pytest.raises(ValueError, match=error):
            JobService.log_job(session, request(target, [{**allocation, "grams_used": 10}]))

    assert physical.weight_remaining == catalog.weight_remaining == 100
    assert session.exec(select(PrintJob)).all() == []
    assert session.exec(select(StockMovement)).all() == []


def test_depleting_last_physical_spool_archives_it_and_zeroes_catalog(session, seed_data):
    printer = seed_data["printer"]
    catalog = add_catalog(session, "White", 20)
    catalog.physical_count = 1
    session.add(PhysicalSpool(spool_id=catalog.id, weight_remaining=0, is_archived=True))
    physical = bind(session, printer, catalog, unit=0, tray=0, remaining=20)
    session.commit()

    job_in = request(printer, [{"physical_spool_id": physical.id, "grams_used": 20}],
                     idempotency_key="depleted-spool")
    job = JobService.log_job(session, job_in)
    assert physical.is_archived is True and physical.weight_remaining == 0
    assert catalog.physical_count == 0 and catalog.weight_remaining == 0
    assert JobService.log_job(session, job_in).id == job.id
    movement = session.exec(select(StockMovement)).one()
    assert movement.physical_spool_id == physical.id and movement.balance_grams == 0


def test_ams_overdraw_rolls_back_all_materials_and_allows_same_key_retry(session, seed_data):
    printer = seed_data["printer"]
    first = add_catalog(session, "White", 40)
    second = add_catalog(session, "Green", 5)
    first_physical = bind(session, printer, first, unit=0, tray=0, remaining=40)
    second_physical = bind(session, printer, second, unit=0, tray=1, remaining=5)
    session.commit()
    job_in = request(printer, [
        {"physical_spool_id": first_physical.id, "grams_used": 10},
        {"physical_spool_id": second_physical.id, "grams_used": 6},
    ], idempotency_key="overdraw")

    with pytest.raises(ValueError, match="Insufficient filament"):
        JobService.log_job(session, job_in)

    assert first.weight_remaining == first_physical.weight_remaining == 40
    assert second.weight_remaining == second_physical.weight_remaining == 5
    assert printer.total_print_hours == 100
    assert session.exec(select(PrintJob)).all() == []
    assert session.exec(select(StockMovement)).all() == []

    session.add(AmsPrintRun(
        printer_id=printer.id, run_key="pending-overdraw", job_name="Unconfirmed",
        status="pending", pending_reason="Waiting for actual consumption",
    ))
    with pytest.raises(ValueError, match="Insufficient filament"):
        JobService.log_job(session, job_in, commit=False)
    assert first_physical.weight_remaining == 40
    session.commit()
    assert session.exec(select(AmsPrintRun)).one().status == "pending"
    assert session.exec(select(PrintJob)).all() == []
    assert session.exec(select(StockMovement)).all() == []

    second_physical.weight_remaining = 6
    session.commit()
    job = JobService.log_job(session, job_in)
    assert JobService.log_job(session, job_in).id == job.id
    assert first_physical.weight_remaining == 30
    assert second_physical.weight_remaining == 0
    assert printer.total_print_hours == 101
    with pytest.raises(ValueError, match="different job request"):
        JobService.log_job(session, job_in.model_copy(update={"job_name": "Different name"}))


def test_concurrent_job_retries_reserve_one_idempotency_key(tmp_path, monkeypatch):
    engine = create_engine(f"sqlite:///{tmp_path / 'ams-jobs.db'}")
    try:
        SQLModel.metadata.create_all(engine)
        with Session(engine) as session:
            printer = Printer(name="Test", model="Test")
            session.add(printer)
            catalog = add_catalog(session, "White", 100)
            physical = bind(session, printer, catalog, unit=0, tray=0, remaining=100)
            session.commit()
            physical_id = physical.id
            job_in = request(printer, [{"physical_spool_id": physical_id, "grams_used": 60}], idempotency_key="retry")

        barrier = Barrier(2)
        estimate = JobService.estimate_cost

        def concurrent_estimate(*args, **kwargs):
            costs = estimate(*args, **kwargs)
            barrier.wait(timeout=10)
            return costs

        monkeypatch.setattr(JobService, "estimate_cost", concurrent_estimate)

        def submit(_):
            with Session(engine) as session:
                return JobService.log_job(session, job_in).id

        with ThreadPoolExecutor(max_workers=2) as executor:
            first, second = executor.map(submit, range(2))
        assert first == second
        with Session(engine) as session:
            assert session.get(PhysicalSpool, physical_id).weight_remaining == 40
            assert len(session.exec(select(PrintJob)).all()) == 1
            assert len(session.exec(select(StockMovement)).all()) == 1
    finally:
        engine.dispose()


def test_pending_confirmation_and_job_share_outer_transaction(session, seed_data):
    printer = seed_data["printer"]
    catalog = add_catalog(session, "White", 30)
    physical = bind(session, printer, catalog, unit=0, tray=0, remaining=30)
    finished = utc_now()
    session.add(AmsPrintRun(
        printer_id=printer.id, run_key="pending-1", job_name="Pending AMS test",
        started_at=finished - timedelta(hours=1), finished_at=finished, status="pending",
    ))
    session.commit()
    physical_id = physical.id
    allocations = [{"physical_spool_id": physical_id, "grams_used": 7}]

    JobService.confirm_pending_ams_run(session, "pending-1", allocations, status="cancelled", commit=False)
    assert physical.weight_remaining == 23
    session.rollback()
    run = session.exec(select(AmsPrintRun)).one()
    assert run.status == "pending"
    assert run.confirmed_at is None and run.print_job_id is None
    assert physical.weight_remaining == 30
    assert session.exec(select(PrintJob)).all() == []
    assert session.exec(select(StockMovement)).all() == []

    job = JobService.confirm_pending_ams_run(session, "pending-1", allocations, status="cancelled")
    assert job.status == "cancelled"
    assert run.status == "cancelled" and run.print_job_id == job.id and run.confirmed_at
    assert JobService.confirm_pending_ams_run(session, "pending-1", allocations, status="cancelled").id == job.id
    with pytest.raises(ValueError, match="different job request"):
        JobService.confirm_pending_ams_run(
            session, "pending-1", [{"physical_spool_id": physical_id, "grams_used": 8}], status="cancelled",
        )
    assert physical.weight_remaining == 23
    assert len(session.exec(select(StockMovement)).all()) == 1


@pytest.mark.parametrize("phase", ["start", "finish"])
def test_pending_confirmation_can_use_exact_historical_binding(session, seed_data, phase):
    printer = seed_data["printer"]
    catalog = add_catalog(session, "White", 50)
    old = bind(session, printer, catalog, unit=0, tray=2, remaining=20)
    session.flush()
    session.exec(select(AmsSpoolBinding)).one().is_active = False
    session.flush()
    replacement = bind(session, printer, catalog, unit=0, tray=2, remaining=30)
    identity = {"spool_id": catalog.id, "physical_spool_id": old.id, "unit_id": 0, "tray_id": 2}
    allocation = {**identity, "grams_used": 5}
    for run_key, snapshots in (
        ("with-binding", {phase: [identity]}),
        ("other-run", {}),
    ):
        session.add(AmsPrintRun(
            printer_id=printer.id, run_key=run_key, job_name="Changed slot",
            status="pending", snapshots_json=json.dumps(snapshots),
        ))
    session.commit()

    with pytest.raises(ValueError, match="active AMS binding"):
        JobService.log_job(session, request(printer, [allocation]))
    with pytest.raises(ValueError, match="active AMS binding"):
        JobService.confirm_pending_ams_run(session, "other-run", [allocation], status="failed")
    without_catalog = {field: value for field, value in allocation.items() if field != "spool_id"}
    for invalid in (without_catalog, {**allocation, "tray_id": 1}, {**allocation, "spool_id": seed_data["spool"].id}):
        with pytest.raises(ValueError, match="active AMS binding"):
            JobService.confirm_pending_ams_run(session, "with-binding", [invalid], status="failed")
    assert old.weight_remaining == 20 and replacement.weight_remaining == 30
    assert session.exec(select(StockMovement)).all() == []

    job = JobService.confirm_pending_ams_run(session, "with-binding", [allocation], status="failed")
    assert JobService.confirm_pending_ams_run(session, "with-binding", [allocation], status="failed").id == job.id
    movement = session.exec(select(StockMovement)).one()
    assert (movement.job_id, movement.physical_spool_id, movement.delta_grams) == (job.id, old.id, -5)
    assert old.weight_remaining == 15 and replacement.weight_remaining == 30
    assert catalog.weight_remaining == 45


def test_confirm_ams_run_without_usage_preserves_stock_and_print_history(session, seed_data):
    printer = seed_data["printer"]
    catalog = add_catalog(session, "White", 30)
    physical = bind(session, printer, catalog, unit=0, tray=0, remaining=30)
    session.flush()
    suggested = json.dumps([{"physical_spool_id": physical.id, "grams_used": 8}])
    session.add(AmsPrintRun(
        printer_id=printer.id, run_key="zero-usage", job_name="Zero usage",
        status="pending", allocations_json=suggested,
    ))
    session.commit()

    run = JobService.confirm_ams_run_without_usage(session, "zero-usage", status="completed", commit=False)
    assert run.status == "completed" and run.confirmed_at is not None
    session.rollback()
    assert run.status == "pending" and run.confirmed_at is None
    assert run.allocations_json == suggested

    run = JobService.confirm_ams_run_without_usage(session, "zero-usage", status="completed")
    confirmed_at = run.confirmed_at
    assert confirmed_at is not None
    assert run.print_job_id is None and run.allocations_json == "[]"
    repeated = JobService.confirm_ams_run_without_usage(session, "zero-usage", status="completed")
    assert repeated.id == run.id and repeated.confirmed_at == confirmed_at
    with pytest.raises(ValueError, match="different consumption or status"):
        JobService.confirm_ams_run_without_usage(session, "zero-usage", status="failed")
    with pytest.raises(ValueError, match="already confirmed"):
        JobService.confirm_pending_ams_run(
            session, "zero-usage", [{"physical_spool_id": physical.id, "grams_used": 8}],
            status="completed",
        )

    assert catalog.weight_remaining == physical.weight_remaining == 30
    assert printer.total_print_hours == 100
    assert session.exec(select(PrintJob)).all() == []
    assert session.exec(select(StockMovement)).all() == []


@pytest.mark.parametrize("status", ["cancelled", "failed"])
def test_incomplete_automation_does_not_guess_consumption(session, seed_data, status):
    printer, spool = seed_data["printer"], seed_data["spool"]
    payload = {
        "printer_id": printer.id,
        "model_name": "Interrupted print",
        "total_grams": 100,
        "duration_hours": 2,
        "status": status,
        "progress_percent": 60,
        "spool_allocations": [{"spool_id": spool.id, "grams_used": 100}],
        "idempotency_key": "interrupted",
    }
    assert PrintAutomationService.record_completed_print_job(session, **payload) == (None, [])
    assert PrintAutomationService.record_completed_print_job(session, **payload) == (None, [])
    run = session.exec(select(AmsPrintRun)).one()
    assert run.status == "pending"
    assert status in run.pending_reason
    assert spool.weight_remaining == 800
    assert printer.total_print_hours == 100
    assert session.exec(select(StockMovement)).all() == []


def test_legacy_job_without_physical_stock_still_deducts_catalog(session, seed_data):
    printer, spool = seed_data["printer"], seed_data["spool"]
    job = JobService.log_job(session, PrintJobCreate(
        printer_id=printer.id, spool_id=spool.id, job_name="Manual log",
        print_duration_hours=0.5, weight_used_grams=5,
    ))
    movement = session.exec(select(StockMovement)).one()
    assert job.spool_id == movement.spool_id == spool.id
    assert movement.physical_spool_id is None
    assert movement.job_id == job.id
    assert spool.weight_remaining == 795
