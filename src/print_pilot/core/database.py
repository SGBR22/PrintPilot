from contextlib import closing, nullcontext
from datetime import datetime, timezone, timedelta
from pathlib import Path
import sqlite3

from sqlmodel import SQLModel, Session, create_engine, select
from sqlalchemy import event
from print_pilot.config import settings
from print_pilot.core.models import Spool, Printer, MaintenanceTask, PrintJob, SchemaVersion


connect_args = {"check_same_thread": False, "timeout": 15.0}
engine = create_engine(
    settings.database_url,
    echo=False,
    connect_args=connect_args,
)


@event.listens_for(engine, "connect")
def set_sqlite_pragma(dbapi_connection, connection_record):
    cursor = dbapi_connection.cursor()
    cursor.execute("PRAGMA journal_mode=WAL")
    cursor.execute("PRAGMA synchronous=NORMAL")
    cursor.execute("PRAGMA foreign_keys=ON")
    cursor.execute("PRAGMA busy_timeout=15000")
    cursor.close()


def get_session():
    with Session(engine) as session:
        yield session


def seed_demo_data(session: Session) -> None:
    # Check if printers already exist
    existing_printer = session.exec(select(Printer)).first()
    if existing_printer:
        return

    now = datetime.now(timezone.utc)

    # 1. Seed demo printers
    p1s = Printer(
        name="Bambu Lab P1S",
        model="P1S Combo",
        kinematics="CoreXY",
        nozzle_diameter=0.4,
        nozzle_material="Hardened Steel",
        total_print_hours=142.5,
        created_at=now - timedelta(days=60),
    )
    session.add(p1s)
    session.commit()
    session.refresh(p1s)

    voron = Printer(
        name="Voron 2.4 R2",
        model="Voron 2.4 350mm",
        kinematics="CoreXY",
        nozzle_diameter=0.4,
        nozzle_material="Tungsten Carbide",
        total_print_hours=320.0,
        created_at=now - timedelta(days=120),
    )
    session.add(voron)
    session.commit()
    session.refresh(voron)

    # 2. Seed demo spools
    spools = [
        Spool(
            brand="Bambu Lab",
            material="PLA",
            color_name="Matte Charcoal",
            color_hex="#1e293b",
            diameter=1.75,
            weight_netto=1000.0,
            spool_tare=240.0,
            weight_remaining=640.0,
            cost_per_kg=24.99,
            nozzle_temp_min=200,
            nozzle_temp_max=220,
            bed_temp=55,
            dry_temp=45,
            dry_hours=6,
            location="AMS Slot 1",
            notes="Reliable daily matte filament",
            created_at=now - timedelta(days=20),
        ),
        Spool(
            brand="eSUN",
            material="PETG",
            color_name="Solid White",
            color_hex="#f8fafc",
            diameter=1.75,
            weight_netto=1000.0,
            spool_tare=220.0,
            weight_remaining=820.0,
            cost_per_kg=19.50,
            nozzle_temp_min=235,
            nozzle_temp_max=250,
            bed_temp=80,
            dry_temp=65,
            dry_hours=8,
            location="Drybox 1",
            notes="Dries at 65C before functional brackets",
            created_at=now - timedelta(days=15),
        ),
        Spool(
            brand="Polymaker",
            material="PA-CF",
            color_name="Carbon Black",
            color_hex="#0f172a",
            diameter=1.75,
            weight_netto=750.0,
            spool_tare=250.0,
            weight_remaining=480.0,
            cost_per_kg=65.00,
            nozzle_temp_min=270,
            nozzle_temp_max=300,
            bed_temp=100,
            dry_temp=80,
            dry_hours=12,
            location="Ablaze Heated Drybox",
            notes="High stiffness parts, requires hardened nozzle",
            created_at=now - timedelta(days=10),
        ),
    ]
    for s in spools:
        session.add(s)
    session.commit()
    for s in spools:
        session.refresh(s)

    # 3. Seed demo maintenance tasks for P1S
    tasks = [
        MaintenanceTask(
            printer_id=p1s.id,
            task_type="rails_lube",
            interval_hours=150.0,
            interval_days=90,
            last_performed_hours=130.0,
            last_performed_date=now - timedelta(days=14),
            status="OK",
        ),
        MaintenanceTask(
            printer_id=p1s.id,
            task_type="belt_tension",
            interval_hours=200.0,
            interval_days=120,
            last_performed_hours=100.0,
            last_performed_date=now - timedelta(days=35),
            status="OK",
        ),
        MaintenanceTask(
            printer_id=p1s.id,
            task_type="silica_gel",
            interval_hours=None,
            interval_days=30,
            last_performed_hours=110.0,
            last_performed_date=now - timedelta(days=28),
            status="SOON",
        ),
        MaintenanceTask(
            printer_id=voron.id,
            task_type="filter_change",
            interval_hours=100.0,
            interval_days=60,
            last_performed_hours=210.0,
            last_performed_date=now - timedelta(days=65),
            status="OVERDUE",
        ),
    ]
    for t in tasks:
        session.add(t)
    session.commit()

    # 4. Seed demo print job
    job = PrintJob(
        printer_id=p1s.id,
        spool_id=spools[0].id,
        job_name="Hydra_AMS_Silica_Tray.3mf",
        print_duration_hours=4.5,
        weight_used_grams=95.0,
        cost_total=round((95.0 / 1000.0) * spools[0].cost_per_kg, 2),
        timestamp=now - timedelta(days=1),
    )
    session.add(job)
    session.commit()


