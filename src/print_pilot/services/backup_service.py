"""Portable snapshots and validated, transactional database restore."""
from datetime import datetime, timezone
import json
import math
import sqlite3
from sqlmodel import SQLModel, create_engine
from sqlalchemy import insert, delete
from print_pilot.config import DATA_DIR
from print_pilot.core.models import (Spool, Printer, MaintenanceTask, PrintJob, StockMovement,
    MaintenanceEvent, SchemaVersion, SpoolCreate, PrinterCreate, MaintenanceTaskCreate,
    NotificationSettings, WorkshopSettings, PhysicalSpool, AmsSpoolBinding,
    AmsPendingSpool, AmsPrintRun)
from print_pilot.services import notification_service as notifications
from print_pilot.services import settings_service as preferences

MODELS = {m.__tablename__: m for m in (Spool, Printer, MaintenanceTask, PrintJob,
    PhysicalSpool, AmsSpoolBinding, AmsPendingSpool, AmsPrintRun,
    StockMovement, MaintenanceEvent, SchemaVersion)}
LEGACY_REQUIRED_TABLES = {
    Spool.__tablename__, Printer.__tablename__, MaintenanceTask.__tablename__,
    PrintJob.__tablename__, StockMovement.__tablename__,
    MaintenanceEvent.__tablename__, SchemaVersion.__tablename__,
}
MAX_BACKUP_BYTES = 128 * 1024 * 1024
BACKUP_DIR = DATA_DIR / "backups"


def export_snapshot(session) -> dict:
    # sqlite backup API includes committed WAL pages without stopping the app.
    source = session.get_bind().raw_connection()
    snapshot = sqlite3.connect(":memory:")
    try:
        source.driver_connection.backup(snapshot)
        snapshot.row_factory = sqlite3.Row
        tables = {name: [dict(row) for row in snapshot.execute(f'SELECT * FROM "{name}"')]
                  for name in MODELS}
    finally:
        snapshot.close()
        source.close()
    return {"format": "printpilot", "version": 1,
        "created_at": datetime.now(timezone.utc).isoformat(), "tables": tables,
        "workshop": preferences.load_workshop_settings().model_dump(),
        "notifications": notifications.load_notification_settings().model_dump()}


def encode_snapshot(value) -> bytes:
    return json.dumps(value, ensure_ascii=False, allow_nan=False).encode("utf-8")


def validate_snapshot(raw: bytes):
    if len(raw) > MAX_BACKUP_BYTES:
        raise ValueError("Backup exceeds 128 MiB")
    value = json.loads(raw)
    if value.get("format") != "printpilot" or value.get("version") != 1:
        raise ValueError("Unsupported backup format/version")
    supplied_tables = set(value.get("tables", {}))
    if not LEGACY_REQUIRED_TABLES.issubset(supplied_tables) or supplied_tables - set(MODELS):
        raise ValueError("Incomplete backup tables")
    workshop = WorkshopSettings.model_validate(value["workshop"])
    notification = NotificationSettings.model_validate(value["notifications"])
    rows = {}
    for name, model in MODELS.items():
        rows[name] = []
        # Missing tables are provisionally empty until the schema version is
        # validated below. Only backups from earlier schemas may omit them.
        for row in value["tables"].get(name, []):
            record = model.model_validate(row)
            if record.model_dump().get("id") is None and name != "schemaversion":
                raise ValueError("Backup record missing id")
            if name == "spool":
                SpoolCreate.model_validate(row)
            elif name == "printer":
                PrinterCreate.model_validate(row)
            elif name == "maintenancetask":
                MaintenanceTaskCreate.model_validate(row)
            normalized = record.model_dump()
            for field, number in normalized.items():
                if isinstance(number, float) and not math.isfinite(number):
                    raise ValueError(f"Non-finite value in {name}.{field}")
            if name == "printjob" and any(normalized[field] < 0 for field in ("cost_total", "print_duration_hours", "weight_used_grams")):
                raise ValueError("Invalid print job quantities")
            for key, item in normalized.items():
                if isinstance(item, datetime) and item.tzinfo is None:
                    normalized[key] = item.replace(tzinfo=timezone.utc)
            rows[name].append(normalized)
    schema_versions = [r["version"] for r in rows["schemaversion"]]
    schema_version = max(schema_versions, default=0)
    # SchemaVersion records are cumulative: fresh schema-v3 snapshots contain
    # [1, 2, 3], while older backups may contain only the versions known then.
    if (not schema_versions
            or schema_version > 3
            or schema_versions != list(range(1, schema_version + 1))):
        raise ValueError("Unsupported database schema version")
    if schema_version >= 3 and supplied_tables != set(MODELS):
        raise ValueError("Incomplete backup tables for database schema version 3")
    # Exercise all constraints before touching persistent data.
    staging = create_engine("sqlite:///:memory:")
    try:
        SQLModel.metadata.create_all(staging)
        with staging.begin() as connection:
            connection.exec_driver_sql("PRAGMA foreign_keys=ON")
            for table in SQLModel.metadata.sorted_tables:
                if rows.get(table.name):
                    connection.execute(insert(table), rows[table.name])
    finally:
        staging.dispose()
    return rows, workshop, notification


def _rotate_snapshots(directory, keep: int = 5):
    try:
        files = sorted(directory.glob("before-restore-*.json"), key=lambda f: f.stat().st_mtime)
        while len(files) > keep:
            oldest = files.pop(0)
            oldest.unlink(missing_ok=True)
    except Exception:
        pass


def restore_snapshot(session, raw: bytes):
    rows, workshop, notification = validate_snapshot(raw)
    recovery = export_snapshot(session)
    BACKUP_DIR.mkdir(parents=True, exist_ok=True)
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
    recovery_file = BACKUP_DIR / f"before-restore-{stamp}.json"
    preferences.atomic_json(recovery_file, recovery)
    _rotate_snapshots(BACKUP_DIR, keep=5)
    old_workshop, old_notifications = recovery["workshop"], recovery["notifications"]
    try:
        for table in reversed(SQLModel.metadata.sorted_tables):
            session.execute(delete(table))
        for table in SQLModel.metadata.sorted_tables:
            if rows.get(table.name):
                session.execute(insert(table), rows[table.name])
        session.flush()
        session.commit()
        session.expire_all()
    except Exception:
        session.rollback()
        raise

    try:
        preferences.save_workshop_settings(workshop)
        notifications.save_notification_settings(notification)
    except Exception:
        preferences.save_workshop_settings(WorkshopSettings.model_validate(old_workshop))
        notifications.save_notification_settings(NotificationSettings.model_validate(old_notifications))
        raise
    return {"restored": True, "recovery_file": recovery_file.name}
