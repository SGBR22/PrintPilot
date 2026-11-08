import json
from types import SimpleNamespace

import pytest
from sqlmodel import select

from print_pilot.core.models import (
    AmsPendingSpool, AmsPrintRun, AmsSpoolBinding, PhysicalSpool,
    PrintJob, PrintJobCreate, SpoolAllocation, StockMovement,
)
from print_pilot.services.ams_sync_service import AmsSyncService
from print_pilot.services.bambu_client import BambuLiveClient
from print_pilot.services.bambu_cloud_client import BambuCloudLiveClient
from print_pilot.services.bambu_service import BambuService
from print_pilot.services.job_service import JobService


def ams(percent, other_percent=70, *, first_tag="A1B2C3D4E5F60708", new_rfid=False):
    trays = [
        {"id": "0", "tag_uid": first_tag, "tray_type": "PLA", "remain": percent},
        {"id": "1", "tag_uid": "B1C2D3E4F5A60718", "tray_type": "PLA", "remain": other_percent},
    ]
    if new_rfid:
        trays.append({
            "id": "2", "tag_uid": "A2B3C4D5E6F70819", "tray_type": "PETG",
            "tray_sub_brands": "PETG Basic", "tray_color": "FFFFFFFF", "remain": 94,
        })
    return {
        "ams_exist_bits": "1", "tray_exist_bits": "7" if new_rfid else "3",
        "ams": [{"id": "0", "tray": [*trays, *([{"id": "3"}] if new_rfid else [{"id": "2"}, {"id": "3"}])]}],
    }


@pytest.fixture
def ams_printer(session, seed_data, monkeypatch):
    monkeypatch.setattr(
        "print_pilot.services.job_service.load_workshop_settings",
        lambda: SimpleNamespace(currency="RUB", machine_hourly_rate=0, power_watts=0, electricity_per_kwh=0),
    )
    printer_id = seed_data["printer"].id
    catalog = seed_data["spool"]
    catalog.brand = "Fixture"
    catalog.material = "PLA"
    catalog.color_name = "Black"
    catalog.color_hex = "#000000"
    session.commit()
    AmsSyncService.sync_trays(session, printer_id, [
        {"tray_id": 0, "tag_uid": "A1B2C3D4E5F60708", "brand": "Fixture", "material": "PLA", "color_hex": "#000000", "remain": 900},
        {"tray_id": 1, "tag_uid": "B1C2D3E4F5A60718", "brand": "Fixture", "material": "PLA", "color_hex": "#000000", "remain": 700},
    ])
    return printer_id


@pytest.mark.parametrize("transport", ["local", "cloud"])
def test_print_uses_only_fresh_fields_and_writes_one_linked_deduction(session, ams_printer, transport):
    service = BambuService()
    callback = lambda printer_id, data: service._on_telemetry_received(printer_id, data, session=session)
    client = (
        BambuLiveClient(ams_printer, "127.0.0.1", "test-only", "TEST", on_telemetry_update=callback)
        if transport == "local"
        else BambuCloudLiveClient(ams_printer, "TEST", "test", "test-only", on_telemetry_update=callback)
    )
    client._handle_print_report({"gcode_state": "IDLE"})
    client._handle_print_report({
        "gcode_state": "RUNNING", "subtask_id": "run-1", "subtask_name": "fixture.3mf", "ams": ams(90),
    })
    run = session.exec(select(AmsPrintRun)).one()
    assert run.status == "running"
    client._handle_print_report({"nozzle_temper": 218})
    client._handle_print_report({"ams": ams(86)})
    client._handle_print_report({"gcode_state": "FINISH", "subtask_id": "run-1"})
    assert run.status == "pending"
    assert run.pending_reason == "awaiting_finish_snapshot"
    client._handle_print_report({"bed_temper": 65})
    assert session.exec(select(PrintJob)).first() is None
    # This full snapshot arrived late and still describes the running print.
    client._handle_print_report({"ams": ams(80, 65)})
    assert run.pending_reason == "awaiting_finish_snapshot"
    assert session.exec(select(PrintJob)).first() is None
    client._handle_print_report({
        "gcode_state": "FINISH", "subtask_id": "run-1", "ams": ams(80, 65),
    })

    job = session.exec(select(PrintJob)).one()
    assert run.status == "completed"
    assert run.print_job_id == job.id
    assert job.idempotency_key == run.run_key
    assert job.weight_used_grams == 150
    assert {entry["source"] for entry in json.loads(run.allocations_json)} == {"actual"}
    print_changes = session.exec(select(StockMovement).where(StockMovement.job_id == job.id)).all()
    assert {row.delta_grams for row in print_changes} == {-100, -50}
    assert all(row.physical_spool_id for row in print_changes)

    restarted = BambuService()
    for state, remaining in (("FINISH", 80), ("RUNNING", 90)):
        restarted._on_telemetry_received(ams_printer, {
            "gcode_state": state, "subtask_id": "run-1", "ams": ams(remaining),
        }, session=session)
    assert len(session.exec(select(AmsPrintRun)).all()) == 1
    assert len(session.exec(select(PrintJob)).all()) == 1
    assert sorted(row.weight_remaining for row in session.exec(select(PhysicalSpool))) == [650, 800]


