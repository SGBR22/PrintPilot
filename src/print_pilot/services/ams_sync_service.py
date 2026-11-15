"""Persistent AMS inventory operations with absolute remaining weights in grams.

Raw Bambu ``remain`` is a percentage. Callers must convert it to grams using a
known physical spool capacity before using this service; raw MQTT data is not
silently interpreted as stock weight.
"""

import json
import math
import re
from typing import Any

from sqlalchemy import update
from sqlmodel import Session, select

from print_pilot.core.models import (
    AmsPendingSpool,
    AmsSpoolBinding,
    PhysicalSpool,
    Printer,
    Spool,
    SpoolCreate,
    StockMovement,
)


def _integer(value: Any, name: str, minimum: int = 0) -> int:
    if isinstance(value, bool) or not str(value).isdigit() or int(value) < minimum:
        raise ValueError(f"{name} must be an integer >= {minimum}")
    return int(value)


def _weight(value: Any, name: str, *, positive: bool = False) -> float:
    if isinstance(value, bool):
        raise ValueError(f"{name} must be a finite weight in grams")
    try:
        result = float(value)
    except (TypeError, ValueError) as exc:
        raise ValueError(f"{name} must be a finite weight in grams") from exc
    if not math.isfinite(result) or result < 0 or (positive and result == 0):
        raise ValueError(f"{name} must be a finite nonnegative weight in grams")
    return result


def _normalize_tray(raw: dict[str, Any]) -> dict[str, Any]:
    if not isinstance(raw, dict):
        raise ValueError("Every AMS tray must be an object")
    state = raw.get("state", "loaded")
    if not isinstance(state, str) or state not in {"loaded", "empty"}:
        raise ValueError("Unsupported AMS tray state")
    tag = str(raw.get("tag_uid") or "").strip()
    if not tag or set(tag) == {"0"}:
        tag = None
    elif len(tag) > 250:
        raise ValueError("RFID UID is too long")
    pending_only = bool(raw.get("pending_only", False))
    net_raw = raw.get("weight_netto", 1000.0)
    net = None if pending_only and net_raw is None else _weight(net_raw, "weight_netto", positive=True)
    remain = raw.get("remain")
    remain = _weight(remain, "remain") if remain is not None else None
    if remain is not None and net is not None and remain > net:
        raise ValueError("Remaining grams exceed physical spool capacity")
    if state == "loaded" and tag is not None and remain is None and not pending_only:
        raise ValueError("RFID synchronization requires an absolute remaining weight")
    material = str(raw.get("material") or "").strip().upper()
    if state == "loaded" and (not material or len(material) > 250):
        raise ValueError("Loaded AMS trays require a material")
    color = str(raw.get("color_hex") or "#71717a").lower()
    if not re.fullmatch(r"#[0-9a-f]{6}", color):
        raise ValueError("AMS color must be #RRGGBB")
    sub_brand = str(raw.get("sub_brand") or "").strip()
    if len(sub_brand) > 250:
        raise ValueError("AMS sub-brand is too long")
    percent = raw.get("remain_percent") if raw.get("source_unit") == "percent" else None
    if percent is not None:
        percent = _weight(percent, "remain_percent")
        if percent > 100:
            raise ValueError("AMS remaining percentage exceeds 100")
    physical_id = raw.get("physical_spool_id")
    return {
        "unit_id": _integer(raw.get("unit_id", 0), "unit_id"),
        "tray_id": _integer(raw.get("tray_id"), "tray_id"),
        "state": state,
        "tag_uid": tag,
        "weight_netto": net,
        "remain": remain,
        "material": material,
        "color_hex": color,
        "sub_brand": sub_brand,
        "pending_only": pending_only,
        "physical_spool_id": _integer(physical_id, "physical_spool_id", 1) if physical_id is not None else None,
        "source_unit": raw.get("source_unit", "grams"),
        "remain_percent": percent,
    }


