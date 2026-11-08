"""Persistent AMS inventory operations with absolute remaining weights in grams.

Raw Bambu ``remain`` is a percentage. RFID telemetry identifies physical
spools without replacing their accounted balances with percentage estimates.
"""

import json
import math
import re
from collections import Counter
from datetime import datetime, timezone
from enum import Enum, auto
from hashlib import sha256
from typing import Any
from uuid import uuid4

from sqlalchemy import func, or_, update
from sqlmodel import Session, select

from print_pilot.core.models import (
    AmsPendingSpool,
    AmsPrintRun,
    AmsSpoolBinding,
    PhysicalSpool,
    PrintJobCreate,
    Printer,
    Spool,
    SpoolAllocation,
    SpoolCreate,
    StockMovement,
)


_BAMBU_RFID_UID = re.compile(r"[0-9a-fA-F]{16}")
_DEFAULT_RFID_CAPACITY_GRAMS = 1000.0
_UNKNOWN_RFID_BRAND = "Не указан"


def _rfid_tag(value: Any) -> str | None:
    tag = value.strip() if isinstance(value, str) else ""
    if not tag or set(tag) == {"0"}:
        return None
    return tag.upper() if _BAMBU_RFID_UID.fullmatch(tag) else tag


def _verified_rfid_tag(value: Any) -> str | None:
    tag = _rfid_tag(value)
    return tag if tag and _BAMBU_RFID_UID.fullmatch(tag) else None


def _spools_with_rfid(session: Session, tag: str) -> list[PhysicalSpool]:
    return list(session.exec(select(PhysicalSpool).where(func.upper(PhysicalSpool.tag_uid) == tag)).all())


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
    material = str(raw.get("material") or "").strip().upper()
    if state == "loaded" and (len(material) > 250 or not material and not pending_only and not tag):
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
        "color_observed": raw.get("color_observed", True),
        "sub_brand": sub_brand,
        "brand": str(raw.get("brand") or "").strip(),
        "series": raw.get("series") or None,
        "diameter": _weight(raw.get("diameter", 1.75), "diameter", positive=True),
        "pending_only": pending_only,
        "rfid_issue": raw.get("rfid_issue"),
        "rfid_observation": raw.get("rfid_observation"),
        "untagged_candidate_id": raw.get("untagged_candidate_id"),
        "manual_confirmation": raw.get("manual_confirmation", False),
        "initial_weight_assumed": raw.get("initial_weight_assumed", False),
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
        "brand": tray.get("brand") or ("Bambu Lab" if re.match(r"^bambu(?:\s|$)", tray["sub_brand"], re.I) else ""),
        "series": tray.get("series") or tray["sub_brand"] or None,
        "material": tray["material"],
        "color_name": tray["color_hex"],
        "color_hex": tray["color_hex"],
        "diameter": tray.get("diameter", 1.75),
        "weight_netto": tray["weight_netto"],
    }


def _catalog_for_spool(session: Session, validated: SpoolCreate) -> Spool:
    # A legacy manually maintained catalog has no physical rows. Never absorb
    # it and overwrite its user-entered balance during automatic discovery.
    catalog = None
    if validated.brand and validated.material:
        catalog = session.exec(select(Spool).join(
            PhysicalSpool, PhysicalSpool.spool_id == Spool.id
        ).where(
            Spool.is_archived.is_(False),
            Spool.brand == validated.brand,
            Spool.series == validated.series,
            Spool.material == validated.material,
            Spool.color_hex == validated.color_hex,
            Spool.diameter == validated.diameter,
            Spool.weight_netto == validated.weight_netto,
        ).order_by(Spool.id)).first()
    if catalog is None:
        catalog = Spool.model_validate(validated, update={"weight_remaining": 0})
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
        available = [physical for physical in physicals if not physical.is_archived]
        catalog.physical_count = len(available)
        catalog.weight_remaining = round(sum(p.weight_remaining for p in available), 2)
        session.add(catalog)


def _set_weight(session: Session, physical: PhysicalSpool, remaining: float, *,
                initial_weight_assumed: bool = False) -> None:
    if remaining > physical.weight_netto:
        raise ValueError("Remaining grams exceed physical spool capacity")
    delta = round(remaining - physical.weight_remaining, 2)
    physical.weight_remaining = remaining
    physical.is_archived = remaining == 0
    session.add(physical)
    if delta:
        session.add(StockMovement(
            spool_id=physical.spool_id, physical_spool_id=physical.id,
            kind="ams_sync", delta_grams=delta, balance_grams=remaining,
            note=("Начальный учётный остаток RFID по ёмкости катушки, без измерения"
                  if initial_weight_assumed else "AMS absolute weight synchronization"),
        ))


def _same_tray_identity(previous: dict, current: dict) -> bool:
    if previous.get("tag_uid") or current.get("tag_uid"):
        return _rfid_tag(previous.get("tag_uid")) == _rfid_tag(current.get("tag_uid"))
    return all(
        not previous.get(key) or not current.get(key) or previous[key] == current[key]
        for key in ("material", "sub_brand", "color_hex")
        if key != "color_hex" or previous.get("color_observed", True) and current.get("color_observed", True)
    )


