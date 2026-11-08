"""Print Automation & Slicer Integration for PrintPilot Studio.

Handles:
- Correlating incoming printer jobs with preflight slicer estimates (Bambu Studio / OrcaSlicer)
- Mapping AMS slots (A1-A4) to physical warehouse spools
- Concurrency-safe, idempotent spool deduction
- Pending confirmation for cancelled or failed prints
"""

from uuid import uuid4
from typing import Any, Dict, List, Optional, Tuple
from sqlalchemy import func
from sqlmodel import Session, select

from print_pilot.core.models import (
    AmsPrintRun, PrintJob, PrintJobCreate, Printer, Spool, SpoolAllocation,
    StockMovement, utc_now,
)
from print_pilot.services.bambu_service import get_bambu_service
from print_pilot.services.job_service import JobService


class PrintAutomationService:
    @staticmethod
    def match_ams_slot_to_spool(
        session: Session,
        slot_label: str,
        material: str,
        color_hex: str,
    ) -> Optional[Spool]:
        """Finds the best matching warehouse spool for an AMS tray slot."""
        clean_slot = slot_label.strip().upper()
        clean_mat = material.strip().upper()
        clean_color = color_hex.strip().lower()

        active_spools = session.exec(select(Spool).where(Spool.is_archived == False)).all()

        # 1. Exact match by location tag (e.g. "AMS Slot 1", "Slot A1", "A1")
        for s in active_spools:
            if s.location:
                loc = s.location.strip().upper()
                if clean_slot in loc or loc.endswith(clean_slot):
                    return s

        # 2. Match by exact Material + exact Color HEX
        for s in active_spools:
            if s.material.upper() == clean_mat and s.color_hex.lower() == clean_color:
                return s

        # 3. Match by Material + Color prefix (e.g. #00AE42 vs #00AE42FF)
        for s in active_spools:
            if s.material.upper() == clean_mat and (s.color_hex.lower()[:7] == clean_color[:7]):
                return s

        # 4. Fallback to same material with highest remaining weight
        candidates = [s for s in active_spools if s.material.upper() == clean_mat]
        if candidates:
            candidates.sort(key=lambda s: s.weight_remaining or 0, reverse=True)
            return candidates[0]

        return None

    @staticmethod
    def auto_map_ams_filaments(
        session: Session,
        printer_id: int,
        filaments: List[Dict[str, Any]],
    ) -> List[Dict[str, Any]]:
        """Maps slicer filament slots to live AMS trays and warehouse spools."""
        bs = get_bambu_service()
        live_trays = bs.get_ams_trays(printer_id)
        tray_map = {t.get("slot_label", f"A{i+1}"): t for i, t in enumerate(live_trays)}

        mapped = []
        for f in filaments:
            idx = f.get("slot_index", 0)
            slot_label = f"A{idx + 1}"
            ams_tray = tray_map.get(slot_label, {})

            mat = ams_tray.get("material") or f.get("material_type", "PLA")
            color = ams_tray.get("color_hex") or f.get("color_hex", "#3b82f6")

            spool = PrintAutomationService.match_ams_slot_to_spool(
                session=session,
                slot_label=slot_label,
                material=mat,
                color_hex=color,
            )

            mapped.append({
                "slot_index": idx,
                "slot_label": slot_label,
                "material": mat,
                "color_hex": color,
                "used_grams": f.get("used_grams", 0.0),
                "matched_spool_id": spool.id if spool else None,
                "matched_spool_brand": spool.brand if spool else None,
                "matched_spool_color": spool.color_name if spool else None,
                "matched_spool_remaining": spool.weight_remaining if spool else None,
                "is_active_in_ams": ams_tray.get("is_active", False),
            })

        return mapped

    @staticmethod
    def record_completed_print_job(
        session: Session,
        printer_id: int,
        model_name: str,
        total_grams: float,
        duration_hours: float,
        status: str = "success",  # 'success', 'failed', 'cancelled'
        progress_percent: float = 100.0,
        slicer_name: Optional[str] = "Bambu Studio",
        spool_allocations: Optional[List[Dict[str, Any]]] = None,
        idempotency_key: Optional[str] = None,
    ) -> Tuple[Optional[PrintJob], List[StockMovement]]:
        """Record measured consumption, or queue a failed/cancelled run for confirmation."""
        if status not in {"success", "failed", "cancelled"}:
            raise ValueError("Invalid print status")
        key = idempotency_key if idempotency_key is not None else uuid4().hex
        if not key.strip() or len(key) > 250:
            raise ValueError("Invalid idempotency key")
        try:
            JobService._begin_ams_transaction(session)
            previous = session.exec(select(PrintJob).where(PrintJob.idempotency_key == key)).one_or_none()
            historical_prefix = f"idempotency_key:{key} | progress:"
            historical_job = session.exec(
                select(PrintJob).where(
                    PrintJob.idempotency_key.is_(None),
                    func.substr(PrintJob.notes, 1, len(historical_prefix)) == historical_prefix,
                ).order_by(PrintJob.id)
            ).first()
            if historical_job is not None:
                session.commit()
                return historical_job, []

            run = session.exec(select(AmsPrintRun).where(AmsPrintRun.run_key == key)).one_or_none()
            if status in {"failed", "cancelled"}:
                reason = f"{status}: actual filament usage requires confirmation"
                if previous is not None:
                    raise ValueError("Idempotency key already used for a completed job")
                if run is None:
                    if session.get(Printer, printer_id) is None:
                        raise ValueError("Printer not found")
                    now = utc_now()
                    session.add(AmsPrintRun(
                        run_key=key, printer_id=printer_id, job_name=model_name,
                        started_at=now, finished_at=now, status="pending", pending_reason=reason,
                    ))
                elif (run.printer_id, run.job_name, run.pending_reason) != (printer_id, model_name, reason):
                    raise ValueError("Idempotency key already used for a different print run")
                session.commit()
                return None, []
            if run is not None:
                raise ValueError("AMS print run requires explicit confirmation")

            allocations = [
                SpoolAllocation.model_validate({**a, "grams_used": a.get("grams_used", a.get("grams"))})
                for a in spool_allocations or []
            ]
            job = JobService.log_job(
                session,
                PrintJobCreate(
                    printer_id=printer_id, job_name=model_name, weight_used_grams=total_grams,
                    print_duration_hours=duration_hours, slicer_name=slicer_name,
                    spool_allocations=allocations,
                ),
                idempotency_key=key,
                commit=False,
            )
            movements = [] if previous is not None else list(session.exec(
                select(StockMovement).where(StockMovement.job_id == job.id).order_by(StockMovement.id)
            ).all())
            session.commit()
            return job, movements
        except Exception:
            session.rollback()
            raise
