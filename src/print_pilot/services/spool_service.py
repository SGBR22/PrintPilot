import math
from typing import List, Optional, Dict, Any
from sqlalchemy import update, func
from sqlmodel import Session, select
from print_pilot.core.models import (
    AmsSpoolBinding,
    PhysicalSpool,
    Spool,
    SpoolCreate,
    SpoolUpdate,
    StockMovement,
)


class SpoolWeightConflict(ValueError):
    pass


class SpoolService:
    @staticmethod
    def create_spool(session: Session, data: SpoolCreate) -> Spool:
        spool = Spool.model_validate(data)
        session.add(spool)
        session.flush()
        session.add(StockMovement(spool_id=spool.id, kind="initial", delta_grams=spool.weight_remaining, balance_grams=spool.weight_remaining, note="Регистрация катушки"))
        session.commit()
        session.refresh(spool)
        return spool

    @staticmethod
    def get_spool(session: Session, spool_id: int) -> Optional[Spool]:
        return session.get(Spool, spool_id)

    @staticmethod
    def list_spools(
        session: Session,
        material: Optional[str] = None,
        brand: Optional[str] = None,
        in_stock_only: bool = False,
        include_archived: bool = False,
    ) -> List[Spool]:
        stmt = select(Spool)
        if not include_archived:
            stmt = stmt.where(Spool.is_archived.is_(False))
        if material:
            stmt = stmt.where(Spool.material.ilike(f"%{material}%"))
        if brand:
            stmt = stmt.where(Spool.brand.ilike(f"%{brand}%"))
        if in_stock_only:
            stmt = stmt.where(Spool.weight_remaining > 0)
        return list(session.exec(stmt).all())

    @staticmethod
    def update_spool(session: Session, spool_id: int, data: SpoolUpdate) -> Optional[Spool]:
        update_data = data.model_dump(exclude_unset=True)
        changes_weight = "weight_remaining" in update_data
        try:
            if changes_weight:
                # Serialize the legacy check and write with AMS conversion.
                result = session.execute(
                    update(Spool).where(Spool.id == spool_id).values(id=Spool.id)
                    .execution_options(synchronize_session=False)
                )
                if result.rowcount != 1:
                    session.rollback()
                    return None
            spool = session.get(Spool, spool_id, populate_existing=changes_weight)
            if not spool:
                return None
            if changes_weight and session.exec(
                select(PhysicalSpool.id).where(PhysicalSpool.spool_id == spool_id).limit(1)
            ).first() is not None:
                raise SpoolWeightConflict("Adjust the remaining weight on an individual physical spool")
            SpoolCreate.model_validate({**spool.model_dump(), **update_data})
            old_weight = spool.weight_remaining
            for key, value in update_data.items():
                setattr(spool, key, value)
            if old_weight != spool.weight_remaining:
                session.add(StockMovement(spool_id=spool.id, kind="weigh", delta_grams=round(spool.weight_remaining-old_weight, 2), balance_grams=spool.weight_remaining, note="Коррекция остатка"))
            session.add(spool)
            session.commit()
            session.refresh(spool)
        except Exception:
            session.rollback()
            raise
        return spool

    @staticmethod
    def delete_spool(session: Session, spool_id: int) -> bool:
        spool = session.get(Spool, spool_id)
        if not spool:
            return False

        spool.is_archived = True
        session.add(spool)
        session.commit()
        return True

    @staticmethod
    def restore_spool(session: Session, spool_id: int) -> Optional[Spool]:
        spool = session.get(Spool, spool_id)
        if not spool:
            return None
        spool.is_archived = False
        session.add(spool)
        session.commit()
        session.refresh(spool)
        return spool

    @staticmethod
    def check_remaining(session: Session, spool_id: int, required_grams: float) -> Dict[str, Any]:
        spool = session.get(Spool, spool_id)
        if not spool:
            raise ValueError(f"Spool with id {spool_id} not found")
        if spool.is_archived:
            raise ValueError(f"Spool with id {spool_id} is archived")

        remaining = spool.weight_remaining
        is_sufficient = remaining >= required_grams
        shortfall = max(0.0, required_grams - remaining)
        pct_remaining = (remaining / spool.weight_netto * 100.0) if spool.weight_netto > 0 else 0.0

        return {
            "spool_id": spool.id,
            "brand": spool.brand,
            "material": spool.material,
            "color_name": spool.color_name,
            "weight_remaining": round(remaining, 2),
            "required_grams": round(required_grams, 2),
            "is_sufficient": is_sufficient,
            "shortfall_grams": round(shortfall, 2),
            "percentage_remaining": round(pct_remaining, 1),
        }

    @staticmethod
    def deduct_filament(session: Session, spool_id: int, grams: float) -> Spool:
        if not math.isfinite(grams) or grams <= 0:
            raise ValueError("Deduction weight must be positive and finite")

        spool = session.get(Spool, spool_id)
        if not spool:
            raise ValueError(f"Spool with id {spool_id} not found")
        if spool.is_archived:
            raise ValueError(f"Spool with id {spool_id} is archived")

        if session.exec(select(PhysicalSpool.id).where(PhysicalSpool.spool_id == spool_id)).first() is not None:
            raise ValueError("Deduct from an individual physical spool, not its catalog aggregate")

        result = session.execute(
            update(Spool)
            .where(
                Spool.id == spool_id,
                Spool.is_archived.is_(False),
                Spool.weight_remaining >= grams,
            )
            .values(weight_remaining=func.round(Spool.weight_remaining - grams, 2)),
            execution_options={"synchronize_session": False},
        )
        if result.rowcount != 1:
            raise ValueError("Insufficient filament")

        session.expire(spool)
        session.refresh(spool)
        session.add(
            StockMovement(
                spool_id=spool.id,
                kind="adjustment",
                delta_grams=-grams,
                balance_grams=spool.weight_remaining,
            )
        )
        session.commit()
        session.refresh(spool)
        return spool

    @staticmethod
    def list_physical_spools(
        session: Session,
        *,
        spool_id: Optional[int] = None,
        include_archived: bool = False,
    ) -> list[dict[str, Any]]:
        statement = select(PhysicalSpool, Spool).join(Spool, Spool.id == PhysicalSpool.spool_id)
        if spool_id is not None:
            statement = statement.where(PhysicalSpool.spool_id == spool_id)
        if not include_archived:
            statement = statement.where(PhysicalSpool.is_archived.is_(False), Spool.is_archived.is_(False))
        rows = session.exec(statement.order_by(PhysicalSpool.created_at, PhysicalSpool.id)).all()
        bindings = session.exec(
            select(AmsSpoolBinding).where(AmsSpoolBinding.is_active.is_(True))
        ).all()
        by_physical = {binding.physical_spool_id: binding for binding in bindings}
        result = []
        for physical, catalog in rows:
            binding = by_physical.get(physical.id)
            result.append({
                "id": physical.id,
                "spool_id": physical.spool_id,
                "tag_uid": physical.tag_uid,
                "weight_netto": physical.weight_netto,
                "weight_remaining": physical.weight_remaining,
                "is_archived": physical.is_archived,
                "created_at": physical.created_at,
                "series": catalog.series,
                "brand": catalog.brand,
                "material": catalog.material,
                "color_name": catalog.color_name,
                "color_hex": catalog.color_hex,
                "diameter": catalog.diameter,
                "ams_binding": ({
                    "printer_id": binding.printer_id,
                    "unit_id": binding.unit_id,
                    "tray_id": binding.tray_id,
                } if binding else None),
            })
        return result

    @staticmethod
    def adjust_physical_weight(session: Session, physical_spool_id: int, remaining_grams: float) -> PhysicalSpool:
        if isinstance(remaining_grams, bool) or not math.isfinite(float(remaining_grams)) or remaining_grams < 0:
            raise ValueError("Remaining weight must be finite and nonnegative")
        try:
            # Serialize corrections with AMS reconciliation and job deductions.
            physical = session.get(PhysicalSpool, physical_spool_id)
            if physical is None:
                raise ValueError("Physical spool not found")
            session.execute(
                update(PhysicalSpool).where(PhysicalSpool.id == physical_spool_id)
                .values(id=PhysicalSpool.id),
                execution_options={"synchronize_session": False},
            )
            session.refresh(physical)
            if session.exec(select(AmsSpoolBinding.id).where(
                AmsSpoolBinding.physical_spool_id == physical_spool_id,
                AmsSpoolBinding.is_active.is_(True),
            )).first() is not None:
                raise ValueError("Remove the spool from AMS before weighing or correcting it")
            if remaining_grams > physical.weight_netto:
                raise ValueError("Remaining weight exceeds nominal spool capacity")
            catalog = session.get(Spool, physical.spool_id)
            if catalog is None:
                raise ValueError("Catalog spool not found")
            previous = physical.weight_remaining
            value = round(float(remaining_grams), 2)
            physical.weight_remaining = value
            physical.is_archived = value == 0
            session.add(physical)
            session.flush()
            total = session.exec(select(func.coalesce(func.sum(PhysicalSpool.weight_remaining), 0)).where(
                PhysicalSpool.spool_id == catalog.id
            )).one()
            active_count = session.exec(select(func.count()).select_from(PhysicalSpool).where(
                PhysicalSpool.spool_id == catalog.id,
                PhysicalSpool.is_archived.is_(False),
            )).one()
            catalog.weight_remaining = round(float(total or 0), 2)
            catalog.physical_count = int(active_count or 0)
            session.add(catalog)
            delta = round(value - previous, 2)
            if delta:
                session.add(StockMovement(
                    spool_id=catalog.id,
                    physical_spool_id=physical.id,
                    kind="weigh",
                    delta_grams=delta,
                    balance_grams=value,
                    note="Коррекция остатка физической катушки",
                ))
            session.commit()
            session.refresh(physical)
            return physical
        except Exception:
            session.rollback()
            raise
