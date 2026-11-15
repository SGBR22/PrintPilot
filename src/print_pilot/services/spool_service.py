import math
from typing import List, Optional, Dict, Any
from sqlalchemy import update, func
from sqlmodel import Session, select
from print_pilot.core.models import PhysicalSpool, Spool, SpoolCreate, SpoolUpdate, StockMovement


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
        spool = session.get(Spool, spool_id)
        if not spool:
            return None
        update_data = data.model_dump(exclude_unset=True)
        SpoolCreate.model_validate({**spool.model_dump(), **update_data})
        weights = {key: update_data[key] for key in ('weight_netto', 'weight_remaining') if key in update_data}
        if weights:
            physical = session.exec(select(PhysicalSpool).where(PhysicalSpool.spool_id == spool_id)).all()
            if len(physical) > 1:
                raise ValueError('Вес нескольких физических катушек нужно менять по отдельности')
            if physical:
                for key, value in weights.items():
                    setattr(physical[0], key, value)
                session.add(physical[0])
        old_weight = spool.weight_remaining
        for key, value in update_data.items():
            setattr(spool, key, value)
        if old_weight != spool.weight_remaining:
            session.add(StockMovement(spool_id=spool.id, kind="weigh", delta_grams=round(spool.weight_remaining-old_weight, 2), balance_grams=spool.weight_remaining, note="Коррекция остатка"))
        session.add(spool)
        session.commit()
        session.refresh(spool)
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
