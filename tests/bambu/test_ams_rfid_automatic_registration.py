"""Regression coverage for automatic RFID discovery and AMS binding."""

import json
import tempfile
from pathlib import Path

import pytest
from sqlmodel import SQLModel, Session, create_engine, select

from print_pilot.core.models import (
    AmsPendingSpool,
    AmsSpoolBinding,
    PhysicalSpool,
    Printer,
    Spool,
)
from print_pilot.services.ams_sync_service import AmsSyncService
from print_pilot.services.bambu_client import parse_ams_trays


def bambu_rfid(slot: int = 0, *, uid: str = "92A8583200000100", **changes) -> dict:
    """Fields available in a real P1S AMS report; remain is a percent, not grams."""
    return {
        "unit_id": 0,
        "tray_id": slot,
        "tag_uid": uid,
        "state": "loaded",
        "identity_observed": True,
        "occupancy_confirmed": True,
        "material": "PETG",
        "sub_brand": "PETG Basic",
        "color_hex": "#ffffff",
        "color_observed": True,
        "remain": None,
        "remain_percent": 94,
        "source_unit": "percent",
        **changes,
    }


def bindings(session: Session, printer_id: int) -> list[AmsSpoolBinding]:
    return session.exec(select(AmsSpoolBinding).where(
        AmsSpoolBinding.printer_id == printer_id,
        AmsSpoolBinding.is_active.is_(True),
    )).all()


def matching_rfid_catalog(session: Session) -> Spool:
    catalog = Spool(
        brand="Не указан",
        series="PETG Basic",
        material="PETG",
        color_name="#ffffff",
        color_hex="#ffffff",
        weight_netto=1000,
        weight_remaining=1000,
    )
    session.add(catalog)
    session.commit()
    session.refresh(catalog)
    return catalog


def test_new_rfid_autoregisters_and_repeat_packets_do_not_duplicate(session, seed_data):
    printer = seed_data["printer"]

    AmsSyncService.sync_telemetry(session, printer.id, [bambu_rfid()])
    physical = session.exec(select(PhysicalSpool).where(
        PhysicalSpool.tag_uid == "92A8583200000100",
    )).one()
    catalog = session.get(Spool, physical.spool_id)

    assert catalog is not None
    assert physical.weight_netto == pytest.approx(1000)
    # The 94% AMS value is not a gram measurement; new spool starts at 1000g.
    assert physical.weight_remaining == pytest.approx(1000)
    assert catalog.weight_remaining == pytest.approx(1000)
    assert session.exec(select(AmsPendingSpool)).all() == []
    assert [(binding.tray_id, binding.physical_spool_id) for binding in bindings(session, printer.id)] == [
        (0, physical.id),
    ]

    AmsSyncService.sync_telemetry(session, printer.id, [bambu_rfid()])
    AmsSyncService.sync_telemetry(session, printer.id, [bambu_rfid()])

    assert len(session.exec(select(PhysicalSpool)).all()) == 1
    assert len(session.exec(select(Spool)).all()) == 2  # seeded catalog + one new type
    assert len(bindings(session, printer.id)) == 1
    assert physical.weight_remaining == pytest.approx(1000)


def test_known_rfid_move_reuses_physical_and_preserves_accounted_balance(session, seed_data):
    printer = seed_data["printer"]
    catalog = matching_rfid_catalog(session)
    physical = PhysicalSpool(
        spool_id=catalog.id,
        tag_uid="7CB0BF0700000100",
        weight_netto=1000,
        weight_remaining=437.25,
    )
    session.add(physical)
    session.commit()

    # A fresh high percent is stale inventory evidence, not a 980g measurement.
    AmsSyncService.sync_telemetry(session, printer.id, [bambu_rfid(uid=physical.tag_uid, remain_percent=98)])
    assert physical.weight_remaining == pytest.approx(437.25)

    AmsSyncService.sync_telemetry(session, printer.id, [
        {"unit_id": 0, "tray_id": 0, "state": "empty", "tag_uid": None,
         "occupancy_confirmed": True, "identity_observed": True, "remain": None},
        bambu_rfid(slot=2, uid=physical.tag_uid, remain_percent=98),
    ])

    active = bindings(session, printer.id)
    assert len(active) == 1
    assert (active[0].tray_id, active[0].physical_spool_id) == (2, physical.id)
    assert physical.weight_remaining == pytest.approx(437.25)
    assert len(session.exec(select(PhysicalSpool)).all()) == 1

    # Repeated reports after the move keep one binding and the same inventory balance.
    AmsSyncService.sync_telemetry(session, printer.id, [bambu_rfid(slot=2, uid=physical.tag_uid, remain_percent=98)])
    assert bindings(session, printer.id)[0].tray_id == 2
    assert physical.weight_remaining == pytest.approx(437.25)


