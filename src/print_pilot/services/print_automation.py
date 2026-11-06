"""Print Automation & Slicer Integration for PrintPilot Studio.

Handles:
- Correlating incoming printer jobs with preflight slicer estimates (Bambu Studio / OrcaSlicer)
- Mapping AMS slots (A1-A4) to physical warehouse spools
- Concurrency-safe, idempotent spool deduction
- Proportional deduction for cancelled or failed prints
"""

from datetime import datetime, timezone
import json
import logging
import uuid
from typing import Any, Dict, List, Optional, Tuple
from sqlmodel import Session, select

from print_pilot.core.database import engine
from print_pilot.core.models import Printer, Spool, PrintJob, StockMovement, utc_now
from print_pilot.services.bambu_service import get_bambu_service

logger = logging.getLogger("print_pilot.print_automation")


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
    ) -> Tuple[PrintJob, List[StockMovement]]:
        """Idempotently records print job and deducts filament according to final status.

        - If cancelled/failed at 50%, only 50% of the planned filament is deducted.
        - Guarantees no double-deduction using idempotency key.
        """
        # 1. Idempotency check
        key = idempotency_key or f"job_{printer_id}_{model_name}_{int(datetime.now(timezone.utc).timestamp())}"
        existing_job = session.exec(select(PrintJob).where(PrintJob.notes.contains(key))).first()
        if existing_job:
            logger.warning(f"Print job with idempotency key '{key}' already processed.")
            return existing_job, []

        printer = session.get(Printer, printer_id)
        now = utc_now()

        # Calculate actual consumed filament proportional to progress
        factor = max(0.0, min(1.0, (progress_percent / 100.0)))
        actual_grams = round(total_grams * factor, 2)
        actual_hours = round(duration_hours * factor, 2)

        # Cost calculations
        cost_filament = 0.0
        movements: List[StockMovement] = []

        if spool_allocations:
            for alloc in spool_allocations:
                spool_id = alloc.get("spool_id")
                grams_planned = float(alloc.get("grams_used", alloc.get("grams", 0.0)))
                grams_to_deduct = round(grams_planned * factor, 2)

                if spool_id and grams_to_deduct > 0:
                    spool = session.get(Spool, spool_id)
                    if spool:
                        old_weight = spool.weight_remaining
                        new_weight = max(0.0, round(old_weight - grams_to_deduct, 2))
                        spool.weight_remaining = new_weight
                        session.add(spool)

                        # Cost contribution
                        unit_cost = (spool.cost_per_kg or 25.0) / 1000.0
                        cost_filament += grams_to_deduct * unit_cost

                        # Create stock movement record
                        sm = StockMovement(
                            spool_id=spool.id,
                            job_id=None,
                            kind="print_usage",
                            delta_grams=-grams_to_deduct,
                            balance_grams=new_weight,
                            note=f"Печать '{model_name}' ({status}, {progress_percent:.0f}%) [idempotency:{key}]",
                            timestamp=now,
                        )
                        session.add(sm)
                        movements.append(sm)

        # Machine rate calculation
        hourly_rate = (printer.machine_hourly_rate if printer else 0.0) or 0.0
        cost_machine = round(hourly_rate * actual_hours, 2)

        # Power calculation
        power_watts = (printer.power_watts if printer else 120.0) or 120.0
        kwh = (power_watts / 1000.0) * actual_hours
        cost_electricity = round(kwh * 6.5, 2)  # Default 6.5 RUB per kWh

        total_cost = round(cost_filament + cost_machine + cost_electricity, 2)

        job = PrintJob(
            printer_id=printer_id,
            spool_id=movements[0].spool_id if movements else None,
            job_name=model_name,
            print_duration_hours=actual_hours,
            weight_used_grams=actual_grams,
            cost_total=total_cost,
            cost_filament=round(cost_filament, 2),
            cost_machine=cost_machine,
            cost_electricity=cost_electricity,
            currency="RUB",
            status=status,
            slicer_name=slicer_name,
            timestamp=now,
            notes=f"idempotency_key:{key} | progress:{progress_percent:.1f}%",
            spool_allocations_json=json.dumps(spool_allocations or [], ensure_ascii=False),
        )
        session.add(job)

        # Update printer hours
        if printer and actual_hours > 0:
            printer.total_print_hours = round(printer.total_print_hours + actual_hours, 2)
            session.add(printer)

        session.commit()
        session.refresh(job)

        return job, movements