LATEST_SCHEMA_VERSION = 3


def _migrate_tables(eng, *, connection=None) -> None:
    """Safely adds missing columns to existing SQLite tables during schema upgrades."""
    columns_by_table = {
        "printer": [
            ("machine_hourly_rate", "REAL DEFAULT NULL"),
            ("power_watts", "REAL DEFAULT NULL"),
            ("connection_type", "TEXT DEFAULT 'offline'"),
            ("ip_address", "TEXT DEFAULT NULL"),
            ("port", "INTEGER DEFAULT NULL"),
            ("api_key", "TEXT DEFAULT NULL"),
            ("is_online", "BOOLEAN DEFAULT 0"),
            ("current_state", "TEXT DEFAULT 'offline'"),
            ("hotend_temp", "REAL DEFAULT NULL"),
            ("target_hotend_temp", "REAL DEFAULT NULL"),
            ("bed_temp", "REAL DEFAULT NULL"),
            ("target_bed_temp", "REAL DEFAULT NULL"),
            ("print_progress", "REAL DEFAULT NULL"),
            ("current_job_name", "TEXT DEFAULT NULL"),
            ("last_seen", "TIMESTAMP DEFAULT NULL"),
            ("serial_number", "TEXT DEFAULT NULL"),
            ("ams_data", "TEXT DEFAULT NULL"),
            ("cloud_user_id", "TEXT DEFAULT NULL"),
            ("cloud_region", "TEXT DEFAULT 'global'"),
        ],
        "spool": [
            ("is_archived", "BOOLEAN NOT NULL DEFAULT 0"),
            ("physical_count", "INTEGER NOT NULL DEFAULT 0"),
            ("series", "TEXT"),
        ],
        "physicalspool": [
            ("is_archived", "BOOLEAN NOT NULL DEFAULT 0"),
        ],
        "printjob": [
            ("cost_filament", "REAL"),
            ("cost_machine", "REAL"),
            ("cost_electricity", "REAL"),
            ("currency", "TEXT NOT NULL DEFAULT 'RUB'"),
            ("cost_settings_json", "TEXT"),
            ("slicer_name", "TEXT"),
            ("layer_height", "REAL"),
            ("total_layers", "INTEGER"),
            ("thumbnail_base64", "TEXT"),
            ("spool_allocations_json", "TEXT"),
            ("notes", "TEXT DEFAULT NULL"),
            ("status", "TEXT DEFAULT 'completed'"),
            ("idempotency_key", "TEXT"),
        ],
        "stockmovement": [
            ("physical_spool_id", "INTEGER REFERENCES physicalspool(id)"),
        ],
    }
    indexes_by_table = {
        "printjob": "CREATE UNIQUE INDEX IF NOT EXISTS ix_printjob_idempotency_key "
                    "ON printjob (idempotency_key)",
        "stockmovement": "CREATE INDEX IF NOT EXISTS ix_stockmovement_physical_spool_id "
                         "ON stockmovement (physical_spool_id)",
    }

    with (eng.begin() if connection is None else nullcontext(connection)) as conn:
        for table_name, columns_to_add in columns_by_table.items():
            existing_cols = {
                row[1]
                for row in conn.exec_driver_sql(
                    f"PRAGMA table_info({table_name})"
                ).fetchall()
            }
            if not existing_cols:
                continue

            try:
                for col_name, col_def in columns_to_add:
                    if col_name not in existing_cols:
                        conn.exec_driver_sql(
                            f"ALTER TABLE {table_name} ADD COLUMN {col_name} {col_def}"
                        )
                if table_name in indexes_by_table:
                    conn.exec_driver_sql(indexes_by_table[table_name])
            except Exception as exc:
                raise RuntimeError(
                    f"Database migration failed for {table_name} table: {exc}"
                ) from exc


def init_db(engine_instance=None) -> None:
    eng = engine_instance or engine
    database_path = eng.url.database
    with eng.begin() as connection:
        # SQLite needs an explicit transaction for transactional DDL and serialized upgrades.
        connection.exec_driver_sql("BEGIN IMMEDIATE")
        tables = {r[0] for r in connection.exec_driver_sql("SELECT name FROM sqlite_master WHERE type='table'")}
        versions = {r[0] for r in connection.exec_driver_sql("SELECT version FROM schemaversion")} if "schemaversion" in tables else set()
        if any(v > LATEST_SCHEMA_VERSION for v in versions):
            raise RuntimeError("Database was created by a newer PrintPilot version")

        if (database_path and database_path != ":memory:" and Path(database_path).exists()
                and tables.intersection(SQLModel.metadata.tables)
                and LATEST_SCHEMA_VERSION not in versions):
            # Preserve a consistent pre-upgrade copy, including SQLite WAL pages.
            directory = Path(database_path).parent / "backups"
            directory.mkdir(parents=True, exist_ok=True)
            stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%S%fZ")
            backup_path = directory / f"pre-studio-schema-{stamp}.db"
            with closing(sqlite3.connect(database_path)) as source, closing(sqlite3.connect(backup_path)) as target:
                source.backup(target)

        SQLModel.metadata.create_all(connection)
        _migrate_tables(eng, connection=connection)
        with Session(connection) as session:
            for version in range(1, LATEST_SCHEMA_VERSION + 1):
                if version not in versions:
                    session.add(SchemaVersion(version=version))
            session.commit()
    if settings.seed_demo_data:
        with Session(eng) as session:
            seed_demo_data(session)