def test_duplicate_rfid_in_two_slots_falls_back_without_duplicate_records(session, seed_data):
    printer = seed_data["printer"]
    catalog = matching_rfid_catalog(session)
    known = PhysicalSpool(
        spool_id=catalog.id,
        tag_uid="92A8583200000100",
        weight_netto=1000,
        weight_remaining=600,
    )
    session.add(known)
    session.commit()
    AmsSyncService.sync_telemetry(session, printer.id, [bambu_rfid()])
    before = bindings(session, printer.id)
    assert len(before) == 1 and before[0].physical_spool_id == known.id

    # One physical UID cannot occupy two loaded slots at once; preserve the known binding
    # and require manual resolution instead of binding a duplicate physical record.
    AmsSyncService.sync_telemetry(session, printer.id, [
        bambu_rfid(slot=0, uid=known.tag_uid),
        bambu_rfid(slot=1, uid=known.tag_uid),
    ])

    assert len(session.exec(select(PhysicalSpool)).all()) == 1
    active = bindings(session, printer.id)
    assert active == []
    pending_slots = {
        row.tray_id for row in session.exec(select(AmsPendingSpool).where(
            AmsPendingSpool.printer_id == printer.id,
            AmsPendingSpool.status == "pending",
        )).all()
    }
    assert {0, 1} <= pending_slots


@pytest.mark.parametrize("changes", [
    {"material": "", "sub_brand": "PETG Basic"},
    {"color_observed": False},
    {"tag_uid": None, "identity_observed": False, "occupancy_confirmed": True},
])
def test_rfid_with_insufficient_identity_or_characteristics_stays_pending(session, seed_data, changes):
    printer = seed_data["printer"]
    AmsSyncService.sync_telemetry(session, printer.id, [bambu_rfid(**changes)])

    pending = session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer.id,
        AmsPendingSpool.tray_id == 0,
    )).one()
    assert pending.status == "pending"
    assert session.exec(select(PhysicalSpool)).all() == []
    assert len(session.exec(select(Spool)).all()) == 1  # fixture only
    assert bindings(session, printer.id) == []


def test_occupied_slot_without_observed_identity_stays_manual(session, seed_data):
    printer = seed_data["printer"]
    AmsSyncService.sync_telemetry(session, printer.id, [bambu_rfid(
        tag_uid=None,
        identity_observed=False,
        occupancy_confirmed=True,
    )])

    pending = session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer.id,
        AmsPendingSpool.tray_id == 0,
        AmsPendingSpool.status == "pending",
    )).one()
    assert json.loads(pending.tray_json)["state"] == "loaded"
    assert session.exec(select(PhysicalSpool)).all() == []
    assert bindings(session, printer.id) == []


def test_numeric_json_rfid_is_not_stringified_into_trusted_uid(session, seed_data):
    printer = seed_data["printer"]
    parsed = parse_ams_trays({"ams": [{"id": "0", "tray": [{
        "id": "0",
        "tag_uid": 1234567890123456,
        "remain": "94",
        "tray_type": "PETG",
        "tray_sub_brands": "PETG Basic",
        "tray_color": "FFFFFFFF",
    }]}]})

    assert len(parsed) == 1
    assert parsed[0]["tag_uid"] is None
    AmsSyncService.sync_telemetry(session, printer.id, parsed)

    pending = session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer.id,
        AmsPendingSpool.tray_id == 0,
        AmsPendingSpool.status == "pending",
    )).one()
    assert json.loads(pending.tray_json)["tag_uid"] is None
    assert session.exec(select(PhysicalSpool)).all() == []
    assert bindings(session, printer.id) == []