@pytest.mark.parametrize("failure", ["FAILED", "CANCELLED", "unknown_weight", "changed_binding"])
def test_unsafe_finish_remains_pending_without_mutating_stock(session, ams_printer, failure):
    service = BambuService()
    service._on_telemetry_received(ams_printer, {"gcode_state": "IDLE"}, session=session)
    service._on_telemetry_received(ams_printer, {
        "gcode_state": "RUNNING", "subtask_id": "run-2", "ams": ams(90),
    }, session=session)
    finish = ams(80, -1) if failure == "unknown_weight" else ams(80)
    if failure == "changed_binding":
        finish = ams(80, first_tag="C1D2E3F4A5B60718")
    service._on_telemetry_received(ams_printer, {
        "gcode_state": failure if failure in {"FAILED", "CANCELLED"} else "FINISH",
        "subtask_id": "run-2", "ams": finish,
    }, session=session)
    service._on_telemetry_received(ams_printer, {"gcode_state": "IDLE", "ams": ams(80)}, session=session)

    run = session.exec(select(AmsPrintRun)).one()
    assert run.status == "pending"
    assert run.pending_reason
    if failure == "unknown_weight":
        assert [entry["grams_used"] for entry in json.loads(run.allocations_json)] == [100]
    assert session.exec(select(PrintJob)).first() is None
    assert sorted(row.weight_remaining for row in session.exec(select(PhysicalSpool))) == [700, 900]


def test_finish_without_start_creates_one_pending_across_restart(session, ams_printer):
    report = {"gcode_state": "FINISH", "subtask_id": "missing-start", "ams": ams(70)}
    for _ in range(2):
        BambuService()._on_telemetry_received(ams_printer, report, session=session)

    run = session.exec(select(AmsPrintRun)).one()
    assert run.status == "pending"
    assert run.pending_reason == "unknown_start"
    assert session.exec(select(PrintJob)).first() is None


def test_duplicate_finish_refreshes_inventory_without_rewinding_job_lifecycle(session, ams_printer):
    service = BambuService()
    task = "lifecycle-replay-1"
    service._on_telemetry_received(ams_printer, {"gcode_state": "IDLE", "ams": ams(90, 70)}, session=session)
    service._on_telemetry_received(ams_printer, {
        "gcode_state": "RUNNING", "subtask_id": task, "ams": ams(90, 70),
    }, session=session)
    service._on_telemetry_received(ams_printer, {
        "gcode_state": "FINISH", "subtask_id": task, "ams": ams(80, 65),
    }, session=session)
    run = session.exec(select(AmsPrintRun)).one()
    assert run.status == "completed"
    assert session.exec(select(PrintJob)).one().weight_used_grams == 150

    service._on_telemetry_received(ams_printer, {"gcode_state": "IDLE", "ams": ams(80, 65)}, session=session)
    gcode_state = service._gcode_states[ams_printer]
    start_snapshot = service._start_snapshots.get(ams_printer)
    assert gcode_state == "IDLE"

    # This is a fresh full AMS packet, but its terminal task ID is a duplicate.
    # Inventory discovery is allowed; print lifecycle and stock remain idempotent.
    service._on_telemetry_received(ams_printer, {
        "gcode_state": "FINISH", "subtask_id": task, "ams": ams(80, 65, new_rfid=True),
    }, session=session)
    assert len(session.exec(select(AmsPrintRun)).all()) == 1
    assert len(session.exec(select(PrintJob)).all()) == 1
    assert service._gcode_states[ams_printer] == "IDLE"
    assert service._start_snapshots.get(ams_printer) == start_snapshot
    discovered = session.exec(select(PhysicalSpool).where(
        PhysicalSpool.tag_uid == "A2B3C4D5E6F70819",
    )).one()
    assert discovered.weight_remaining == pytest.approx(1000)
    assert sorted(row.weight_remaining for row in session.exec(select(PhysicalSpool))) == [650, 800, 1000]

    # An anonymous LAN print can start after this stale terminal packet without PREPARE.
    service._on_telemetry_received(ams_printer, {"gcode_state": "RUNNING"}, session=session)
    runs = session.exec(select(AmsPrintRun).order_by(AmsPrintRun.id)).all()
    assert len(runs) == 2
    assert runs[-1].status == "running"