def _lock_printer(session: Session, printer_id: int) -> None:
    # Acquire SQLite's writer lock before looking up identities. Concurrent
    # synchronizations then observe the preceding committed RFID/binding state.
    result = session.execute(
        update(Printer).where(Printer.id == printer_id).values(id=Printer.id)
    )
    if result.rowcount != 1:
        raise ValueError("Printer not found")


def _pending_for_slot(session: Session, printer_id: int, tray: dict) -> AmsPendingSpool | None:
    return session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer_id,
        AmsPendingSpool.unit_id == tray["unit_id"],
        AmsPendingSpool.tray_id == tray["tray_id"],
    )).one_or_none()


def _deactivate_slot(session: Session, printer_id: int, tray: dict) -> None:
    for binding in session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.printer_id == printer_id,
        AmsSpoolBinding.unit_id == tray["unit_id"],
        AmsSpoolBinding.tray_id == tray["tray_id"],
        AmsSpoolBinding.is_active.is_(True),
    )).all():
        binding.is_active = False
        session.add(binding)


def _bind(session: Session, printer_id: int, tray: dict, physical_id: int) -> None:
    active = list(session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.physical_spool_id == physical_id,
        AmsSpoolBinding.is_active.is_(True),
    )).all())
    if any(b.printer_id == printer_id and b.unit_id == tray["unit_id"]
           and b.tray_id == tray["tray_id"] for b in active):
        return
    _deactivate_slot(session, printer_id, tray)
    for binding in active:
        binding.is_active = False
        session.add(binding)
    session.flush()
    session.add(AmsSpoolBinding(printer_id=printer_id, physical_spool_id=physical_id,
                                unit_id=tray["unit_id"], tray_id=tray["tray_id"]))


def _catalog_attributes(tray: dict) -> dict:
    return {
        "brand": "Bambu Lab" if tray["sub_brand"].lower().startswith("bambu") else "AMS",
        "material": tray["material"],
        "color_name": tray["color_hex"],
        "color_hex": tray["color_hex"],
        "weight_netto": tray["weight_netto"],
        "spool_tare": 237.0 if tray.get("tag_uid") else 220.0,
    }


def _catalog_for_rfid(session: Session, tray: dict) -> Spool:
    attributes = _catalog_attributes(tray)
    # A legacy manually maintained catalog has no physical rows. Never absorb
    # it and overwrite its user-entered balance during automatic discovery.
    catalog = session.exec(select(Spool).join(
        PhysicalSpool, PhysicalSpool.spool_id == Spool.id
    ).where(
        Spool.is_archived.is_(False),
        Spool.brand == attributes["brand"],
        Spool.material == attributes["material"],
        Spool.color_hex == attributes["color_hex"],
        Spool.weight_netto == attributes["weight_netto"],
    )).first()
    if catalog is None:
        catalog = Spool.model_validate(SpoolCreate(**attributes, weight_remaining=0))
        session.add(catalog)
        session.flush()
    return catalog


def _aggregate(session: Session, spool_ids: set[int]) -> None:
    session.flush()
    for spool_id in spool_ids:
        catalog = session.get(Spool, spool_id)
        physicals = list(session.exec(select(PhysicalSpool).where(
            PhysicalSpool.spool_id == spool_id
        )).all())
        previous = catalog.weight_remaining
        catalog.physical_count = len(physicals)
        catalog.weight_remaining = round(sum(p.weight_remaining for p in physicals), 2)
        session.add(catalog)
        delta = round(catalog.weight_remaining - previous, 2)
        if delta:
            session.add(StockMovement(spool_id=spool_id, kind="ams_sync", delta_grams=delta,
                                     balance_grams=catalog.weight_remaining,
                                     note="AMS absolute weight synchronization"))


