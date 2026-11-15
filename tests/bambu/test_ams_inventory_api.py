import json

import pytest
from sqlmodel import select

from print_pilot.core.models import (
    AmsPrintRun,
    AmsPendingSpool,
    AmsSpoolBinding,
    NotificationSettings,
    PhysicalSpool,
    PrintJob,
    Printer,
    Spool,
    StockMovement,
    SchemaVersion,
    WorkshopSettings,
)


def _physical_spool(session, catalog, *, remaining=500.0, tag="TAG-API"):
    catalog.weight_remaining = remaining
    catalog.physical_count = 1
    physical = PhysicalSpool(
        spool_id=catalog.id,
        tag_uid=tag,
        weight_netto=1000.0,
        weight_remaining=remaining,
    )
    session.add(physical)
    session.commit()
    session.refresh(physical)
    return physical


def test_physical_spool_correction_updates_catalog_and_individual_history(client, session, seed_data):
    catalog = session.get(Spool, seed_data["spool"].id)
    physical = _physical_spool(session, catalog)

    listed = client.get(f"/api/v1/spools/physical?spool_id={catalog.id}")
    assert listed.status_code == 200
    assert listed.json()[0]["id"] == physical.id
    assert listed.json()[0]["weight_remaining"] == 500.0

    metadata = client.patch(f"/api/v1/spools/{catalog.id}", json={
        "brand": "Edited brand", "color_name": "Edited color",
    })
    assert metadata.status_code == 200
    assert metadata.json()["weight_remaining"] == 500.0
    session.refresh(catalog)
    assert catalog.weight_remaining == 500.0
    assert session.exec(select(StockMovement)).all() == []

    adjusted = client.patch(
        f"/api/v1/spools/physical/{physical.id}/weight",
        json={"remaining_grams": 425},
    )
    assert adjusted.status_code == 200
    assert adjusted.json()["weight_remaining"] == 425.0
    assert adjusted.json()["is_archived"] is False
    session.refresh(catalog)
    assert catalog.weight_remaining == 425.0

    movements = client.get(f"/api/v1/history/stock?physical_spool_id={physical.id}")
    assert movements.status_code == 200
    rows = movements.json()
    assert len(rows) == 1
    assert rows[0]["spool_id"] == catalog.id
    assert rows[0]["physical_spool_id"] == physical.id
    assert rows[0]["delta_grams"] == -75.0


def test_physical_spool_correction_requires_removal_from_ams(client, session, seed_data):
    catalog = session.get(Spool, seed_data["spool"].id)
    physical = _physical_spool(session, catalog)
    session.add(AmsSpoolBinding(
        printer_id=seed_data["printer"].id,
        physical_spool_id=physical.id,
        unit_id=0,
        tray_id=0,
    ))
    session.commit()

    response = client.patch(
        f"/api/v1/spools/physical/{physical.id}/weight",
        json={"remaining_grams": 300},
    )
    assert response.status_code == 409
    session.refresh(physical)
    assert physical.weight_remaining == 500.0
    assert session.exec(select(StockMovement)).all() == []


def test_pending_ams_print_run_confirmation_is_idempotent_and_physical(client, session, seed_data):
    printer = seed_data["printer"]
    catalog = session.get(Spool, seed_data["spool"].id)
    physical = _physical_spool(session, catalog, tag="RUN-TAG")
    session.add(AmsSpoolBinding(
        printer_id=printer.id,
        physical_spool_id=physical.id,
        unit_id=0,
        tray_id=1,
    ))
    run = AmsPrintRun(
        run_key="run-api-1",
        printer_id=printer.id,
        job_name="fixture.3mf",
        status="cancelled",
        snapshots_json=json.dumps({"start": [], "finish": []}),
        allocations_json="[]",
        pending_reason="cancelled_needs_actual_usage",
    )
    session.add(run)
    session.commit()

    payload = {
        "action": "confirm",
        "status": "cancelled",
        "allocations": [{
            "physical_spool_id": physical.id,
            "spool_id": catalog.id,
            "unit_id": 0,
            "tray_id": 1,
            "grams_used": 75,
        }],
    }
    first = client.post(
        f"/api/v1/printers/{printer.id}/bambu/ams/print-runs/run-api-1/confirm",
        json=payload,
    )
    assert first.status_code == 200, first.text
    replay = client.post(
        f"/api/v1/printers/{printer.id}/bambu/ams/print-runs/run-api-1/confirm",
        json=payload,
    )
    assert replay.status_code == 200
    assert replay.json()["print_job_id"] == first.json()["print_job_id"]

    session.refresh(physical)
    session.refresh(catalog)
    assert physical.weight_remaining == 425.0
    assert catalog.weight_remaining == 425.0
    jobs = session.exec(select(PrintJob)).all()
    assert len(jobs) == 1
    assert jobs[0].idempotency_key == "run-api-1"
    assert jobs[0].status == "cancelled"
    movement_rows = session.exec(select(StockMovement)).all()
    assert len(movement_rows) == 1
    assert movement_rows[0].physical_spool_id == physical.id
    assert movement_rows[0].job_id == jobs[0].id

    changed = {
        **payload,
        "allocations": [{**payload["allocations"][0], "grams_used": 80}],
    }
    mismatch = client.post(
        f"/api/v1/printers/{printer.id}/bambu/ams/print-runs/run-api-1/confirm",
        json=changed,
    )
    assert mismatch.status_code == 409
    session.refresh(physical)
    assert physical.weight_remaining == 425.0