def test_anonymous_lan_start_uses_recent_fresh_snapshot_and_finishes_after_restart(session, ams_printer):
    service = BambuService()
    service._on_telemetry_received(ams_printer, {"gcode_state": "IDLE", "ams": ams(90)}, session=session)
    service._on_telemetry_received(ams_printer, {"gcode_state": "RUNNING"}, session=session)
    run = session.exec(select(AmsPrintRun)).one()
    assert run.status == "running"
    assert json.loads(run.snapshots_json)["start_complete"] is True

    restarted = BambuService()
    terminal = {"gcode_state": "FINISH", "ams": ams(75)}
    restarted._on_telemetry_received(ams_printer, terminal, session=session)
    restarted._on_telemetry_received(ams_printer, terminal, session=session)

    assert session.exec(select(AmsPrintRun)).one().status == "completed"
    assert session.exec(select(PrintJob)).one().weight_used_grams == 150


def test_confirmed_no_usage_cannot_be_reopened_by_late_finish(session, ams_printer):
    service = BambuService()
    service._on_telemetry_received(ams_printer, {"gcode_state": "IDLE"}, session=session)
    service._on_telemetry_received(ams_printer, {
        "gcode_state": "RUNNING", "task_id": "no-usage", "ams": ams(90),
    }, session=session)
    service._on_telemetry_received(ams_printer, {
        "gcode_state": "FINISH", "task_id": "no-usage",
    }, session=session)
    run = session.exec(select(AmsPrintRun)).one()
    assert run.pending_reason == "awaiting_finish_snapshot"
    JobService.confirm_ams_run_without_usage(session, run.run_key, status="completed")

    BambuService()._on_telemetry_received(ams_printer, {
        "gcode_state": "FINISH", "task_id": "no-usage", "ams": ams(80),
    }, session=session)

    assert run.confirmed_at is not None
    assert run.print_job_id is None
    assert session.exec(select(PrintJob)).first() is None
    assert sorted(row.weight_remaining for row in session.exec(select(PhysicalSpool))) == [700, 900]


def test_run_reuses_task_identity_across_partial_start_and_subtask_reports(session, ams_printer):
    service = BambuService()
    client = BambuLiveClient(
        ams_printer, "127.0.0.1", "test-only", "TEST",
        on_telemetry_update=lambda printer_id, data: service._on_telemetry_received(
            printer_id, data, session=session,
        ),
    )
    client._handle_print_report({"gcode_state": "PREPARE", "task_id": "task-1", "ams": ams(90)})
    client._handle_print_report({"gcode_state": "RUNNING"})
    run = session.exec(select(AmsPrintRun)).one()
    original_key = run.run_key
    client._handle_print_report({"task_id": "task-1", "subtask_id": "subtask-1"})

    restarted = BambuService()
    terminal = {"gcode_state": "FINISH", "subtask_id": "subtask-1", "ams": ams(80)}
    restarted._on_telemetry_received(ams_printer, terminal, session=session)
    restarted._on_telemetry_received(ams_printer, terminal, session=session)

    assert session.exec(select(AmsPrintRun)).one().run_key == original_key
    assert run.status == "completed"
    assert session.exec(select(PrintJob)).one().weight_used_grams == 100