def test_malformed_uid_is_never_persisted_by_manual_registration_or_replay(session, seed_data):
    printer = seed_data["printer"]
    malformed = "RFID-UNKNOWN-123"
    AmsSyncService.sync_telemetry(session, printer.id, [bambu_rfid(uid=malformed)])

    pending = session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer.id,
        AmsPendingSpool.tray_id == 0,
        AmsPendingSpool.status == "pending",
    )).one()
    pending_data = json.loads(pending.tray_json)
    assert pending_data["rfid_issue"] == "invalid_uid"
    assert pending_data["tag_uid"] is None

    AmsSyncService.resolve_pending(session, pending.id, "new", attributes={
        "brand": "Не указан",
        "series": "PETG Basic",
        "material": "PETG",
        "color_name": "#ffffff",
        "color_hex": "#ffffff",
        "weight_netto": 1000,
        "weight_remaining": 1000,
    })
    physical = session.exec(select(PhysicalSpool)).one()
    assert physical.tag_uid is None
    catalog = session.get(Spool, physical.spool_id)
    # User edits catalog metadata after confirmation; the same malformed MQTT identity
    # must remain attached to the resolved decision instead of prompting/creating again.
    catalog.color_name = "Edited color"
    catalog.color_hex = "#123456"
    session.add(catalog)
    session.commit()
    catalog_balance = catalog.weight_remaining

    # An exact replay at the manually resolved slot preserves the untagged record.
    AmsSyncService.sync_telemetry(session, printer.id, [bambu_rfid(uid=malformed)])
    replay = session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer.id,
        AmsPendingSpool.tray_id == 0,
    )).one()
    assert replay.status == "resolved"
    assert replay.physical_spool_id == physical.id
    assert json.loads(replay.tray_json)["tag_uid"] is None
    assert physical.tag_uid is None
    assert physical.weight_remaining == pytest.approx(1000)
    assert catalog.weight_remaining == pytest.approx(catalog_balance)

    # Resubmitting the resolution is idempotent and cannot add another 1000g instance.
    AmsSyncService.resolve_pending(session, pending.id, "new", attributes={
        "brand": "Не указан", "series": "PETG Basic", "material": "PETG",
        "color_name": "#ffffff", "color_hex": "#ffffff",
        "weight_netto": 1000, "weight_remaining": 1000,
    })
    assert len(session.exec(select(PhysicalSpool)).all()) == 1
    assert len(session.exec(select(Spool)).all()) == 2
    assert physical.weight_remaining == pytest.approx(1000)
    assert catalog.weight_remaining == pytest.approx(catalog_balance)

    AmsSyncService.sync_telemetry(session, printer.id, [
        {"unit_id": 0, "tray_id": 0, "state": "empty", "tag_uid": None,
         "occupancy_confirmed": True, "identity_observed": True, "remain": None},
        bambu_rfid(slot=2, uid=malformed),
    ])
    moved_pending = session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer.id,
        AmsPendingSpool.tray_id == 2,
        AmsPendingSpool.status == "pending",
    )).one()
    assert json.loads(moved_pending.tray_json)["tag_uid"] is None
    assert physical.tag_uid is None
    assert len(session.exec(select(PhysicalSpool)).all()) == 1
    assert bindings(session, printer.id) == []