def test_pending_ams_print_run_can_be_confirmed_with_zero_usage(client, session, seed_data):
    run = AmsPrintRun(
        run_key="run-api-zero",
        printer_id=seed_data["printer"].id,
        job_name="aborted-before-extrusion.3mf",
        status="pending",
        allocations_json="[]",
        pending_reason="interrupted_unknown_usage",
    )
    session.add(run)
    session.commit()

    response = client.post(
        f"/api/v1/printers/{seed_data['printer'].id}/bambu/ams/print-runs/run-api-zero/confirm",
        json={"action": "no_usage", "status": "cancelled", "allocations": []},
    )
    assert response.status_code == 200
    assert response.json()["print_job_id"] is None
    assert session.exec(select(PrintJob)).all() == []
    assert session.exec(select(StockMovement)).all() == []
    session.refresh(run)
    assert run.confirmed_at is not None
    assert run.status == "cancelled"


def test_manual_job_api_resolves_exact_active_physical_binding(client, session, seed_data):
    printer = seed_data["printer"]
    catalog = session.get(Spool, seed_data["spool"].id)
    physical = _physical_spool(session, catalog, remaining=500, tag="A1B2C3D4E5F60708")
    session.add(AmsSpoolBinding(
        printer_id=printer.id, physical_spool_id=physical.id,
        unit_id=0, tray_id=0, is_active=True,
    ))
    session.commit()

    response = client.post("/api/v1/jobs", json={
        "printer_id": printer.id,
        "job_name": "manual-ams-job.3mf",
        "print_duration_hours": 0.5,
        "weight_used_grams": 75,
        "spool_allocations": [{
            "spool_id": catalog.id,
            "physical_spool_id": physical.id,
            "unit_id": 0,
            "tray_id": 0,
            "grams_used": 75,
        }],
    })

    assert response.status_code == 201, response.text
    session.refresh(physical)
    session.refresh(catalog)
    assert physical.weight_remaining == 425
    assert catalog.weight_remaining == 425
    movement = session.exec(select(StockMovement)).one()
    assert (movement.physical_spool_id, movement.delta_grams) == (physical.id, -75)


@pytest.mark.parametrize("case", ["catalog_only_after_conversion", "wrong_slot", "missing_binding"])
def test_manual_job_api_rejects_ambiguous_or_missing_physical_binding_without_deduction(
    client, session, seed_data, case,
):
    printer = seed_data["printer"]
    catalog = session.get(Spool, seed_data["spool"].id)
    physical = _physical_spool(session, catalog, remaining=500, tag="B1C2D3E4F5A60718")
    if case != "missing_binding":
        session.add(AmsSpoolBinding(
            printer_id=printer.id, physical_spool_id=physical.id,
            unit_id=0, tray_id=0, is_active=True,
        ))
        session.commit()

    allocation = {"spool_id": catalog.id, "grams_used": 50}
    if case != "catalog_only_after_conversion":
        allocation["physical_spool_id"] = physical.id
        allocation["unit_id"] = 0
        allocation["tray_id"] = 1 if case == "wrong_slot" else 0
    response = client.post("/api/v1/jobs", json={
        "printer_id": printer.id,
        "job_name": "ambiguous-manual-job.3mf",
        "print_duration_hours": 0.5,
        "weight_used_grams": 50,
        "spool_allocations": [allocation],
    })

    assert response.status_code == 422
    session.refresh(physical)
    session.refresh(catalog)
    assert physical.weight_remaining == 500
    assert catalog.weight_remaining == 500
    assert session.exec(select(PrintJob)).all() == []
    assert session.exec(select(StockMovement)).all() == []


def test_ams_api_does_not_return_printer_credentials_and_lists_pending_run(client, session, seed_data):
    printer = seed_data["printer"]
    printer.api_key = "never-return-this"
    session.add(printer)
    session.add(AmsPrintRun(
        run_key="run-api-pending",
        printer_id=printer.id,
        job_name="unknown-usage.3mf",
        status="pending",
        snapshots_json="{\"start_complete\":false}",
        allocations_json="[]",
        pending_reason="missing_final_measurement",
    ))
    session.commit()

    response = client.get(f"/api/v1/printers/{printer.id}/bambu/ams/print-runs")
    assert response.status_code == 200
    body = response.text
    assert "never-return-this" not in body
    run = response.json()["runs"][0]
    assert run["run_key"] == "run-api-pending"
    assert run["needs_confirmation"] is True
    assert run["pending_reason"] == "missing_final_measurement"