def test_prepare_after_restart_closes_old_anonymous_run_before_new_run(session, ams_printer):
    service = BambuService()
    service._on_telemetry_received(ams_printer, {"gcode_state": "IDLE"}, session=session)
    service._on_telemetry_received(ams_printer, {"gcode_state": "RUNNING", "ams": ams(90)}, session=session)

    restarted = BambuService()
    restarted._on_telemetry_received(ams_printer, {"gcode_state": "PREPARE", "ams": ams(85)}, session=session)
    restarted._on_telemetry_received(ams_printer, {"gcode_state": "RUNNING", "ams": ams(85)}, session=session)
    previous, current = session.exec(select(AmsPrintRun).order_by(AmsPrintRun.id)).all()
    assert previous.status == "pending"
    assert previous.pending_reason == "interrupted_by_new_print"
    assert current.status == "running"
    assert previous.run_key != current.run_key


@pytest.mark.parametrize("mode", ["automatic", "manual"])
def test_idle_replay_does_not_overwrite_job_deduction(session, ams_printer, mode):
    affected = session.exec(select(PhysicalSpool).where(PhysicalSpool.tag_uid == "A1B2C3D4E5F60708")).one()
    if mode == "automatic":
        service = BambuService()
        service._on_telemetry_received(ams_printer, {"gcode_state": "IDLE"}, session=session)
        service._on_telemetry_received(ams_printer, {
            "gcode_state": "RUNNING", "subtask_id": "idle-replay", "ams": ams(90),
        }, session=session)
        service._on_telemetry_received(ams_printer, {
            "gcode_state": "FINISH", "subtask_id": "idle-replay", "ams": ams(70),
        }, session=session)
    else:
        JobService.log_job(session, PrintJobCreate(
            printer_id=ams_printer, job_name="manual fixture", print_duration_hours=0.5,
            weight_used_grams=200,
            spool_allocations=[SpoolAllocation(physical_spool_id=affected.id, grams_used=200)],
        ))

    job = session.exec(select(PrintJob)).one()
    assert affected.weight_remaining == 700
    BambuService()._on_telemetry_received(ams_printer, {
        "gcode_state": "IDLE", "ams": ams(90, 65),
    }, session=session)

    assert affected.weight_remaining == 700
    other = session.exec(select(PhysicalSpool).where(PhysicalSpool.tag_uid == "B1C2D3E4F5A60718")).one()
    # Percent-only RFID telemetry is not a measured inventory balance.
    assert other.weight_remaining == 700
    movements = session.exec(select(StockMovement).where(
        StockMovement.physical_spool_id == affected.id,
    ).order_by(StockMovement.id)).all()
    assert [(row.job_id, row.delta_grams) for row in movements] == [(None, 900), (job.id, -200)]


@pytest.mark.parametrize("measurement_unit", ["percent", "grams"])
def test_confirmed_rebinding_preserves_job_deduction(session, ams_printer, measurement_unit):
    physical = session.exec(select(PhysicalSpool).where(PhysicalSpool.tag_uid == "A1B2C3D4E5F60708")).one()
    job = JobService.log_job(session, PrintJobCreate(
        printer_id=ams_printer, job_name="manual fixture", print_duration_hours=0.5,
        weight_used_grams=200,
        spool_allocations=[SpoolAllocation(physical_spool_id=physical.id, grams_used=200)],
    ))
    stale_tray = {"tray_id": 2, "material": "PLA", "color_hex": "#112233"}
    if measurement_unit == "percent":
        AmsSyncService.sync_telemetry(session, ams_printer, [{**stale_tray, "remain_percent": 90}])
    else:
        AmsSyncService.sync_trays(session, ams_printer, [{**stale_tray, "remain": 900}])
    pending = session.exec(select(AmsPendingSpool)).one()

    resolved = AmsSyncService.resolve_pending(session, pending.id, "existing", physical_spool_id=physical.id)

    assert resolved.status == "resolved"
    assert resolved.physical_spool_id == physical.id
    binding = session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.physical_spool_id == physical.id, AmsSpoolBinding.is_active.is_(True),
    )).one()
    assert (binding.printer_id, binding.unit_id, binding.tray_id) == (ams_printer, 0, 2)
    assert physical.weight_remaining == 700
    movements = session.exec(select(StockMovement).where(
        StockMovement.physical_spool_id == physical.id,
    ).order_by(StockMovement.id)).all()
    assert [(row.job_id, row.delta_grams) for row in movements] == [(None, 900), (job.id, -200)]
