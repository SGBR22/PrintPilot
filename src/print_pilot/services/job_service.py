from typing import Optional
import json
import math
from sqlalchemy import update, func, or_
from sqlmodel import Session, select
from print_pilot.core.models import PrintJob, PrintJobCreate, Printer, Spool, MaintenanceTask, StockMovement, SpoolAllocation
from print_pilot.services.maintenance_service import MaintenanceService
from print_pilot.services.settings_service import load_workshop_settings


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
            usage[a.spool_id] = usage.get(a.spool_id, 0) + a.grams_used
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
        bambu_job_id: Optional[int] = None,
    ):
        allocations = job_in.spool_allocations or ([SpoolAllocation(spool_id=job_in.spool_id, grams_used=job_in.weight_used_grams)] if job_in.spool_id else [])
        if not allocations:
            raise ValueError("Either spool_id or spool_allocations must be provided")
        if not math.isclose(math.fsum(a.grams_used for a in allocations), job_in.weight_used_grams, abs_tol=0.01, rel_tol=0):
            raise ValueError("Spool allocations must match weight_used_grams")
        if job_in.spool_id and job_in.spool_id not in {a.spool_id for a in allocations}:
            raise ValueError("Primary spool must occur in allocations")
        costs = cls.estimate_cost(session, job_in.printer_id, job_in.print_duration_hours, allocations,
                                  machine_hourly_rate, electricity)
        usage = {}
        for a in allocations:
            usage[a.spool_id] = usage.get(a.spool_id, 0) + a.grams_used
        try:
            hours_to_add = job_in.print_duration_hours
            if bambu_job_id is not None:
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
            # Conditional updates prevent concurrent jobs from overspending stock.
            for spool_id, grams in sorted(usage.items()):
                result = session.execute(update(Spool).where(Spool.id == spool_id,
                    Spool.is_archived.is_(False), Spool.weight_remaining >= grams).values(
                    weight_remaining=func.round(Spool.weight_remaining - grams, 2)),
                    execution_options={"synchronize_session": False})
                if result.rowcount != 1:
                    raise ValueError(f"Insufficient filament on spool {spool_id}")
            result = session.execute(update(Printer).where(Printer.id == job_in.printer_id).values(
                total_print_hours=func.round(Printer.total_print_hours + hours_to_add, 4)),
                execution_options={"synchronize_session": False})
            if result.rowcount != 1:
                raise ValueError("Printer not found")
            primary_spool_id = job_in.spool_id or allocations[0].spool_id
            values = dict(**job_in.model_dump(exclude={"spool_allocations", "cost_total", "spool_id"}),
                spool_id=primary_spool_id, **{k: v for k, v in costs.items() if k != "rates"},
                cost_settings_json=json.dumps(costs["rates"]),
                spool_allocations_json=json.dumps([a.model_dump() for a in allocations]))
            if bambu_job_id is None:
                job = PrintJob(**values)
            else:
                job = session.get(PrintJob, bambu_job_id)
                values.pop("job_name")
                job.sqlmodel_update(values)
            session.add(job)
            session.flush()
            session.expire_all()
            for spool_id, grams in usage.items():
                spool = session.get(Spool, spool_id)
                session.add(StockMovement(spool_id=spool_id, job_id=job.id, kind="print",
                    delta_grams=-grams, balance_grams=spool.weight_remaining, note=job.job_name))
            printer = session.get(Printer, job_in.printer_id)
            for task in session.exec(select(MaintenanceTask).where(MaintenanceTask.printer_id == printer.id)).all():
                task.status = MaintenanceService.calculate_status(task, printer)
                session.add(task)
            session.commit()
            session.refresh(job)
            return job
        except Exception:
            session.rollback()
            raise

    create_job = log_job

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