def test_printer_with_ams_history_is_not_deleted(client, session, seed_data):
    catalog = session.get(Spool, seed_data["spool"].id)
    physical = _physical_spool(session, catalog, tag="KEEP-TAG")
    binding = AmsSpoolBinding(
        printer_id=seed_data["printer"].id,
        physical_spool_id=physical.id,
        unit_id=0,
        tray_id=0,
    )
    session.add(binding)
    session.commit()

    response = client.delete(f"/api/v1/printers/{seed_data['printer'].id}")
    assert response.status_code == 409
    assert session.get(AmsSpoolBinding, binding.id) is not None


def test_backup_exports_ams_rows_and_accepts_older_snapshots(session, monkeypatch):
    from print_pilot.services import backup_service

    monkeypatch.setattr(backup_service.preferences, "load_workshop_settings", lambda: WorkshopSettings())
    monkeypatch.setattr(backup_service.notifications, "load_notification_settings", lambda: NotificationSettings())

    printer = Printer(name="P1S", model="P1S", serial_number="TEST-SERIAL")
    catalog = Spool(
        brand="Bambu Lab", series="PLA Basic", material="PLA", color_name="Black",
        color_hex="#000000", diameter=1.75, weight_netto=1000, spool_tare=220,
        weight_remaining=450, cost_per_kg=20, nozzle_temp_min=200,
        nozzle_temp_max=220, bed_temp=60, physical_count=1,
    )
    session.add_all([printer, catalog])
    session.add_all([SchemaVersion(version=version) for version in (1, 2, 3)])
    session.commit()
    physical = PhysicalSpool(spool_id=catalog.id, tag_uid="BACKUP-TAG", weight_netto=1000, weight_remaining=450)
    session.add(physical)
    session.flush()
    session.add(AmsSpoolBinding(printer_id=printer.id, physical_spool_id=physical.id, unit_id=0, tray_id=0))
    session.add(AmsPrintRun(run_key="run-backup", printer_id=printer.id, job_name="backup.3mf"))
    session.commit()

    snapshot = backup_service.export_snapshot(session)
    validated, _, _ = backup_service.validate_snapshot(backup_service.encode_snapshot(snapshot))
    assert len(validated["physicalspool"]) == 1
    assert len(validated["amsspoolbinding"]) == 1
    assert len(validated["amsprintrun"]) == 1

    for version in (1, 2):
        older = dict(snapshot)
        older_tables = dict(snapshot["tables"])
        for table in ("physicalspool", "amsspoolbinding", "amspendingspool", "amsprintrun"):
            older_tables.pop(table)
        older_tables["schemaversion"] = [
            {"version": item, "applied_at": "2026-01-01T00:00:00+00:00"}
            for item in range(1, version + 1)
        ]
        older["tables"] = older_tables
        legacy_validated, _, _ = backup_service.validate_snapshot(backup_service.encode_snapshot(older))
        assert legacy_validated["physicalspool"] == []
        assert legacy_validated["amsprintrun"] == []


@pytest.mark.parametrize("omitted_table", ["amspendingspool", "amsspoolbinding", "amsprintrun"])
def test_v3_backup_missing_ams_table_is_rejected_before_existing_records_are_touched(
    session, seed_data, monkeypatch, tmp_path, omitted_table,
):
    from print_pilot.services import backup_service

    monkeypatch.setattr(backup_service, "BACKUP_DIR", tmp_path / "restore-recovery")
    printer = seed_data["printer"]
    catalog = session.get(Spool, seed_data["spool"].id)
    physical = _physical_spool(session, catalog, tag="V3-BACKUP-TAG")
    binding = AmsSpoolBinding(
        printer_id=printer.id,
        physical_spool_id=physical.id,
        unit_id=0,
        tray_id=0,
        is_active=True,
    )
    pending = AmsPendingSpool(
        printer_id=printer.id,
        unit_id=0,
        tray_id=0,
        tray_json='{"unit_id":0,"tray_id":0,"tag_uid":null}',
        status="pending",
    )
    run = AmsPrintRun(
        run_key="v3-backup-existing-run",
        printer_id=printer.id,
        job_name="must-survive.3mf",
        status="pending",
    )
    session.add_all([binding, pending, run])
    session.add_all([SchemaVersion(version=version) for version in (1, 2, 3)])
    session.commit()
    session.refresh(pending)
    session.refresh(run)

    snapshot = backup_service.export_snapshot(session)
    snapshot["tables"].pop(omitted_table)

    with pytest.raises(ValueError, match="Incomplete backup tables"):
        backup_service.restore_snapshot(session, backup_service.encode_snapshot(snapshot))

    session.expire_all()
    assert session.get(AmsPendingSpool, pending.id).status == "pending"
    assert session.get(AmsPrintRun, run.id).run_key == "v3-backup-existing-run"
    assert session.get(AmsSpoolBinding, binding.id).physical_spool_id == physical.id
    assert session.get(PhysicalSpool, physical.id).tag_uid == "V3-BACKUP-TAG"
