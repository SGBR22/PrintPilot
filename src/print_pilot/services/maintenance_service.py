from datetime import datetime, timezone
from typing import List, Optional
from sqlmodel import Session, select
from print_pilot.core.models import MaintenanceTask, MaintenanceTaskCreate, MaintenanceTaskUpdate, Printer, MaintenanceEvent


class MaintenanceService:
    @staticmethod
    def calculate_status(
        task: MaintenanceTask,
        printer: Printer,
        current_time: Optional[datetime] = None,
    ) -> str:
        now = current_time or datetime.now(timezone.utc)
        ratios = []

        # Hours check
        if task.interval_hours and task.interval_hours > 0:
            hours_elapsed = max(0.0, printer.total_print_hours - task.last_performed_hours)
            ratios.append(hours_elapsed / task.interval_hours)

        # Days check
        if task.interval_days and task.interval_days > 0:
            last_date = task.last_performed_date
            if last_date.tzinfo is None:
                last_date = last_date.replace(tzinfo=timezone.utc)
            if now.tzinfo is None:
                now = now.replace(tzinfo=timezone.utc)
            days_elapsed = max(0.0, (now - last_date).total_seconds() / 86400.0)
            ratios.append(days_elapsed / task.interval_days)

        if not ratios:
            return "OK"

        max_ratio = max(ratios)
        if max_ratio >= 1.0:
            return "OVERDUE"
        elif max_ratio >= 0.8:
            return "SOON"
        return "OK"

    @classmethod
    def refresh_task_status(
        cls,
        session: Session,
        task: MaintenanceTask,
        printer: Optional[Printer] = None,
        current_time: Optional[datetime] = None,
    ) -> MaintenanceTask:
        if not printer:
            printer = session.get(Printer, task.printer_id)
            if not printer:
                return task

        new_status = cls.calculate_status(task, printer, current_time)
        if task.status != new_status:
            task.status = new_status
            session.add(task)
            session.commit()
            session.refresh(task)
        return task

    @classmethod
    def list_printer_tasks(
        cls,
        session: Session,
        printer_id: Optional[int] = None,
        refresh_statuses: bool = True,
    ) -> List[MaintenanceTask]:
        stmt = select(MaintenanceTask)
        if printer_id:
            stmt = stmt.where(MaintenanceTask.printer_id == printer_id)
        tasks = list(session.exec(stmt).all())

        if refresh_statuses and tasks:
            printer_cache = {}
            needs_commit = False
            for task in tasks:
                if task.printer_id not in printer_cache:
                    printer_cache[task.printer_id] = session.get(Printer, task.printer_id)
                p = printer_cache[task.printer_id]
                if p:
                    new_status = cls.calculate_status(task, p)
                    if task.status != new_status:
                        task.status = new_status
                        session.add(task)
                        needs_commit = True
            if needs_commit:
                session.commit()
                for task in tasks:
                    session.refresh(task)
        return tasks

    @staticmethod
    def create_task(session: Session, data: MaintenanceTaskCreate) -> MaintenanceTask:
        printer = session.get(Printer, data.printer_id)
        if not printer:
            raise ValueError(f"Printer with id {data.printer_id} not found")

        performed_date = data.last_performed_date or datetime.now(timezone.utc)
        performed_hours = (
            data.last_performed_hours
            if data.last_performed_hours is not None
            else printer.total_print_hours
        )

        task = MaintenanceTask(
            printer_id=data.printer_id,
            task_type=data.task_type,
            interval_hours=data.interval_hours,
            interval_days=data.interval_days,
            last_performed_hours=performed_hours,
            last_performed_date=performed_date,
        )
        task.status = MaintenanceService.calculate_status(task, printer)
        session.add(task)
        session.commit()
        session.refresh(task)
        return task

    @classmethod
    def complete_task(
        cls,
        session: Session,
        task_id: int,
        performed_hours: Optional[float] = None,
        performed_date: Optional[datetime] = None,
    ) -> MaintenanceTask:
        task = session.get(MaintenanceTask, task_id)
        if not task:
            raise ValueError(f"Maintenance task with id {task_id} not found")

        printer = session.get(Printer, task.printer_id)
        if not printer:
            raise ValueError(f"Printer with id {task.printer_id} not found")

        if performed_hours is not None and (not __import__("math").isfinite(performed_hours) or performed_hours < 0 or performed_hours > printer.total_print_hours):
            raise ValueError("Performed hours must be between zero and current printer hours")
        task.last_performed_hours = (
            performed_hours if performed_hours is not None else printer.total_print_hours
        )
        task.last_performed_date = performed_date or datetime.now(timezone.utc)
        task.status = cls.calculate_status(task, printer)
        session.add(task)
        session.add(MaintenanceEvent(task_id=task.id, printer_id=printer.id, printer_name=printer.name, task_type=task.task_type, performed_hours=task.last_performed_hours, performed_at=task.last_performed_date))
        session.commit()
        session.refresh(task)
        return task

    @classmethod
    def update_task(
        cls,
        session: Session,
        task_id: int,
        task_in: MaintenanceTaskUpdate,
    ) -> Optional[MaintenanceTask]:
        task = session.get(MaintenanceTask, task_id)
        if not task:
            return None

        data = task_in.model_dump(exclude_unset=True)
        MaintenanceTaskCreate.model_validate({**task.model_dump(), **data})
        for k, v in data.items():
            setattr(task, k, v)

        printer = session.get(Printer, task.printer_id)
        if printer:
            task.status = cls.calculate_status(task, printer)

        session.add(task)
        session.commit()
        session.refresh(task)
        return task

    @staticmethod
    def delete_task(session: Session, task_id: int) -> bool:
        task = session.get(MaintenanceTask, task_id)
        if not task:
            return False
        session.delete(task)
        session.commit()
        return True