def _matches_untagged_catalog(session: Session, physical: PhysicalSpool, tray: dict) -> bool:
    material = str(tray.get("material") or "").strip().upper()
    color = str(tray.get("color_hex") or "").strip().lower()
    if not material or not tray.get("color_observed", True) or not re.fullmatch(r"#[0-9a-f]{6}", color):
        return False
    catalog = session.get(Spool, physical.spool_id)
    return (
        catalog is not None and not catalog.is_archived
        and material == catalog.material.strip().upper()
        and color == catalog.color_hex.strip().lower()
    )


def _untagged_binding(session: Session, printer_id: int, tray: dict) -> PhysicalSpool | None:
    binding = session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.printer_id == printer_id,
        AmsSpoolBinding.unit_id == tray["unit_id"],
        AmsSpoolBinding.tray_id == tray["tray_id"],
        AmsSpoolBinding.is_active.is_(True),
    )).one_or_none()
    physical = session.get(PhysicalSpool, binding.physical_spool_id) if binding else None
    if physical and physical.tag_uid is None:
        catalog = session.get(Spool, physical.spool_id)
        if catalog and not catalog.is_archived:
            return physical
    return None


def _same_rfid_observation(previous: dict, current: dict, rfid_observation: str | None) -> bool:
    color_observed = previous.get("color_observed", True)
    if color_observed != current.get("color_observed", True):
        return False
    return previous.get("rfid_observation") in {None, rfid_observation} and all(
        str(previous.get(key) or "").strip().casefold() == str(current.get(key) or "").strip().casefold()
        for key in ("material", "sub_brand", "brand", "series", "color_hex")
        if key != "color_hex" or color_observed
    )


def _compatible_untagged_observation(previous: dict, current: dict) -> bool:
    # A missing observation cannot contradict what the operator confirmed.
    for key in ("material", "color_hex"):
        if key == "color_hex" and not (
            previous.get("color_observed", True) and current.get("color_observed", True)
        ):
            continue
        old = str(previous.get(key) or "").strip().casefold()
        new = str(current.get(key) or "").strip().casefold()
        if old and new and old != new:
            return False
    return True


def _rfid_catalog_conflict(session: Session, physical: PhysicalSpool, tray: dict) -> bool:
    catalog = session.get(Spool, physical.spool_id)
    if catalog is None or catalog.is_archived:
        return True
    observed = (
        (tray.get("material"), catalog.material),
        (tray.get("color_hex") if tray.get("color_observed", True) else None, catalog.color_hex),
        (tray.get("series") or tray.get("sub_brand"), catalog.series),
        (tray.get("brand"), catalog.brand if catalog.brand != _UNKNOWN_RFID_BRAND else None),
    )
    return any(
        reported and stored and str(reported).strip().casefold() != stored.strip().casefold()
        for reported, stored in observed
    )


def telemetry_percent(raw: dict) -> float | None:
    value = raw.get("remain_percent", raw.get("remain"))
    try:
        value = _weight(value, "remain_percent")
    except (ValueError, OverflowError):
        return None
    return value if value <= 100 else None


def _run_ids(printer_id: int, telemetry: dict, fields: set[str]) -> dict[str, str]:
    # A job name and MQTT sequence_id can be reused for different prints.
    identities = {}
    for field in ("subtask_id", "task_id"):
        if field not in fields:
            continue
        token = str(telemetry.get(field) or "").strip()
        if token.lower() in {"", "0", "-1", "null", "none"} or set(token) == {"0"}:
            continue
        identities[field] = f"ams:{printer_id}:{sha256(f'{field}:{token}'.encode()).hexdigest()}"
    return identities


def _run_identity(run: AmsPrintRun, identities: dict[str, str]) -> tuple[bool, bool]:
    snapshots = json.loads(run.snapshots_json)
    known = snapshots.get("hardware_ids", {}) if isinstance(snapshots, dict) else {}
    for field in ("subtask_id", "task_id"):
        if field in known and field in identities:
            return known[field] == identities[field], known[field] != identities[field]
    match = any(known.get(field) == value or run.run_key == value for field, value in identities.items())
    return match, False


def _known_run(session: Session, runs, identities: dict[str, str]) -> AmsPrintRun | None:
    if not identities:
        return None
    keys = tuple(identities.values())
    candidates = runs.where(or_(
        AmsPrintRun.run_key.in_(keys),
        *(AmsPrintRun.snapshots_json.contains(f'"{key}"') for key in keys),
    )).order_by(AmsPrintRun.id.desc())
    return next((run for run in session.exec(candidates) if _run_identity(run, identities)[0]), None)