def test_manual_no_rfid_replay_then_late_uid_requires_existing_without_duplicate(session, seed_data):
    printer = seed_data["printer"]
    unknown_identity = bambu_rfid(
        tag_uid=None, identity_observed=False, occupancy_confirmed=True,
    )
    AmsSyncService.sync_telemetry(session, printer.id, [unknown_identity])
    pending = session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer.id,
        AmsPendingSpool.tray_id == 0,
        AmsPendingSpool.status == "pending",
    )).one()
    AmsSyncService.resolve_pending(session, pending.id, "new", attributes={
        "brand": "Не указан", "series": "PETG Basic", "material": "PETG",
        "color_name": "#ffffff", "color_hex": "#ffffff",
        "weight_netto": 1000, "weight_remaining": 620,
    })
    physical = session.exec(select(PhysicalSpool)).one()
    catalog = session.get(Spool, physical.spool_id)
    # Catalog edits must not make a previously confirmed slot look like a new spool.
    catalog.color_name = "Edited color"
    catalog.color_hex = "#123456"
    session.add(catalog)
    session.commit()
    assert physical.weight_remaining == pytest.approx(620)

    # Repeated occupied reports without an observed UID retain the manual decision.
    AmsSyncService.sync_telemetry(session, printer.id, [unknown_identity])
    replay = session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer.id,
        AmsPendingSpool.tray_id == 0,
    )).one()
    assert replay.status == "resolved"
    assert replay.physical_spool_id == physical.id
    assert len(session.exec(select(PhysicalSpool)).all()) == 1
    assert physical.weight_remaining == pytest.approx(620)

    # An unconfirmed empty-looking snapshot is not evidence that the slot was emptied.
    AmsSyncService.sync_telemetry(session, printer.id, [{
        "unit_id": 0, "tray_id": 0, "state": "empty", "tag_uid": None,
        "identity_observed": False, "occupancy_confirmed": False,
    }])
    session.refresh(replay)
    assert replay.status == "resolved"
    assert replay.physical_spool_id == physical.id
    assert physical.weight_remaining == pytest.approx(620)

    # A late valid UID is not guessed to identify the manually created spool.
    # It remains pending for Existing and cannot create a duplicate via New.
    uid = "7CB0BF0700000100"
    AmsSyncService.sync_telemetry(session, printer.id, [bambu_rfid(uid=uid)])
    late = session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer.id,
        AmsPendingSpool.tray_id == 0,
    )).one()
    assert late.status == "pending"
    assert json.loads(late.tray_json)["rfid_issue"] == "untagged_binding_conflict"
    with pytest.raises(ValueError, match="Select an existing spool"):
        AmsSyncService.resolve_pending(session, late.id, "new", attributes={
            "brand": "Не указан", "series": "PETG Basic", "material": "PETG",
            "color_name": "#ffffff", "color_hex": "#ffffff", "weight_netto": 1000,
        })
    assert len(session.exec(select(PhysicalSpool)).all()) == 1
    assert physical.tag_uid is None
    assert physical.weight_remaining == pytest.approx(620)
    assert catalog.weight_remaining == pytest.approx(620)

    AmsSyncService.resolve_pending(session, late.id, "existing", physical_spool_id=physical.id)
    session.refresh(physical)
    assert late.status == "resolved"
    assert physical.tag_uid == uid
    assert physical.weight_remaining == pytest.approx(620)
    assert catalog.weight_remaining == pytest.approx(620)
    assert len(session.exec(select(PhysicalSpool)).all()) == 1


def test_new_rfid_uses_matching_existing_catalog_position(session, seed_data):
    printer = seed_data["printer"]
    catalog = matching_rfid_catalog(session)
    catalog.weight_remaining = 0
    session.add(PhysicalSpool(
        spool_id=catalog.id,
        tag_uid="A2B3C4D5E6F70818",
        weight_netto=1000,
        weight_remaining=0,
        is_archived=True,
    ))
    session.commit()

    uid = "A2B3C4D5E6F70819"
    AmsSyncService.sync_telemetry(session, printer.id, [bambu_rfid(uid=uid)])

    physical = session.exec(select(PhysicalSpool).where(PhysicalSpool.tag_uid == uid)).one()
    session.refresh(catalog)
    assert physical.spool_id == catalog.id
    assert physical.weight_remaining == pytest.approx(1000)
    assert catalog.physical_count == 1
    assert catalog.weight_remaining == pytest.approx(1000)
    assert len(session.exec(select(PhysicalSpool)).all()) == 2
    assert session.exec(select(AmsPendingSpool).where(AmsPendingSpool.status == "pending")).all() == []


