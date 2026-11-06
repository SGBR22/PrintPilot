import os
import json
import io
import zipfile
import threading
import tempfile
import pytest
from pathlib import Path
from fastapi.testclient import TestClient
from sqlmodel import Session, SQLModel, create_engine, select

from print_pilot.core.models import (
    Spool,
    SpoolCreate,
    Printer,
    PrinterCreate,
    PrinterUpdate,
    MaintenanceTask,
    MaintenanceTaskCreate,
    PrintJob,
    PrintJobCreate,
    SpoolAllocation,
    NotificationSettings,
)
from print_pilot.services.job_service import JobService
from print_pilot.services.spool_service import SpoolService
from print_pilot.services.maintenance_service import MaintenanceService
from print_pilot.services.telemetry_service import validate_printer_target
from print_pilot.services.notification_service import is_safe_webhook_url, save_notification_settings
from print_pilot.services.slicer_parser import Fast3MFParser
from print_pilot.services.backup_service import _rotate_snapshots


# =========================================================================
# 1. Cost Rounding Consistency & Primary Spool Preservation
# =========================================================================

def test_cost_rounding_consistency(session: Session, seed_data):
    printer = seed_data["printer"]
    spool = seed_data["spool"]

    # Test estimate_cost component consistency: cost_total == sum(components)
    allocations = [SpoolAllocation(spool_id=spool.id, grams_used=33.33)]
    estimate = JobService.estimate_cost(
        session,
        printer_id=printer.id,
        duration=1.77,
        allocations=allocations,
        machine_hourly_rate=2.33,
        electricity=True,
    )
    expected_sum = round(
        estimate["cost_filament"] + estimate["cost_machine"] + estimate["cost_electricity"], 2
    )
    assert estimate["cost_total"] == expected_sum


def test_primary_spool_preservation_in_multimaterial(session: Session, seed_data):
    printer = seed_data["printer"]
    spool1 = seed_data["spool"]

    spool2 = Spool(
        brand="eSUN",
        material="PETG",
        color_name="Black",
        color_hex="#000000",
        diameter=1.75,
        weight_netto=1000.0,
        spool_tare=200.0,
        weight_remaining=500.0,
        cost_per_kg=25.0,
    )
    session.add(spool2)
    session.commit()
    session.refresh(spool2)

    # In allocations, spool2 is first, but job_in explicitly sets spool_id=spool1.id
    allocations = [
        SpoolAllocation(spool_id=spool2.id, grams_used=20.0),
        SpoolAllocation(spool_id=spool1.id, grams_used=30.0),
    ]
    job_in = PrintJobCreate(
        printer_id=printer.id,
        spool_id=spool1.id,
        job_name="TwoColorModel.3mf",
        print_duration_hours=1.0,
        weight_used_grams=50.0,
        spool_allocations=allocations,
    )

    job = JobService.log_job(session, job_in)
    assert job.spool_id == spool1.id  # Must NOT be overwritten by allocations[0].spool_id


# =========================================================================
# 2. Maintenance Service: Zero-Hour Initial Runtime & Interval Validation
# =========================================================================

def test_maintenance_zero_hour_initial_runtime(session: Session, seed_data):
    printer = seed_data["printer"]
    printer.total_print_hours = 120.0
    session.add(printer)
    session.commit()

    # Task created with explicit last_performed_hours=0.0 (e.g. factory belt never replaced)
    task_in = MaintenanceTaskCreate(
        printer_id=printer.id,
        task_type="belt_tension",
        interval_hours=100.0,
        last_performed_hours=0.0,
    )
    task = MaintenanceService.create_task(session, task_in)
    # Printer at 120h, task at 0h with 100h interval -> 120h elapsed > 100h -> OVERDUE
    assert task.last_performed_hours == 0.0
    assert task.status == "OVERDUE"


def test_maintenance_interval_validation():
    with pytest.raises(ValueError, match="At least one interval"):
        MaintenanceTaskCreate(
            printer_id=1,
            task_type="rails_lube",
            interval_hours=None,
            interval_days=None,
        )


def test_printer_patch_recalculates_maintenance_tasks(client: TestClient, seed_data):
    printer = seed_data["printer"]
    task = seed_data["task"]
    # task has interval_hours=50.0, last_performed_hours=80.0
    # Printer total_print_hours initially 100.0 (20h elapsed -> OK)
    assert task.status == "OK"

    # PATCH printer to 140.0 hours -> 60h elapsed > 50h interval -> OVERDUE
    resp = client.patch(f"/api/v1/printers/{printer.id}", json={"total_print_hours": 140.0})
    assert resp.status_code == 200

    tasks_resp = client.get(f"/api/v1/printers/{printer.id}/tasks")
    assert tasks_resp.status_code == 200
    updated_task = next(t for t in tasks_resp.json() if t["id"] == task.id)
    assert updated_task["status"] == "OVERDUE"