def _snapshot(
    session: Session, printer_id: int, trays: list[dict], *, after: datetime | None = None,
) -> tuple[list[dict], bool]:
    slots = []
    complete = True
    for tray in trays:
        if tray["state"] == "empty":
            complete = complete and tray.get("occupancy_confirmed", True)
            continue
        percent = telemetry_percent(tray)
        if not tray.get("identity_observed", True):
            complete = False
            continue
        unit_id, tray_id = int(tray["unit_id"]), int(tray["tray_id"])
        binding = session.exec(select(AmsSpoolBinding).where(
            AmsSpoolBinding.printer_id == printer_id,
            AmsSpoolBinding.unit_id == unit_id,
            AmsSpoolBinding.tray_id == tray_id,
            AmsSpoolBinding.is_active.is_(True),
        )).one_or_none()
        physical = session.get(PhysicalSpool, binding.physical_spool_id) if binding else None
        observed_tag = _rfid_tag(tray.get("tag_uid"))
        if (
            physical is None or _rfid_tag(physical.tag_uid) != observed_tag
            or (observed_tag and not _verified_rfid_tag(observed_tag))
        ):
            complete = False
            continue
        if physical.tag_uid is None and not _matches_untagged_catalog(session, physical, tray):
            complete = False
            continue
        if after is not None and binding.created_at.replace(tzinfo=timezone.utc) > after.replace(tzinfo=timezone.utc):
            complete = False
            continue
        if percent is None:
            complete = False
        slots.append({
            "physical_spool_id": physical.id, "spool_id": physical.spool_id,
            "unit_id": unit_id, "tray_id": tray_id, "tag_uid": physical.tag_uid,
            "weight_netto": physical.weight_netto,
            "weight_remaining": round(physical.weight_netto * percent / 100, 2) if percent is not None else None,
            "accounted_weight_remaining": round(physical.weight_remaining, 2),
        })
    return slots, bool(slots) and complete


def _slot_key(entry: dict) -> tuple[int, int]:
    return int(entry["unit_id"]), int(entry["tray_id"])


def _held_physical_ids(session: Session, *, excluding_run_id: int | None = None) -> set[int]:
    held = set()
    for run in session.exec(select(AmsPrintRun).where(
        AmsPrintRun.status.in_(("running", "pending", "failed", "cancelled")),
        AmsPrintRun.confirmed_at.is_(None),
    )):
        if run.id == excluding_run_id:
            continue
        snapshots = json.loads(run.snapshots_json)
        if isinstance(snapshots, dict):
            held.update(
                entry["physical_spool_id"] for phase in ("start", "finish")
                for entry in snapshots.get(phase, []) if entry.get("physical_spool_id") is not None
            )
    return held


def _job_deducted_physical_ids(session: Session, physical_ids: set[int]) -> set[int]:
    if not physical_ids:
        return set()
    # AMS reports have no reliable order relative to a recorded print.
    # Preserve the ledger balance unless the operator explicitly corrects the weight.
    return set(session.exec(select(StockMovement.physical_spool_id).where(
        StockMovement.physical_spool_id.in_(physical_ids),
        StockMovement.job_id.is_not(None),
        StockMovement.delta_grams < 0,
    ).distinct()))


def _finish_run(
    session: Session, run: AmsPrintRun, snapshots: dict, now: datetime,
) -> None:
    from print_pilot.services.job_service import JobService

    start = {_slot_key(entry): entry for entry in snapshots["start"]}
    finish = {_slot_key(entry): entry for entry in snapshots["finish"]}
    allocations = []
    valid = not snapshots["invalidated"] and (
        snapshots["start_complete"] and snapshots["finish_complete"] and start.keys() == finish.keys()
    )
    for slot, end in finish.items():
        initial = start.get(slot)
        if initial is None or any(initial[key] != end[key] for key in (
            "physical_spool_id", "spool_id", "weight_netto", "tag_uid",
        )):
            valid = False
            continue
        if initial["weight_remaining"] is None or end["weight_remaining"] is None:
            valid = False
            continue
        physical = session.get(PhysicalSpool, initial["physical_spool_id"])
        grams = round(initial["weight_remaining"] - end["weight_remaining"], 2)
        starting_balance = initial.get("accounted_weight_remaining", initial["weight_remaining"])
        if physical is None or round(physical.weight_remaining, 2) != starting_balance or grams < 0:
            valid = False
        if grams > 0:
            allocations.append({
                "physical_spool_id": initial["physical_spool_id"], "spool_id": initial["spool_id"],
                "unit_id": slot[0], "tray_id": slot[1], "grams_used": grams, "source": "suggested",
            })

    run.status = "pending"
    run.finished_at = run.finished_at or now
    run.pending_reason = snapshots.get("invalidated_reason") or (
        "no_positive_measured_consumption" if valid and not allocations else "incomplete_ams_attribution"
    )
    if valid and {entry["physical_spool_id"] for entry in allocations} & _held_physical_ids(
        session, excluding_run_id=run.id,
    ):
        valid = False
        run.pending_reason = "overlapping_pending_consumption"
    if valid and allocations:
        try:
            job = JobService.log_job(session, PrintJobCreate(
                printer_id=run.printer_id,
                job_name=run.job_name,
                print_duration_hours=max(0.0, (
                    run.finished_at.replace(tzinfo=timezone.utc) - run.started_at.replace(tzinfo=timezone.utc)
                ).total_seconds() / 3600),
                weight_used_grams=round(sum(entry["grams_used"] for entry in allocations), 2),
                spool_allocations=[
                    SpoolAllocation.model_validate({k: v for k, v in entry.items() if k != "source"})
                    for entry in allocations
                ],
            ), idempotency_key=run.run_key, commit=False)
        except ValueError:
            run.pending_reason = "stock_changed_before_job_registration"
        else:
            run.status = "completed"
            run.pending_reason = None
            run.print_job_id = job.id
            run.confirmed_at = now
            for entry in allocations:
                entry["source"] = "actual"
    run.allocations_json = json.dumps(allocations)