def test_manual_rfid_confirmation_without_gram_measurement_starts_at_1000g(session, seed_data):
    printer = seed_data["printer"]
    uid = "92A8583200000100"
    AmsSyncService.sync_trays(session, printer.id, [{
        **bambu_rfid(uid=uid),
        "pending_only": True,
        "weight_netto": None,
        "remain": None,
    }])
    pending = session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer.id,
        AmsPendingSpool.tray_id == 0,
        AmsPendingSpool.status == "pending",
    )).one()

    AmsSyncService.resolve_pending(session, pending.id, "new", attributes={
        "brand": "Не указан",
        "series": "PETG Basic",
        "material": "PETG",
        "color_name": "#ffffff",
        "color_hex": "#ffffff",
        "weight_netto": 1000,
        # Deliberately no weight_remaining: 94% is not a gram measurement.
    })

    physical = session.exec(select(PhysicalSpool)).one()
    catalog = session.get(Spool, physical.spool_id)
    assert physical.tag_uid == uid
    assert physical.weight_netto == pytest.approx(1000)
    assert physical.weight_remaining == pytest.approx(1000)
    assert catalog.weight_remaining == pytest.approx(1000)
    assert session.exec(select(PhysicalSpool)).all() == [physical]


def test_valid_rfid_conflict_with_bound_untagged_spool_resolves_existing_without_duplication(session, seed_data):
    printer = seed_data["printer"]
    catalog = matching_rfid_catalog(session)
    catalog.weight_remaining = 437.25
    physical = PhysicalSpool(
        spool_id=catalog.id,
        tag_uid=None,
        weight_netto=1000,
        weight_remaining=437.25,
    )
    session.add(physical)
    session.commit()
    session.add(AmsSpoolBinding(
        printer_id=printer.id,
        physical_spool_id=physical.id,
        unit_id=0,
        tray_id=0,
        is_active=True,
    ))
    session.commit()

    uid = "7CB0BF0700000100"
    AmsSyncService.sync_telemetry(session, printer.id, [bambu_rfid(uid=uid, remain_percent=94)])
    pending = session.exec(select(AmsPendingSpool).where(
        AmsPendingSpool.printer_id == printer.id,
        AmsPendingSpool.tray_id == 0,
        AmsPendingSpool.status == "pending",
    )).one()
    assert json.loads(pending.tray_json)["rfid_issue"] == "untagged_binding_conflict"
    assert physical.tag_uid is None
    assert physical.weight_remaining == pytest.approx(437.25)
    assert len(session.exec(select(PhysicalSpool)).all()) == 1

    # Existing action explicitly assigns the newly observed UID to that same instance.
    AmsSyncService.resolve_pending(
        session, pending.id, "existing", physical_spool_id=physical.id,
    )
    session.refresh(physical)
    session.refresh(catalog)
    active = bindings(session, printer.id)
    assert len(active) == 1
    assert active[0].physical_spool_id == physical.id
    assert physical.tag_uid == uid
    assert physical.weight_remaining == pytest.approx(437.25)
    assert catalog.weight_remaining == pytest.approx(437.25)
    assert len(session.exec(select(PhysicalSpool)).all()) == 1


def test_new_rfid_registration_survives_database_restart():
    data_dir = Path(__file__).resolve().parents[2] / "data"
    with tempfile.TemporaryDirectory(prefix="ams-rfid-restart-", dir=data_dir) as temp_dir:
        database = Path(temp_dir) / "rfid-restart.sqlite"
        url = f"sqlite:///{database.as_posix()}"
        engine = create_engine(url, connect_args={"check_same_thread": False})
        SQLModel.metadata.create_all(engine)
        with Session(engine) as session:
            printer = Printer(name="RFID restart fixture", model="P1S")
            session.add(printer)
            session.commit()
            printer_id = printer.id
            AmsSyncService.sync_telemetry(session, printer_id, [bambu_rfid()])
            physical = session.exec(select(PhysicalSpool)).one()
            physical_id, spool_id = physical.id, physical.spool_id
        engine.dispose()

        restarted = create_engine(url, connect_args={"check_same_thread": False})
        with Session(restarted) as session:
            physical = session.get(PhysicalSpool, physical_id)
            assert physical is not None
            assert physical.tag_uid == "92A8583200000100"
            assert physical.weight_netto == pytest.approx(1000)
            assert physical.weight_remaining == pytest.approx(1000)
            assert session.get(Spool, spool_id) is not None
            active = bindings(session, printer_id)
            assert len(active) == 1
            assert active[0].physical_spool_id == physical_id
        restarted.dispose()
