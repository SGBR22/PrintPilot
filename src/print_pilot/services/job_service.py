from datetime import timezone
from hashlib import sha256
from typing import Optional
import json
import math
from sqlalchemy import update, func, or_
from sqlalchemy.dialects.sqlite import insert
from sqlmodel import Session, select
from print_pilot.core.models import (
    AmsPrintRun, AmsSpoolBinding, MaintenanceTask, PhysicalSpool, PrintJob,
    PrintJobCreate, Printer, Spool, SpoolAllocation, StockMovement, utc_now,
)
from print_pilot.services.maintenance_service import MaintenanceService
from print_pilot.services.settings_service import load_workshop_settings


_AMS_BINDING_FIELDS = ("spool_id", "physical_spool_id", "unit_id", "tray_id")


class JobService:
    @staticmethod
    def calculate_job_cost(weight_grams, cost_per_kg, duration_hours=0.0, machine_hourly_rate=0.0):
        return round(weight_grams / 1000 * cost_per_kg + duration_hours * machine_hourly_rate, 2)

    @staticmethod
    def estimate_cost(session, printer_id, duration, allocations, machine_hourly_rate=None, electricity=True):
        printer = session.get(Printer, printer_id)
        if not printer:
            raise ValueError("Printer not found")
        settings = load_workshop_settings()
        rate = machine_hourly_rate if machine_hourly_rate is not None else (
            printer.machine_hourly_rate if printer.machine_hourly_rate is not None else settings.machine_hourly_rate)
        power = printer.power_watts if printer.power_watts is not None else settings.power_watts
        if not math.isfinite(rate) or rate < 0:
            raise ValueError("Invalid machine rate")
        usage = {}
        for a in allocations:
            spool_id = a.spool_id
            if spool_id is None:
                spool_id = JobService._resolve_allocation(session, printer_id, a).spool_id
            usage[spool_id] = usage.get(spool_id, 0) + a.grams_used
        filament = 0.0
        for spool_id, grams in usage.items():
            spool = session.get(Spool, spool_id)
            if not spool:
                raise ValueError(f"Spool with id {spool_id} not found")
            if spool.is_archived:
                raise ValueError(f"Spool with id {spool_id} is archived")
            filament += grams / 1000 * spool.cost_per_kg
        machine = duration * rate
        energy = duration * power / 1000 * settings.electricity_per_kwh if electricity else 0
        filament_cost = round(filament, 2)
        machine_cost = round(machine, 2)
        energy_cost = round(energy, 2)
        total_cost = round(filament_cost + machine_cost + energy_cost, 2)
        return {
            "cost_filament": filament_cost,
            "cost_machine": machine_cost,
            "cost_electricity": energy_cost,
            "cost_total": total_cost,
            "currency": settings.currency,
            "rates": {
                "machine_hourly_rate": rate,
                "power_watts": power,
                "electricity_per_kwh": settings.electricity_per_kwh if electricity else 0,
            },
        }

    @classmethod
    def log_job(
        cls,
        session: Session,
        job_in: PrintJobCreate,
        machine_hourly_rate: Optional[float] = None,
        electricity: bool = True,
        *,
        idempotency_key: Optional[str] = None,
        commit: bool = True,
        bambu_job_id: Optional[int] = None,
    ):
        if idempotency_key is not None and job_in.idempotency_key not in (None, idempotency_key):
            raise ValueError("Conflicting idempotency keys")
        key = job_in.idempotency_key if idempotency_key is None else idempotency_key
        if key is not None and (not key.strip() or len(key) > 250):
            raise ValueError("Invalid idempotency key")

        if not commit:
            cls._begin_ams_transaction(session)
            with session.begin_nested():
                return cls._record_job(session, job_in, machine_hourly_rate, electricity, key,
                                       bambu_job_id=bambu_job_id)
        try:
            job = cls._record_job(session, job_in, machine_hourly_rate, electricity, key,
                                  bambu_job_id=bambu_job_id)
            session.commit()
            session.refresh(job)
            return job
        except Exception:
            session.rollback()
            raise

    @staticmethod
    def _begin_ams_transaction(session: Session) -> None:
        connection = session.connection()
        # SQLite's default driver mode does not begin a transaction on SELECT or SAVEPOINT.
        # Open a real outer transaction so releasing the savepoint cannot commit the job.
        if not connection.connection.driver_connection.in_transaction:
            connection.exec_driver_sql("BEGIN IMMEDIATE")

    @staticmethod
    def _resolve_allocation(session: Session, printer_id: int, allocation: SpoolAllocation):
        unit_id, tray_id = allocation.unit_id, allocation.tray_id
        if (unit_id is None) != (tray_id is None):
            raise ValueError("Both AMS unit_id and tray_id must be provided")
        if unit_id is None and allocation.physical_spool_id is None:
            if allocation.spool_id is None:
                raise ValueError("A spool or an AMS slot must be provided")
            return allocation

        stmt = select(AmsSpoolBinding, PhysicalSpool).join(
            PhysicalSpool, PhysicalSpool.id == AmsSpoolBinding.physical_spool_id
        ).where(AmsSpoolBinding.printer_id == printer_id, AmsSpoolBinding.is_active.is_(True))
        if unit_id is not None:
            stmt = stmt.where(AmsSpoolBinding.unit_id == unit_id, AmsSpoolBinding.tray_id == tray_id)
        if allocation.physical_spool_id is not None:
            stmt = stmt.where(PhysicalSpool.id == allocation.physical_spool_id)
        row = session.exec(stmt).one_or_none()
        if row is None:
            raise ValueError("No matching active AMS binding for this printer and slot")
        binding, physical = row
        if allocation.spool_id not in (None, physical.spool_id):
            raise ValueError("AMS binding does not match the requested catalog spool")
        return allocation.model_copy(update={
            "spool_id": physical.spool_id,
            "physical_spool_id": physical.id,
            "unit_id": binding.unit_id,
            "tray_id": binding.tray_id,
        })

    @staticmethod
    def _validate_replay(job: PrintJob, fingerprint: str) -> PrintJob:
        rates = json.loads(job.cost_settings_json or "{}")
        if rates.get("request_fingerprint") != fingerprint:
            raise ValueError("Idempotency key already used for a different job request")
        return job

    @staticmethod
    def _binding_identity(allocation: SpoolAllocation) -> tuple:
        return tuple(getattr(allocation, field) for field in _AMS_BINDING_FIELDS)

    @staticmethod
    def _snapshot_bindings(run: AmsPrintRun) -> set[tuple]:
        try:
            snapshots = json.loads(run.snapshots_json)
        except json.JSONDecodeError:
            return set()
        bindings = set()
        if isinstance(snapshots, dict):
            for phase in ("start", "finish"):
                entries = snapshots.get(phase)
                if isinstance(entries, list):
                    for entry in entries:
                        if isinstance(entry, dict):
                            identity = tuple(entry.get(field) for field in _AMS_BINDING_FIELDS)
                            if all(type(value) is int for value in identity):
                                bindings.add(identity)
        return bindings

    @classmethod
    def _record_job(cls, session, job_in, machine_hourly_rate, electricity, key, *,
                    historical_run: AmsPrintRun | None = None, bambu_job_id: Optional[int] = None):
        rates_metadata = {}
        if key is not None:
            request = {
                "job": job_in.model_dump(mode="json", exclude={"idempotency_key"}),
                "machine_hourly_rate": machine_hourly_rate,
                "electricity": electricity,
            }
            fingerprint = sha256(json.dumps(request, sort_keys=True).encode("utf-8")).hexdigest()
            rates_metadata["request_fingerprint"] = fingerprint
            lookup = select(PrintJob).where(PrintJob.idempotency_key == key)
            previous = session.exec(lookup).one_or_none()
            if previous is not None:
                return cls._validate_replay(previous, fingerprint)

        allocations = job_in.spool_allocations or (
            [SpoolAllocation(spool_id=job_in.spool_id, grams_used=job_in.weight_used_grams)]
            if job_in.spool_id else []
        )
        if not allocations:
            raise ValueError("Either spool_id or spool_allocations must be provided")
        if not math.isclose(math.fsum(a.grams_used for a in allocations), job_in.weight_used_grams, abs_tol=0.01, rel_tol=0):
            raise ValueError("Spool allocations must match weight_used_grams")
        historical_bindings = set()
        if historical_run is not None:
            historical_bindings = cls._snapshot_bindings(historical_run).intersection(
                cls._binding_identity(a) for a in allocations
            )
        allocations = [
            a if cls._binding_identity(a) in historical_bindings
            else cls._resolve_allocation(session, job_in.printer_id, a)
            for a in allocations
        ]
        if job_in.spool_id and job_in.spool_id not in {a.spool_id for a in allocations}:
            raise ValueError("Primary spool must occur in allocations")
        costs = cls.estimate_cost(
            session, job_in.printer_id, job_in.print_duration_hours, allocations,
            machine_hourly_rate, electricity,
        )
        rates_metadata.update(costs.pop("rates"))
        job_values = job_in.model_dump(exclude={"spool_allocations", "cost_total", "spool_id", "idempotency_key"})
        job_values.update(
            **costs,
            spool_id=job_in.spool_id or allocations[0].spool_id,
            idempotency_key=key,
            cost_settings_json=json.dumps(rates_metadata),
            spool_allocations_json=json.dumps([a.model_dump(exclude_none=True) for a in allocations]),
        )
        hours_to_add = job_in.print_duration_hours
        if bambu_job_id is not None:
            # Claim the printer-detected job atomically so it can be accounted only once.
            claimed = session.execute(update(PrintJob).where(
                PrintJob.id == bambu_job_id,
                PrintJob.printer_id == job_in.printer_id,
                PrintJob.status == "bambu_pending",
            ).values(status="completed").returning(PrintJob.print_duration_hours))
            tracked_hours = claimed.scalar_one_or_none()
            if tracked_hours is None:
                raise ValueError("Задание недоступно для списания или уже учтено")
            if tracked_hours > 0:
                hours_to_add = 0
            job = session.get(PrintJob, bambu_job_id)
            job_values.pop("job_name")
            job.sqlmodel_update(job_values)
            session.add(job)
            session.flush()
        elif key is None:
            job = PrintJob(**job_values)
            session.add(job)
            session.flush()
        else:
            # Reserve the unique key before deducting material or adding runtime.
            result = session.execute(
                insert(PrintJob).values(**job_values).on_conflict_do_nothing(
                    index_elements=[PrintJob.idempotency_key],
                )
            )
            job = session.exec(lookup).one()
            if result.rowcount == 0:
                return cls._validate_replay(job, fingerprint)

        cls._deduct_materials(session, job, allocations, historical_bindings)
        result = session.execute(
            update(Printer).where(Printer.id == job.printer_id).values(
                total_print_hours=func.round(Printer.total_print_hours + hours_to_add, 2),
            ),
            execution_options={"synchronize_session": False},
        )
        if result.rowcount != 1:
            raise ValueError("Printer not found")
        printer = session.get(Printer, job.printer_id)
        session.refresh(printer, attribute_names=["total_print_hours"])
        try:
            for task in session.exec(select(MaintenanceTask).where(MaintenanceTask.printer_id == printer.id)):
                task.status = MaintenanceService.calculate_status(task, printer)
        finally:
            session.expire(printer, ["total_print_hours"])
        session.flush()
        return job

    @classmethod
    def _deduct_materials(cls, session: Session, job: PrintJob, allocations: list[SpoolAllocation],
                          historical_bindings: set[tuple]) -> None:
        grouped = {}
        for a in allocations:
            grouped.setdefault((a.spool_id, a.physical_spool_id), []).append(a)
        physical_catalogs = set()
        for (spool_id, physical_id), group in grouped.items():
            grams = math.fsum(a.grams_used for a in group)
            catalog_physical_spools = select(PhysicalSpool.id).where(PhysicalSpool.spool_id == spool_id)
            if physical_id is None:
                if session.exec(catalog_physical_spools.limit(1)).first() is not None:
                    raise ValueError(f"Catalog spool {spool_id} requires an exact AMS allocation")
                stock = Spool
                stock_id = spool_id
                conditions = (Spool.is_archived.is_(False), ~catalog_physical_spools.exists())
                stock_values = {"weight_remaining": func.round(Spool.weight_remaining - grams, 2)}
                changed_fields = ["weight_remaining"]
            else:
                stock = PhysicalSpool
                stock_id = physical_id
                catalog_available = select(Spool.id).where(
                    Spool.id == spool_id, Spool.is_archived.is_(False),
                ).exists()
                conditions = (PhysicalSpool.spool_id == spool_id, PhysicalSpool.is_archived.is_(False),
                              catalog_available)
                current_slots = {
                    (a.unit_id, a.tray_id) for a in group if cls._binding_identity(a) not in historical_bindings
                }
                if len(current_slots) > 1:
                    raise ValueError("AMS binding changed while resolving spool allocations")
                if current_slots:
                    unit_id, tray_id = current_slots.pop()
                    conditions += (select(AmsSpoolBinding.id).where(
                        AmsSpoolBinding.printer_id == job.printer_id,
                        AmsSpoolBinding.physical_spool_id == physical_id,
                        AmsSpoolBinding.unit_id == unit_id,
                        AmsSpoolBinding.tray_id == tray_id,
                        AmsSpoolBinding.is_active.is_(True),
                    ).exists(),)
                stock_values = {
                    "weight_remaining": PhysicalSpool.weight_remaining - grams,
                    "is_archived": PhysicalSpool.weight_remaining == grams,
                }
                changed_fields = ["weight_remaining", "is_archived"]
                physical_catalogs.add(spool_id)

            result = session.execute(
                update(stock).where(stock.id == stock_id, stock.weight_remaining >= grams, *conditions)
                .values(**stock_values),
                execution_options={"synchronize_session": False})
            if result.rowcount != 1:
                label = f"spool {stock_id}" if physical_id is None else f"physical spool {stock_id}"
                raise ValueError(f"Insufficient filament or unavailable stock on {label}")
            balance = session.exec(select(stock.weight_remaining).where(stock.id == stock_id)).one()
            session.add(StockMovement(
                spool_id=spool_id, physical_spool_id=physical_id, job_id=job.id, kind="print",
                delta_grams=-grams, balance_grams=balance, note=job.job_name,
            ))
            # The balance can still roll back to the caller's savepoint.
            session.expire(session.get(stock, stock_id), changed_fields)

        for spool_id in physical_catalogs:
            # Catalog stock is a projection of physical stock, not an additional withdrawal.
            count, balance = session.exec(
                select(func.count(), func.round(func.coalesce(func.sum(PhysicalSpool.weight_remaining), 0), 2))
                .where(PhysicalSpool.spool_id == spool_id, PhysicalSpool.is_archived.is_(False))
            ).one()
            catalog = session.get(Spool, spool_id)
            catalog.physical_count = count
            catalog.weight_remaining = balance

    create_job = log_job

    @classmethod
    def confirm_pending_ams_run(cls, session, run_key, allocations, *, status, commit=True):
        if status not in {"completed", "cancelled", "failed"}:
            raise ValueError("Invalid confirmed print status")
        allocations = [SpoolAllocation.model_validate(a) for a in allocations]
        if not allocations:
            raise ValueError("Actual spool allocations are required")

        try:
            cls._begin_ams_transaction(session)
            with session.begin_nested():
                run = session.exec(
                    select(AmsPrintRun).where(AmsPrintRun.run_key == run_key)
                    .execution_options(populate_existing=True)
                ).one_or_none()
                if run is None:
                    raise ValueError("AMS print run not found")
                if run.confirmed_at is not None and run.print_job_id is None:
                    raise ValueError("AMS print run already confirmed without a linked print job")
                if run.confirmed_at is None and run.status not in {"pending", "cancelled", "failed"}:
                    raise ValueError("AMS print run is not pending confirmation")
                duration = 0.0
                if run.finished_at is not None:
                    started = run.started_at.replace(tzinfo=timezone.utc)
                    finished = run.finished_at.replace(tzinfo=timezone.utc)
                    duration = max(0.0, (finished - started).total_seconds() / 3600)
                job = cls._record_job(
                    session,
                    PrintJobCreate(
                        printer_id=run.printer_id,
                        job_name=run.job_name,
                        print_duration_hours=duration,
                        weight_used_grams=math.fsum(a.grams_used for a in allocations),
                        spool_allocations=allocations,
                        status=status,
                        idempotency_key=run_key,
                    ),
                    machine_hourly_rate=None,
                    electricity=True,
                    key=run_key,
                    historical_run=run,
                )
                if run.confirmed_at is None:
                    run.print_job_id = job.id
                    run.confirmed_at = utc_now()
                    run.status = status
                    run.allocations_json = json.dumps([
                        {**a, "source": "manual"} for a in json.loads(job.spool_allocations_json)
                    ])
            if commit:
                session.commit()
                session.refresh(job)
            return job
        except Exception:
            if commit:
                session.rollback()
            raise

    @classmethod
    def confirm_ams_run_without_usage(cls, session: Session, run_key: str, *, status: str,
                                      commit: bool = True) -> AmsPrintRun:
        if status not in {"completed", "cancelled", "failed"}:
            raise ValueError("Invalid confirmed print status")

        try:
            cls._begin_ams_transaction(session)
            with session.begin_nested():
                run = session.exec(
                    select(AmsPrintRun).where(AmsPrintRun.run_key == run_key)
                    .execution_options(populate_existing=True)
                ).one_or_none()
                if run is None:
                    raise ValueError("AMS print run not found")
                if run.confirmed_at is not None:
                    if run.status != status or run.print_job_id is not None or run.allocations_json != "[]":
                        raise ValueError("AMS print run already confirmed with different consumption or status")
                else:
                    if run.status not in {"pending", "cancelled", "failed"} or run.print_job_id is not None:
                        raise ValueError("AMS print run is not pending confirmation")
                    run.confirmed_at = utc_now()
                    run.status = status
                    run.allocations_json = "[]"
            if commit:
                session.commit()
                session.refresh(run)
            return run
        except Exception:
            if commit:
                session.rollback()
            raise

    @staticmethod
    def list_jobs(session, printer_id=None, spool_id=None, limit=100, offset=0):
        stmt = select(PrintJob).order_by(PrintJob.timestamp.desc(), PrintJob.id.desc())
        if printer_id:
            stmt = stmt.where(PrintJob.printer_id == printer_id)
        if spool_id:
            job_ids = select(StockMovement.job_id).where(StockMovement.spool_id == spool_id)
            stmt = stmt.where(or_(PrintJob.spool_id == spool_id, PrintJob.id.in_(job_ids)))
        return list(session.exec(stmt.offset(offset).limit(limit)).all())

    @staticmethod
    def get_job(session, job_id):
        return session.get(PrintJob, job_id)

    @staticmethod
    def get_workshop_metrics(session):
        def scalar(expr):
            return session.exec(expr).one() or 0
        printers = {p.id: p for p in session.exec(select(Printer)).all()}
        statuses = [MaintenanceService.calculate_status(t, printers[t.printer_id])
                    for t in session.exec(select(MaintenanceTask)).all() if t.printer_id in printers]
        currency = load_workshop_settings().currency
        costs_by_currency = {code: round(total, 2) for code, total in session.exec(
            select(PrintJob.currency, func.sum(PrintJob.cost_total)).group_by(PrintJob.currency)).all()}
        return {
            "currency": currency, "costs_by_currency": costs_by_currency,
            "total_printers": len(printers),
            "total_spools": scalar(select(func.count()).select_from(Spool).where(Spool.is_archived.is_(False))),
            "total_jobs": scalar(select(func.count()).select_from(PrintJob)),
            "total_filament_remaining_grams": round(scalar(select(func.sum(Spool.weight_remaining)).where(Spool.is_archived.is_(False))), 2),
            "total_filament_used_grams": round(scalar(select(func.sum(PrintJob.weight_used_grams))), 2),
            "total_fleet_hours": round(sum(p.total_print_hours for p in printers.values()), 2),
            "total_job_cost": costs_by_currency.get(currency, 0),
            "maintenance_overdue": statuses.count("OVERDUE"), "maintenance_soon": statuses.count("SOON")}