class AmsReportResult(Enum):
    REJECTED = auto()
    ACCEPTED = auto()
    INVENTORY_ONLY = auto()


class AmsSyncService:
    @staticmethod
    def sync_report(
        session: Session, printer_id: int, telemetry: dict, trays: list[dict], *,
        full_snapshot: bool, previous_state: str | None,
        preceding_snapshot: tuple[datetime, list[dict]] | None = None,
    ) -> AmsReportResult:
        """Process fresh inventory and run events in the caller's transaction."""
        fresh = set(telemetry.get("_fresh_fields", telemetry))
        state = str(telemetry.get("gcode_state") or "").upper() if "gcode_state" in fresh else ""
        identities = _run_ids(printer_id, telemetry, fresh)
        cached_ids = _run_ids(printer_id, telemetry, set(telemetry))
        _lock_printer(session, printer_id)
        runs = select(AmsPrintRun).where(AmsPrintRun.printer_id == printer_id)
        latest = session.exec(runs.order_by(AmsPrintRun.id.desc())).first()
        active = session.exec(runs.where(
            AmsPrintRun.confirmed_at.is_(None),
            (AmsPrintRun.status == "running")
            | (AmsPrintRun.pending_reason == "awaiting_finish_snapshot"),
        ).order_by(AmsPrintRun.id.desc())).first()
        known = _known_run(session, runs, identities)
        terminal = state in {"FINISH", "FAILED", "CANCELLED", "CANCELED"}
        replayed_terminal = False
        if known is not None:
            current = active if state != "IDLE" else latest
            if current is None or known.id != current.id:
                replayed_terminal = (
                    terminal and active is None and latest is not None
                    and known.id == latest.id and previous_state != "PREPARE"
                )
                if not replayed_terminal:
                    return AmsReportResult.REJECTED
        now = datetime.now(timezone.utc)
        snapshots = json.loads(active.snapshots_json) if active is not None else {}
        anonymous = active is not None and ":local:" in active.run_key
        matches, conflict = _run_identity(active, identities) if active is not None else (False, False)
        if active is not None and state == "PREPARE":
            # An explicitly matching PREPARE is a replay for the running job.
            # A new PREPARE for an unkeyed run is the boundary after a missed finish.
            if matches or not anonymous and not identities:
                return AmsReportResult.REJECTED
            active.status = "pending"
            active.pending_reason = "interrupted_by_new_print"
            active.finished_at = active.finished_at or now
            active = None
        if active is not None and identities and not matches:
            reveals_identity = (
                not conflict and state in {"", "RUNNING", "PAUSE"}
                and previous_state in {"RUNNING", "PAUSE"}
                and active.status == "running"
                and (anonymous and not snapshots.get("hardware_ids") or _run_identity(active, cached_ids)[0])
            )
            if reveals_identity:
                matches = True
            elif not (anonymous and not conflict and not snapshots.get("hardware_ids") and (terminal or state == "IDLE")):
                # An ID for another job cannot close this run.
                return AmsReportResult.REJECTED
        if active is not None and identities and (matches or anonymous and terminal):
            stored_ids = snapshots.setdefault("hardware_ids", {})
            for field, key in identities.items():
                stored_ids.setdefault(field, key)

        job_name = str(telemetry.get("subtask_name") or telemetry.get("gcode_file") or "Bambu print")[:250]
        start = state == "RUNNING" and active is None and (
            previous_state in {"PREPARE", "IDLE"}
            or identities and previous_state in {"FINISH", "FAILED", "CANCELLED", "CANCELED"}
            or previous_state is None and latest is None and identities
            and "mc_percent" in fresh and str(telemetry.get("mc_percent")) == "0"
        )
        if active is None and terminal and latest is not None and not identities and previous_state != "RUNNING":
            cached_run = _known_run(session, runs, cached_ids)
            if previous_state == "PREPARE" or (cached_run is not None and cached_run.id != latest.id):
                return AmsReportResult.REJECTED
            replayed_terminal = True
        if replayed_terminal:
            # Print deduplication does not consume a fresh AMS inventory snapshot.
            if full_snapshot and "ams" in fresh and trays:
                AmsSyncService.sync_telemetry(session, printer_id, trays, commit=False, update_weights=False)
                return AmsReportResult.INVENTORY_ONLY
            return AmsReportResult.REJECTED

        awaiting_finish = active is not None and active.pending_reason == "awaiting_finish_snapshot"
        if awaiting_finish and state in {"RUNNING", "PAUSE"}:
            return AmsReportResult.REJECTED
        if awaiting_finish and not state:
            # A fresh receipt can still contain an earlier RUNNING snapshot.
            # Only an explicit FINISH in the same packet can qualify its AMS data.
            return AmsReportResult.ACCEPTED
        finish_correlated = active is not None and (
            matches or not identities and (
                anonymous and not snapshots.get("hardware_ids")
                or previous_state in {"RUNNING", "PAUSE", "FINISH"} and _run_identity(active, cached_ids)[0]
            )
        )
        raw_ams = telemetry.get("ams") if "ams" in fresh else None
        active_tray = telemetry.get("tray_now") if "tray_now" in fresh else (
            raw_ams.get("tray_now") if isinstance(raw_ams, dict) else None
        )
        external = str(active_tray) == "254" or ("use_ams" in fresh and telemetry.get("use_ams") is False)

        # Stock is held until a print can be attributed. Bare AMS updates after a
        # terminal report can be delayed packets, so wait for fresh idle state.
        if trays:
            update_weights = (
                active is None and not start and not terminal
                and state in {"", "IDLE"}
                and (state == "IDLE" or previous_state == "IDLE" or latest is None and previous_state is None)
            )
            AmsSyncService.sync_telemetry(
                session, printer_id, trays, commit=False, update_weights=update_weights,
                # Manual confirmation will deduct pending usage. Keep only the
                # involved physical spools out of automatic reconciliation.
                held_physical_ids=_held_physical_ids(session) if update_weights else set(),
            )

        if start:
            if not identities and previous_state == "PREPARE" and not _known_run(session, runs, cached_ids):
                identities = cached_ids
            prior = preceding_snapshot if "ams" not in fresh else None
            entries, measured = _snapshot(
                session, printer_id, prior[1] if prior else trays, after=prior[0] if prior else None,
            )
            session.add(AmsPrintRun(
                printer_id=printer_id,
                run_key=next(iter(identities.values()), f"ams:{printer_id}:local:{uuid4().hex}"),
                job_name=job_name, started_at=datetime.now(timezone.utc), status="running",
                snapshots_json=json.dumps({
                    "start": entries, "finish": [], "start_complete": (full_snapshot or prior is not None) and measured,
                    "finish_complete": False, "invalidated": external,
                    **({"hardware_ids": identities} if identities else {}),
                    **({"invalidated_reason": "external_spool"} if external else {}),
                }),
            ))
        elif active is not None:
            start_by_slot = {_slot_key(entry): entry for entry in snapshots["start"]}
            if external:
                snapshots.update(invalidated=True, invalidated_reason="external_spool")
            for tray in trays:
                initial = start_by_slot.get(_slot_key(tray))
                if tray["state"] == "empty" and tray.get("occupancy_confirmed", True) and initial:
                    snapshots.update(invalidated=True, invalidated_reason="ams_slot_changed")
                elif tray["state"] == "loaded" and tray.get("identity_observed", True) and (
                    initial is None or _rfid_tag(initial["tag_uid"]) != _rfid_tag(tray.get("tag_uid"))
                ):
                    snapshots.update(invalidated=True, invalidated_reason="ams_slot_changed")

            if state == "FINISH":
                active.finished_at = active.finished_at or now
                entries, measured = _snapshot(session, printer_id, trays, after=active.started_at)
                snapshots.update(finish=entries, finish_complete=full_snapshot and measured)
                if full_snapshot and finish_correlated:
                    _finish_run(session, active, snapshots, now)
                else:
                    active.status = "pending"
                    active.pending_reason = (
                        "uncorrelated_finish" if not finish_correlated else "awaiting_finish_snapshot"
                    )
            elif terminal or state == "IDLE":
                entries, _ = _snapshot(session, printer_id, trays)
                if entries:
                    snapshots["finish"] = entries
                active.status = "pending"
                active.finished_at = active.finished_at or now
                active.pending_reason = f"print_{state.lower()}" if terminal else "missing_finish_snapshot"
            active.snapshots_json = json.dumps(snapshots)
        elif terminal:
            entries, measured = _snapshot(session, printer_id, trays)
            session.add(AmsPrintRun(
                printer_id=printer_id,
                run_key=next(iter(identities.values()), f"ams:{printer_id}:local:{uuid4().hex}"),
                job_name=job_name, started_at=now, finished_at=now, status="pending",
                snapshots_json=json.dumps({
                    "start": [], "finish": entries, "start_complete": False,
                    "finish_complete": full_snapshot and measured, "invalidated": False,
                    **({"hardware_ids": identities} if identities else {}),
                }),
                pending_reason="unknown_start" if state == "FINISH" else f"print_{state.lower()}",
            ))
        return AmsReportResult.ACCEPTED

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
                            _set_weight(session, physical, 0)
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
                        elif pending.status == "later" and not _same_tray_identity(json.loads(pending.tray_json), tray):
                            pending.status = "pending"
                        pending.tray_json = json.dumps(tray)
                        session.add(pending)
                        continue
                    if tray["physical_spool_id"] is not None:
                        physical = session.get(PhysicalSpool, tray["physical_spool_id"])
                        if physical is None:
                            raise ValueError("Physical spool not found")
                        if tray["tag_uid"] and physical.tag_uid != tray["tag_uid"]:
                            raise ValueError("RFID UID does not match the selected physical spool")
                    else:
                        physical = session.exec(select(PhysicalSpool).where(
                            PhysicalSpool.tag_uid == tray["tag_uid"]
                        )).one_or_none()
                    if physical is None:
                        if tray["remain"] is None or tray["weight_netto"] is None or not tray["material"]:
                            raise ValueError("New RFID synchronization requires material, capacity and remaining grams")
                        catalog = _catalog_for_spool(session, SpoolCreate(
                            **_catalog_attributes(tray), weight_remaining=tray["remain"],
                        ))
                        physical = PhysicalSpool(spool_id=catalog.id, tag_uid=tray["tag_uid"],
                                                 weight_netto=tray["weight_netto"],
                                                 weight_remaining=0)
                        session.add(physical)
                        session.flush()
                    else:
                        catalog = session.get(Spool, physical.spool_id)
                        if catalog.is_archived:
                            raise ValueError("Cannot synchronize an archived catalog spool")
                    if tray["remain"] is not None:
                        _set_weight(session, physical, tray["remain"],
                                    initial_weight_assumed=tray["initial_weight_assumed"])
                    touched.add(physical.spool_id)
                    _bind(session, printer_id, tray, physical.id)
                    if pending:
                        pending.status = "resolved"
                        pending.physical_spool_id = physical.id
                        pending.tray_json = json.dumps(tray)
                        session.add(pending)
                _aggregate(session, touched)
            if commit:
                session.commit()
        except Exception:
            session.rollback()
            raise

    @staticmethod
    def sync_telemetry(session: Session, printer_id: int, trays: list[dict], *,
                       commit: bool = True, update_weights: bool = True,
                       held_physical_ids: set[int] | None = None) -> None:
        """Register identifiable RFID spools and reconcile untagged telemetry."""
        printer_id = _integer(printer_id, "printer_id", 1)
        if not isinstance(trays, list):
            raise ValueError("AMS trays must be a list")
        try:
            _lock_printer(session, printer_id)
            with session.begin_nested():
                converted = []
                tags = Counter(
                    _verified_rfid_tag(raw.get("tag_uid")) for raw in trays
                    if isinstance(raw, dict) and raw.get("state") != "empty"
                )
                for raw in trays:
                    if not isinstance(raw, dict):
                        raise ValueError("Every AMS tray must be an object")
                    unit_id = _integer(raw.get("unit_id", 0), "unit_id")
                    tray_id = _integer(raw.get("tray_id"), "tray_id")
                    if raw.get("state") == "empty" and raw.get("occupancy_confirmed") is not True:
                        continue
                    identity_unobserved = raw.get("state") != "empty" and raw.get("identity_observed") is False
                    if identity_unobserved and raw.get("occupancy_confirmed") is not True:
                        continue
                    observed_tag = _rfid_tag(raw.get("tag_uid"))
                    tag = _verified_rfid_tag(observed_tag)
                    observation = sha256(observed_tag.encode()).hexdigest() if observed_tag else None
                    loaded = raw.get("state") != "empty"
                    slot = {**raw, "unit_id": unit_id, "tray_id": tray_id}
                    pending = _pending_for_slot(session, printer_id, slot) if loaded else None
                    previous = json.loads(pending.tray_json) if pending else {}
                    same_resolution = (
                        pending is not None and pending.status == "resolved"
                        and _same_rfid_observation(previous, raw, observation)
                    )
                    rfid_issue = None
                    physical = None
                    candidate_matches = False
                    untagged_candidate_id = (
                        previous.get("untagged_candidate_id")
                        if pending and pending.status in {"pending", "later"} else None
                    )
                    if identity_unobserved:
                        rfid_issue = "identity_unobserved"
                        tag = None
                    elif observed_tag and tag is None:
                        rfid_issue = "invalid_uid"
                    elif tag and (tags[tag] > 1 or raw.get("rfid_conflict")):
                        rfid_issue = "duplicate_uid"
                    elif tag:
                        matches = _spools_with_rfid(session, tag)
                        if len(matches) > 1:
                            rfid_issue = "duplicate_uid"
                        elif matches:
                            physical = matches[0]
                            if loaded and _rfid_catalog_conflict(session, physical, raw):
                                rfid_issue = "catalog_conflict"
                                catalog = session.get(Spool, physical.spool_id)
                                if not (
                                    same_resolution and previous.get("manual_confirmation")
                                    and pending.physical_spool_id == physical.id
                                    and catalog and not catalog.is_archived
                                ):
                                    physical = None
                            if physical is not None:
                                # Preserve the database spelling for preexisting tags.
                                tag = physical.tag_uid
                    if loaded and physical is None:
                        candidate = _untagged_binding(session, printer_id, slot)
                        confirmed = (
                            candidate is not None and pending is not None and pending.status == "resolved"
                            and pending.physical_spool_id == candidate.id
                        )
                        candidate_matches = candidate is not None and _matches_untagged_catalog(session, candidate, raw)
                        if confirmed or candidate_matches:
                            untagged_candidate_id = candidate.id
                        incomplete_read = (
                            tag is None and rfid_issue in {None, "identity_unobserved"}
                            and (previous.get("rfid_issue") or not candidate_matches or identity_unobserved)
                        )
                        repeated_conflict = (
                            rfid_issue in {"invalid_uid", "duplicate_uid"}
                            and previous.get("rfid_issue") == rfid_issue
                            and previous.get("rfid_observation") in {None, observation}
                        )
                        if (
                            confirmed and _compatible_untagged_observation(previous, raw)
                            and (incomplete_read or repeated_conflict)
                        ):
                            # Keep the original confirmation and its physical ID across
                            # incomplete reads. They supply no independent weight evidence.
                            continue
                        if rfid_issue in {"invalid_uid", "duplicate_uid", "identity_unobserved"}:
                            if confirmed and same_resolution and previous.get("rfid_issue") == rfid_issue:
                                physical = candidate
                        elif not rfid_issue:
                            if tag:
                                if untagged_candidate_id:
                                    rfid_issue = "untagged_binding_conflict"
                            elif (
                                confirmed and same_resolution and not previous.get("rfid_issue")
                                or candidate_matches and (pending is None or _same_tray_identity(previous, raw))
                            ):
                                physical = candidate
                    percent = telemetry_percent(raw)
                    net = _weight(physical.weight_netto, "weight_netto", positive=True) if physical else None
                    remaining = None
                    initial_weight_assumed = False
                    brand = str(raw.get("brand") or "").strip()
                    pending_only = physical is None
                    if tag and not rfid_issue and physical is None and loaded:
                        material = str(raw.get("material") or "").strip().upper()
                        color = str(raw.get("color_hex") or "").strip()
                        if (
                            material not in {"", "UNKNOWN", "N/A", "-"}
                            and raw.get("color_observed", True)
                            and re.fullmatch(r"#[0-9a-fA-F]{6}", color)
                        ):
                            try:
                                capacity = raw.get("weight_netto")
                                net = (_DEFAULT_RFID_CAPACITY_GRAMS if capacity is None
                                       else _weight(capacity, "weight_netto", positive=True))
                                measured = raw.get("remain_grams")
                                remaining = net if measured is None else _weight(measured, "remain_grams")
                                if remaining > net:
                                    raise ValueError("Remaining grams exceed physical spool capacity")
                            except ValueError:
                                rfid_issue = "invalid_weight"
                                net = remaining = None
                            else:
                                sub_brand = str(raw.get("sub_brand") or "").strip()
                                if not brand and not re.match(r"^bambu(?:\s|$)", sub_brand, re.I):
                                    brand = _UNKNOWN_RFID_BRAND
                                initial_weight_assumed = measured is None
                                pending_only = False
                        else:
                            rfid_issue = "insufficient_metadata"
                    elif (
                        physical is not None and tag is None and not rfid_issue and candidate_matches and update_weights
                        and percent is not None and physical.id not in (held_physical_ids or ())
                    ):
                        remaining = round(net * percent / 100, 2)
                    converted.append({
                        **raw, "unit_id": unit_id, "tray_id": tray_id,
                        "tag_uid": None if rfid_issue == "duplicate_uid" else tag,
                        "source_unit": "percent", "remain_percent": percent,
                        "weight_netto": net, "pending_only": pending_only, "brand": brand,
                        "rfid_issue": rfid_issue, "rfid_observation": observation,
                        "untagged_candidate_id": untagged_candidate_id if physical is None else None,
                        "manual_confirmation": bool(
                            same_resolution and previous.get("manual_confirmation")
                            and physical and pending.physical_spool_id == physical.id
                        ),
                        "initial_weight_assumed": initial_weight_assumed,
                        "physical_spool_id": physical.id if physical else None,
                        "remain": remaining,
                    })
                measured_ids = {
                    tray["physical_spool_id"] for tray in converted
                    if tray["remain"] is not None and tray["physical_spool_id"] is not None
                }
                deducted_ids = _job_deducted_physical_ids(session, measured_ids)
                for tray in converted:
                    if tray["physical_spool_id"] in deducted_ids:
                        tray["remain"] = None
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
                        spool_id: int | None = None) -> AmsPendingSpool:
        pending_id = _integer(pending_id, "pending_id", 1)
        if action not in {"later", "new", "existing"}:
            raise ValueError("Unsupported pending-spool action")
        if attributes is not None and not isinstance(attributes, dict):
            raise ValueError("Spool attributes must be an object")
        if action == "existing" and (physical_spool_id is None) == (spool_id is None):
            raise ValueError("Select exactly one of physical_spool_id or spool_id")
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
                    if action == "new" and tray.get("rfid_issue") == "untagged_binding_conflict":
                        raise ValueError("Select an existing spool for this RFID; the slot has a previously confirmed spool")
                    tag = _verified_rfid_tag(tray.get("tag_uid"))
                    rfid_derived = bool(tray.get("tag_uid") or tray.get("rfid_issue") not in {None, "identity_unobserved"})
                    legacy_catalog = action == "existing" and spool_id is not None
                    if legacy_catalog:
                        catalog = session.get(Spool, _integer(spool_id, "spool_id", 1))
                        if catalog is None:
                            raise ValueError("Catalog spool not found")
                        if catalog.is_archived:
                            raise ValueError("Cannot bind an archived catalog spool")
                        net = _weight(catalog.weight_netto, "catalog weight_netto", positive=True)
                        remaining = _weight(catalog.weight_remaining, "catalog remaining weight", positive=True)
                        if remaining > net:
                            raise ValueError("Catalog remaining weight exceeds one physical spool capacity")
                        if session.exec(select(PhysicalSpool.id).where(
                            PhysicalSpool.spool_id == catalog.id,
                        ).limit(1)).first() is not None:
                            raise ValueError("Catalog already has physical spools; select a physical_spool_id")
                        if tag and _spools_with_rfid(session, tag):
                            raise ValueError("RFID UID is already registered to another physical spool")
                        # Transfer the existing balance into the physical projection.
                        # The tray reading is not a weigh-in, and stock did not move.
                        physical = PhysicalSpool(
                            spool_id=catalog.id, tag_uid=tag, weight_netto=net, weight_remaining=remaining,
                        )
                        catalog.physical_count = 1
                        session.add_all([catalog, physical])
                        session.flush()
                    elif action == "existing":
                        physical_spool_id = _integer(physical_spool_id, "physical_spool_id", 1)
                        physical = session.get(PhysicalSpool, physical_spool_id)
                        if physical is None:
                            raise ValueError("Physical spool not found")
                        catalog = session.get(Spool, physical.spool_id)
                        if catalog.is_archived:
                            raise ValueError("Cannot bind an archived catalog spool")
                        if tag and _rfid_tag(physical.tag_uid) not in {None, _rfid_tag(tag)}:
                            raise ValueError("The selected physical spool has a different RFID UID")
                        if tag:
                            if any(other.id != physical.id for other in _spools_with_rfid(session, tag)):
                                raise ValueError("RFID UID is already registered to another physical spool")
                            physical.tag_uid = physical.tag_uid or _rfid_tag(tag)
                        if (
                            not rfid_derived and physical.tag_uid is None
                            and physical.id not in _held_physical_ids(session)
                            and not _job_deducted_physical_ids(session, {physical.id})
                        ):
                            if tray.get("source_unit") == "percent" and tray.get("remain_percent") is not None:
                                _set_weight(session, physical, round(physical.weight_netto * tray["remain_percent"] / 100, 2))
                            elif tray.get("source_unit") != "percent" and tray.get("remain") is not None:
                                _set_weight(session, physical, _weight(tray["remain"], "remain"))
                        session.add(physical)
                    else:
                        overrides = attributes or {}
                        if set(overrides) - set(SpoolCreate.model_fields):
                            raise ValueError("Unsupported spool attributes")
                        if not rfid_derived and tray.get("weight_netto") is None and "weight_netto" not in overrides:
                            raise ValueError("Nominal physical spool weight is required")
                        values = {**_catalog_attributes(tray), **overrides}
                        if not values["brand"] or not values["material"]:
                            raise ValueError("Spool brand and material are required")
                        initial_weight_assumed = False
                        if rfid_derived:
                            if values["weight_netto"] is None and "weight_netto" not in overrides:
                                values["weight_netto"] = _DEFAULT_RFID_CAPACITY_GRAMS
                            if "weight_remaining" not in overrides:
                                measured = tray.get("remain") if tray.get("source_unit") != "percent" else None
                                initial_weight_assumed = measured is None
                                values["weight_remaining"] = values["weight_netto"] if measured is None else measured
                        elif tray.get("source_unit") == "percent":
                            percent = tray.get("remain_percent")
                            if percent is None and "weight_remaining" not in overrides:
                                raise ValueError("Remaining weight is required when AMS percentage is unknown")
                            if percent is not None:
                                values.setdefault("weight_remaining", _weight(values["weight_netto"], "weight_netto", positive=True) * percent / 100)
                        else:
                            values.setdefault("weight_remaining", tray.get("remain"))
                            if values["weight_remaining"] is None:
                                raise ValueError("Remaining weight is required when AMS measurement is unknown")
                        validated = SpoolCreate.model_validate(values)
                        if validated.weight_remaining > validated.weight_netto:
                            raise ValueError("Remaining grams exceed physical spool capacity")
                        if tag and _spools_with_rfid(session, tag):
                            raise ValueError("RFID UID is already registered to another physical spool")
                        catalog = _catalog_for_spool(session, validated)
                        physical = PhysicalSpool(spool_id=catalog.id, tag_uid=tag, weight_netto=catalog.weight_netto,
                                                 weight_remaining=0)
                        session.add(physical)
                        session.flush()
                        _set_weight(session, physical, validated.weight_remaining,
                                    initial_weight_assumed=initial_weight_assumed)
                    _bind(session, pending.printer_id, tray, physical.id)
                    pending.status = "resolved"
                    pending.physical_spool_id = physical.id
                    pending.tray_json = json.dumps({**tray, "manual_confirmation": True})
                    session.add(pending)
                    if not legacy_catalog:
                        _aggregate(session, {physical.spool_id})
            session.commit()
            session.refresh(pending)
            return pending
        except Exception:
            session.rollback()
            raise