class AmsSyncService:
    @staticmethod
    def sync_trays(session: Session, printer_id: int, trays: list[dict], *, commit: bool = True) -> None:
        printer_id = _integer(printer_id, "printer_id", 1)
        if not isinstance(trays, list):
            raise ValueError("AMS trays must be a list")
        normalized = [_normalize_tray(tray) for tray in trays]
        slots = [(t["unit_id"], t["tray_id"]) for t in normalized]
        tags = [t["tag_uid"] for t in normalized if t["state"] == "loaded" and t["tag_uid"]]
        if len(slots) != len(set(slots)) or len(tags) != len(set(tags)):
            raise ValueError("Duplicate AMS slot or RFID UID in one snapshot")
        try:
            # Start the real SQLite write transaction before SAVEPOINT; in
            # sqlite3 legacy transaction mode a lone SAVEPOINT can commit on
            # RELEASE even when the caller requested commit=False.
            _lock_printer(session, printer_id)
            with session.begin_nested():
                touched = set()
                for tray in normalized:
                    pending = _pending_for_slot(session, printer_id, tray)
                    if tray["state"] == "empty":
                        # A known RFID at 0% is a depleted spool; a slot with no
                        # identity is an unload event and must preserve stock.
                        physical = session.get(PhysicalSpool, tray["physical_spool_id"]) if tray["physical_spool_id"] else None
                        if physical is None and tray["tag_uid"]:
                            physical = session.exec(select(PhysicalSpool).where(
                                PhysicalSpool.tag_uid == tray["tag_uid"]
                            )).one_or_none()
                        if physical is not None and tray["remain"] == 0:
                            if session.get(Spool, physical.spool_id).is_archived:
                                raise ValueError("Cannot synchronize an archived catalog spool")
                            physical.weight_remaining = 0
                            session.add(physical)
                            touched.add(physical.spool_id)
                        _deactivate_slot(session, printer_id, tray)
                        if pending:
                            pending.status = "empty"
                            session.add(pending)
                        continue
                    if tray["pending_only"] or (tray["tag_uid"] is None and tray["physical_spool_id"] is None):
                        _deactivate_slot(session, printer_id, tray)
                        if pending is None:
                            pending = AmsPendingSpool(printer_id=printer_id, unit_id=tray["unit_id"],
                                                      tray_id=tray["tray_id"], tray_json=json.dumps(tray))
                        elif pending.status in {"resolved", "empty"}:
                            pending.status = "pending"
                            pending.physical_spool_id = None
                        pending.tray_json = json.dumps(tray)
                        session.add(pending)
                        continue
                    if tray["physical_spool_id"] is not None:
                        physical = session.get(PhysicalSpool, tray["physical_spool_id"])
                        if physical is None:
                            raise ValueError("Physical spool not found")
                    else:
                        physical = session.exec(select(PhysicalSpool).where(
                            PhysicalSpool.tag_uid == tray["tag_uid"]
                        )).one_or_none()
                    if physical is None:
                        catalog = _catalog_for_rfid(session, tray)
                        physical = PhysicalSpool(spool_id=catalog.id, tag_uid=tray["tag_uid"],
                                                 weight_netto=tray["weight_netto"],
                                                 weight_remaining=tray["remain"])
                        session.add(physical)
                        session.flush()
                    else:
                        catalog = session.get(Spool, physical.spool_id)
                        if catalog.is_archived:
                            raise ValueError("Cannot synchronize an archived catalog spool")
                        if tray["remain"] > physical.weight_netto:
                            raise ValueError("Remaining grams exceed physical spool capacity")
                        physical.weight_remaining = tray["remain"]
                        session.add(physical)
                    touched.add(physical.spool_id)
                    _bind(session, printer_id, tray, physical.id)
                    if pending:
                        pending.status = "resolved"
                        pending.physical_spool_id = physical.id
                        session.add(pending)
                _aggregate(session, touched)
            if commit:
                session.commit()
        except Exception:
            session.rollback()
            raise

    @staticmethod
    def sync_telemetry(session: Session, printer_id: int, trays: list[dict], *, commit: bool = True) -> None:
        """Adapt percentage telemetry without inventing an unknown spool capacity."""
        printer_id = _integer(printer_id, "printer_id", 1)
        if not isinstance(trays, list):
            raise ValueError("AMS trays must be a list")
        try:
            _lock_printer(session, printer_id)
            with session.begin_nested():
                converted = []
                for raw in trays:
                    if not isinstance(raw, dict):
                        raise ValueError("Every AMS tray must be an object")
                    unit_id = _integer(raw.get("unit_id", 0), "unit_id")
                    tray_id = _integer(raw.get("tray_id"), "tray_id")
                    tag = str(raw.get("tag_uid") or "").strip()
                    if not tag or set(tag) == {"0"}:
                        tag = None
                    physical = None
                    if tag:
                        physical = session.exec(select(PhysicalSpool).where(
                            PhysicalSpool.tag_uid == tag
                        )).one_or_none()
                    else:
                        binding = session.exec(select(AmsSpoolBinding).where(
                            AmsSpoolBinding.printer_id == printer_id,
                            AmsSpoolBinding.unit_id == unit_id,
                            AmsSpoolBinding.tray_id == tray_id,
                            AmsSpoolBinding.is_active.is_(True),
                        )).one_or_none()
                        if binding:
                            candidate = session.get(PhysicalSpool, binding.physical_spool_id)
                            catalog = session.get(Spool, candidate.spool_id)
                            pending = _pending_for_slot(session, printer_id, {"unit_id": unit_id, "tray_id": tray_id})
                            previous = json.loads(pending.tray_json) if pending else None
                            if (candidate.tag_uid is None and not catalog.is_archived and (
                                previous is None or (
                                    previous["material"].casefold() == str(raw.get("material") or "").casefold()
                                    and previous["color_hex"].casefold() == str(raw.get("color_hex") or "").casefold()
                                )
                            )):
                                physical = candidate
                    percent = raw.get("remain_percent", raw.get("remain"))
                    if percent is not None:
                        percent = _weight(percent, "remain_percent")
                        if percent > 100:
                            raise ValueError("AMS remaining percentage exceeds 100")
                    net = _weight(physical.weight_netto, "weight_netto", positive=True) if physical else None
                    converted.append({
                        **raw, "unit_id": unit_id, "tray_id": tray_id, "tag_uid": tag,
                        "source_unit": "percent", "remain_percent": percent,
                        "weight_netto": net, "pending_only": physical is None,
                        "physical_spool_id": physical.id if physical else None,
                        "remain": (round(net * percent / 100, 2) if percent is not None
                                   else physical.weight_remaining) if physical else None,
                    })
                AmsSyncService.sync_trays(session, printer_id, converted, commit=False)
            if commit:
                session.commit()
        except Exception:
            session.rollback()
            raise

    @staticmethod
    def resolve_pending(session: Session, pending_id: int, action: str, *,
                        attributes: dict | None = None,
                        physical_spool_id: int | None = None,
                        gross_weight: float | None = None) -> AmsPendingSpool:
        pending_id = _integer(pending_id, "pending_id", 1)
        if action not in {"later", "new", "existing"}:
            raise ValueError("Unsupported pending-spool action")
        if attributes is not None and not isinstance(attributes, dict):
            raise ValueError("Spool attributes must be an object")
        try:
            pending = session.get(AmsPendingSpool, pending_id)
            if pending is None:
                raise ValueError("Pending AMS spool not found")
            _lock_printer(session, pending.printer_id)
            with session.begin_nested():
                session.refresh(pending)
                if pending.status == "resolved":
                    # The previous resolution is the idempotency result.
                    action = "_resolved"
                if pending.status == "empty":
                    raise ValueError("AMS slot is now empty")
                if action == "later":
                    pending.status = "later"
                    session.add(pending)
                elif action != "_resolved":
                    tray = json.loads(pending.tray_json)
                    if action == "existing":
                        if type(physical_spool_id) is int and physical_spool_id < 0:
                            catalog = session.get(Spool, -physical_spool_id)
                            if catalog is None or catalog.is_archived:
                                raise ValueError("Warehouse spool not found")
                            physical = session.exec(select(PhysicalSpool).where(
                                PhysicalSpool.spool_id == catalog.id
                            )).first()
                            if physical is not None:
                                raise ValueError("Warehouse spool changed; refresh the AMS selection")
                            physical = PhysicalSpool(spool_id=catalog.id, weight_netto=catalog.weight_netto,
                                                     weight_remaining=catalog.weight_remaining)
                            session.add(physical)
                            session.flush()
                        else:
                            physical_spool_id = _integer(physical_spool_id, "physical_spool_id", 1)
                            physical = session.get(PhysicalSpool, physical_spool_id)
                        if physical is None:
                            raise ValueError("Physical spool not found")
                        catalog = session.get(Spool, physical.spool_id)
                        if catalog.is_archived:
                            raise ValueError("Cannot bind an archived catalog spool")
                        tag = tray.get("tag_uid")
                        if tag and physical.tag_uid not in {None, tag}:
                            raise ValueError("The selected physical spool has a different RFID UID")
                        if tag:
                            duplicate = session.exec(select(PhysicalSpool).where(
                                PhysicalSpool.tag_uid == tag,
                                PhysicalSpool.id != physical.id,
                            )).first()
                            if duplicate is not None:
                                raise ValueError("RFID UID is already registered to another physical spool")
                            physical.tag_uid = tag
                        if tray.get("source_unit") == "percent" and tray.get("remain_percent") is not None:
                            physical.weight_remaining = round(physical.weight_netto * tray["remain_percent"] / 100, 2)
                        elif tray.get("source_unit") != "percent" and tray.get("remain") is not None:
                            remaining = _weight(tray["remain"], "remain")
                            if remaining > physical.weight_netto:
                                raise ValueError("Remaining grams exceed physical spool capacity")
                            physical.weight_remaining = remaining
                        session.add(physical)
                    else:
                        overrides = attributes or {}
                        if set(overrides) - set(SpoolCreate.model_fields):
                            raise ValueError("Unsupported spool attributes")
                        if tray.get("weight_netto") is None and "weight_netto" not in overrides:
                            raise ValueError("Nominal physical spool weight is required")
                        values = {**_catalog_attributes(tray), **overrides}
                        if gross_weight is not None:
                            values["spool_tare"] = _catalog_attributes(tray)["spool_tare"]
                            net_remaining = _weight(gross_weight, "gross_weight") - values["spool_tare"]
                            if net_remaining < 0:
                                raise ValueError("Вес с катушкой меньше веса пустой катушки")
                            values["weight_remaining"] = round(net_remaining, 2)
                        if tray.get("source_unit") == "percent":
                            percent = tray.get("remain_percent")
                            if percent is None and "weight_remaining" not in values:
                                raise ValueError("Remaining weight is required when AMS percentage is unknown")
                            if percent is not None:
                                values.setdefault("weight_remaining", _weight(values["weight_netto"], "weight_netto", positive=True) * percent / 100)
                        else:
                            values.setdefault("weight_remaining", tray.get("remain", values["weight_netto"]))
                        validated = SpoolCreate.model_validate(values)
                        if validated.weight_remaining > validated.weight_netto:
                            raise ValueError("Remaining grams exceed physical spool capacity")
                        catalog = Spool.model_validate(validated)
                        initial_weight = catalog.weight_remaining
                        catalog.weight_remaining = 0
                        session.add(catalog)
                        session.flush()
                        physical = PhysicalSpool(spool_id=catalog.id, tag_uid=tray.get("tag_uid"), weight_netto=catalog.weight_netto,
                                                 weight_remaining=initial_weight)
                        session.add(physical)
                        session.flush()
                    _bind(session, pending.printer_id, tray, physical.id)
                    pending.status = "resolved"
                    pending.physical_spool_id = physical.id
                    session.add(pending)
                    _aggregate(session, {physical.spool_id})
            session.commit()
            session.refresh(pending)
            return pending
        except Exception:
            session.rollback()
            raise