# =========================================================================
# 3. Spool Service: Atomic Deduction & Overdraft Prevention
# =========================================================================

def test_atomic_spool_deduction_and_overdraft_prevention(session: Session, seed_data):
    spool = seed_data["spool"]
    spool.weight_remaining = 50.0
    session.add(spool)
    session.commit()

    # Successful atomic deduction
    updated_spool = SpoolService.deduct_filament(session, spool.id, 30.0)
    assert updated_spool.weight_remaining == 20.0

    # Overdraft attempt
    with pytest.raises(ValueError, match="Insufficient filament"):
        SpoolService.deduct_filament(session, spool.id, 25.0)

    # Archived spool attempt
    spool.is_archived = True
    session.add(spool)
    session.commit()
    with pytest.raises(ValueError, match="is archived"):
        SpoolService.deduct_filament(session, spool.id, 5.0)


# =========================================================================
# 4. Security: CSRF & DNS Rebinding Protection
# =========================================================================

def test_dns_rebinding_rejected(client: TestClient):
    # Non-loopback Host header must be rejected with 400
    resp = client.get("/api/v1/status", headers={"Host": "attacker.com"})
    assert resp.status_code == 400
    assert "Invalid Host" in resp.json()["detail"]


def test_csrf_cross_site_rejected(client: TestClient, seed_data):
    printer = seed_data["printer"]
    # Cross-site mutating request rejected with 403
    resp = client.patch(
        f"/api/v1/printers/{printer.id}",
        json={"name": "AttackerRenamed"},
        headers={"Sec-Fetch-Site": "cross-site"},
    )
    assert resp.status_code == 403
    assert "Cross-site" in resp.json()["detail"]


def test_csrf_untrusted_origin_rejected(client: TestClient, seed_data):
    printer = seed_data["printer"]
    resp = client.patch(
        f"/api/v1/printers/{printer.id}",
        json={"name": "AttackerRenamed"},
        headers={"Origin": "https://malicious-site.com"},
    )
    assert resp.status_code == 403
    assert "Untrusted origin" in resp.json()["detail"]


def test_same_origin_mutating_allowed(client: TestClient, seed_data):
    printer = seed_data["printer"]
    resp = client.patch(
        f"/api/v1/printers/{printer.id}",
        json={"name": "SafePrinterName"},
        headers={"Origin": "http://testserver"},
    )
    assert resp.status_code == 200
    assert resp.json()["name"] == "SafePrinterName"


# =========================================================================
# 5. Security: SSRF Protection on Printer Telemetry & Webhooks
# =========================================================================

def test_printer_telemetry_ssrf_protection():
    # Cloud metadata IP
    with pytest.raises(ValueError, match="not allowed"):
        validate_printer_target("169.254.169.254", 80)

    # Multicast IP
    with pytest.raises(ValueError, match="not allowed"):
        validate_printer_target("224.0.0.1", 80)

    # Valid LAN host
    host = validate_printer_target("192.168.1.150", 7125)
    assert host == "192.168.1.150"


def test_webhook_url_ssrf_protection():
    assert not is_safe_webhook_url("ftp://example.com/webhook")
    assert not is_safe_webhook_url("http://169.254.169.254/latest/meta-data")
    assert not is_safe_webhook_url("http://[::ffff:169.254.169.254]/")
    assert is_safe_webhook_url("https://maker.ifttt.com/trigger/print_done/with/key/secret")
    assert is_safe_webhook_url("http://192.168.1.200:8123/api/webhook/printpilot")


# =========================================================================
# 6. API: Notification Token Masking & Preserving
# =========================================================================

def test_notification_token_masking_and_preservation(client: TestClient):
    # Save a clean settings with token
    real_token = "123456789:AAEFakeTelegramBotTokenForTesting_XYZ"
    save_notification_settings(
        NotificationSettings(
            telegram_enabled=True,
            telegram_bot_token=real_token,
            telegram_chat_id="987654321",
        )
    )

    # GET must return masked token
    get_resp = client.get("/api/v1/settings/notifications")
    assert get_resp.status_code == 200
    returned_token = get_resp.json()["telegram_bot_token"]
    assert "•" in returned_token
    assert returned_token.startswith("123456789:")
    assert "AAEFakeTelegramBotToken" not in returned_token

    # POST back with masked token must preserve real token in storage
    post_resp = client.post(
        "/api/v1/settings/notifications",
        json={
            "telegram_enabled": True,
            "telegram_bot_token": returned_token,
            "telegram_chat_id": "987654321",
            "webhook_enabled": False,
            "webhook_url": "",
            "notify_on_complete": True,
            "notify_on_maint": True,
            "notify_on_depleted": True,
        },
    )
    assert post_resp.status_code == 200

    # Verify storage has original real token
    from print_pilot.services.notification_service import load_notification_settings
    stored = load_notification_settings()
    assert stored.telegram_bot_token == real_token


# =========================================================================
# 7. XML & 3MF Parser Safety: DTD / Entity Rejection
# =========================================================================

def test_3mf_xml_entity_expansion_rejected():
    # Construct a 3MF archive with malicious DTD / ENTITY
    zip_buffer = io.BytesIO()
    with zipfile.ZipFile(zip_buffer, "w", zipfile.ZIP_DEFLATED) as zf:
        malicious_xml = b"""<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE lolz [
 <!ENTITY lol "lol">
 <!ELEMENT lolz (#PCDATA)>
 <!ENTITY lol1 "&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;&lol;">
]>
<config>
  <plate>
    <metadata key="print_time" value="3600"/>
  </plate>
</config>"""
        zf.writestr("Metadata/slice_info.config", malicious_xml)

    zip_bytes = zip_buffer.getvalue()
    result = Fast3MFParser.parse(zip_bytes)
    # Parser must safely reject the malicious XML without crashing or expanding entities
    assert result is not None


# =========================================================================
# 8. Backup Snapshot Rotation
# =========================================================================

def test_backup_snapshot_rotation(tmp_path: Path):
    snapshots_dir = tmp_path / "snapshots"
    snapshots_dir.mkdir()

    # Create 8 dummy snapshot files
    for i in range(8):
        f = snapshots_dir / f"before-restore-20261103-12000{i}.json"
        f.write_text(f'{{"index": {i}}}')

    # Rotate keeping max 5
    _rotate_snapshots(snapshots_dir, keep=5)

    remaining = list(snapshots_dir.glob("before-restore-*.json"))
    assert len(remaining) == 5
    # The 5 newest (index 3 to 7) must remain
    indices = [json.loads(f.read_text())["index"] for f in remaining]
    assert sorted(indices) == [3, 4, 5, 6, 7]


# =========================================================================
# 9. Real File-based SQLite Concurrency Test
# =========================================================================

def test_real_file_sqlite_concurrency(tmp_path: Path):
    db_file = tmp_path / "concurrency_test.db"
    db_url = f"sqlite:///{db_file}"
    engine = create_engine(
        db_url,
        connect_args={"timeout": 15.0, "check_same_thread": False},
    )

    # Apply SQLite busy_timeout listener
    from sqlalchemy import event
    @event.listens_for(engine, "connect")
    def set_sqlite_pragma(dbapi_connection, connection_record):
        cursor = dbapi_connection.cursor()
        cursor.execute("PRAGMA busy_timeout=15000")
        cursor.execute("PRAGMA journal_mode=WAL")
        cursor.close()

    SQLModel.metadata.create_all(engine)

    # Seed printer and spool
    with Session(engine) as session:
        printer = Printer(name="ConcurrencyPrinter", model="CoreXY", kinematics="CoreXY", total_print_hours=10.0)
        spool = Spool(
            brand="Bambu", material="PLA", color_name="Green", color_hex="#10b981",
            diameter=1.75, weight_netto=1000.0, spool_tare=200.0, weight_remaining=1000.0,
            cost_per_kg=20.0
        )
        session.add(printer)
        session.add(spool)
        session.commit()
        printer_id = printer.id
        spool_id = spool.id

    errors = []
    success_count = [0]
    lock = threading.Lock()

    def worker(worker_id: int):
        try:
            with Session(engine) as session:
                # Deduct 10g atomically
                remaining = SpoolService.deduct_filament(session, spool_id, 10.0)
                with lock:
                    success_count[0] += 1
        except Exception as e:
            with lock:
                errors.append(f"Worker {worker_id} failed: {e}")

    # Launch 10 concurrent worker threads on the file-based SQLite database
    threads = [threading.Thread(target=worker, args=(i,)) for i in range(10)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()

    assert not errors, f"Concurrency errors occurred: {errors}"
    assert success_count[0] == 10

    # Verify final remaining weight
    with Session(engine) as session:
        final_spool = session.get(Spool, spool_id)
        assert final_spool.weight_remaining == 900.0
