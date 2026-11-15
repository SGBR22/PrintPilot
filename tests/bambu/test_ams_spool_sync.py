import pytest
from sqlmodel import Session, select

from print_pilot.core.models import (
    AmsPendingSpool,
    AmsSpoolBinding,
    PhysicalSpool,
    Printer,
    Spool,
)
from print_pilot.services.ams_sync_service import AmsSyncService


@pytest.fixture
def printer(session: Session) -> Printer:
    printer = Printer(name="Bambu P1S", model="P1S", connection_type="bambu_local")
    session.add(printer)
    session.commit()
    session.refresh(printer)
    return printer


def make_tray(
    tray_id: int = 0,
    *,
    unit_id: int = 0,
    tag_uid: str | None = "RFID-001",
    remain: float = 1000.0,
    state: str = "loaded",
    material: str = "PLA",
    color_hex: str = "#112233",
    sub_brand: str = "Bambu PLA Basic",
) -> dict:
    return {
        "unit_id": unit_id,
        "tray_id": tray_id,
        "slot_label": f"{unit_id}:{tray_id}",
        "material": material,
        "color_hex": color_hex,
        "tag_uid": tag_uid,
        "remain": remain,
        "state": state,
        "sub_brand": sub_brand,
    }


def all_rows(session: Session, model) -> list:
    return list(session.exec(select(model)).all())


def active_binding(session: Session, printer_id: int) -> AmsSpoolBinding | None:
    return session.exec(
        select(AmsSpoolBinding).where(
            AmsSpoolBinding.printer_id == printer_id,
            AmsSpoolBinding.is_active.is_(True),
        )
    ).one_or_none()


def test_new_rfid_creates_catalog_and_physical_spool_and_is_restart_idempotent(
    session: Session, printer: Printer
):
    tray = make_tray()

    AmsSyncService.sync_trays(session, printer.id, [tray])
    # A second call with a fresh ORM state represents an application restart/re-sync.
    session.expire_all()
    AmsSyncService.sync_trays(session, printer.id, [tray])

    catalogs = all_rows(session, Spool)
    physicals = all_rows(session, PhysicalSpool)
    bindings = all_rows(session, AmsSpoolBinding)
    assert len(catalogs) == 1
    assert len(physicals) == 1
    assert len(bindings) == 1
    assert physicals[0].tag_uid == "RFID-001"
    assert physicals[0].spool_id == catalogs[0].id
    assert physicals[0].weight_remaining == pytest.approx(1000.0)
    assert bindings[0].physical_spool_id == physicals[0].id
    assert bindings[0].is_active is True


def test_moving_rfid_to_another_slot_preserves_physical_spool(
    session: Session, printer: Printer
):
    AmsSyncService.sync_trays(session, printer.id, [make_tray(tray_id=0)])
    physical_id = all_rows(session, PhysicalSpool)[0].id

    AmsSyncService.sync_trays(session, printer.id, [make_tray(tray_id=2)])

    physicals = all_rows(session, PhysicalSpool)
    assert len(physicals) == 1
    assert physicals[0].id == physical_id
    binding = active_binding(session, printer.id)
    assert binding is not None
    assert binding.physical_spool_id == physical_id
    assert (binding.unit_id, binding.tray_id) == (0, 2)


def test_duplicate_rfid_uses_one_catalog_spool_and_sums_physical_remainder(
    session: Session, printer: Printer
):
    AmsSyncService.sync_trays(
        session,
        printer.id,
        [make_tray(tray_id=0, remain=700), make_tray(tray_id=1, tag_uid="RFID-002", remain=450)],
    )

    catalogs = all_rows(session, Spool)
    physicals = all_rows(session, PhysicalSpool)
    assert len(catalogs) == 1
    assert len(physicals) == 2
    assert {physical.spool_id for physical in physicals} == {catalogs[0].id}
    assert catalogs[0].physical_count == 2
    assert catalogs[0].weight_remaining == pytest.approx(1150.0)


def test_no_rfid_pending_is_idempotent_and_later_hides_it(
    session: Session, printer: Printer
):
    tray = make_tray(tag_uid=None)

    AmsSyncService.sync_trays(session, printer.id, [tray])
    AmsSyncService.sync_trays(session, printer.id, [tray])

    pending = all_rows(session, AmsPendingSpool)
    assert len(pending) == 1
    assert pending[0].status == "pending"
    assert all_rows(session, PhysicalSpool) == []
    assert all_rows(session, Spool) == []

    AmsSyncService.resolve_pending(session, pending[0].id, "later")
    session.refresh(pending[0])
    assert pending[0].status == "later"
    assert all_rows(session, PhysicalSpool) == []
    assert all_rows(session, Spool) == []


def test_resolve_pending_new_creates_full_spool_with_requested_attributes(
    session: Session, printer: Printer
):
    AmsSyncService.sync_trays(session, printer.id, [make_tray(tag_uid=None)])
    pending = all_rows(session, AmsPendingSpool)[0]

    AmsSyncService.resolve_pending(
        session,
        pending.id,
        "new",
        attributes={
            "brand": "Bambu Lab",
            "material": "PETG",
            "color_name": "Signal Orange",
        },
    )

    catalogs = all_rows(session, Spool)
    physicals = all_rows(session, PhysicalSpool)
    assert len(catalogs) == 1
    assert len(physicals) == 1
    assert catalogs[0].brand == "Bambu Lab"
    assert catalogs[0].material == "PETG"
    assert catalogs[0].color_name == "Signal Orange"
    assert catalogs[0].weight_netto == pytest.approx(1000.0)
    assert catalogs[0].weight_remaining == pytest.approx(1000.0)
    assert physicals[0].spool_id == catalogs[0].id
    assert physicals[0].weight_remaining == pytest.approx(1000.0)
    session.refresh(pending)
    assert pending.status == "resolved"


def test_resolve_pending_existing_binds_without_creating_records(
    session: Session, printer: Printer
):
    catalog = Spool(
        brand="Existing",
        material="PLA",
        color_name="Gray",
        color_hex="#808080",
        weight_remaining=600.0,
    )
    session.add(catalog)
    session.commit()
    session.refresh(catalog)
    physical = PhysicalSpool(
        spool_id=catalog.id,
        tag_uid="EXISTING-RFID",
        weight_remaining=600.0,
    )
    session.add(physical)
    session.commit()
    session.refresh(physical)
    AmsSyncService.sync_trays(session, printer.id, [make_tray(tag_uid=None)])
    pending = all_rows(session, AmsPendingSpool)[0]

    AmsSyncService.resolve_pending(
        session, pending.id, "existing", physical_spool_id=physical.id
    )

    assert len(all_rows(session, Spool)) == 1
    assert len(all_rows(session, PhysicalSpool)) == 1
    binding = active_binding(session, printer.id)
    assert binding is not None
    assert binding.physical_spool_id == physical.id
    session.refresh(pending)
    assert pending.status == "resolved"


def test_empty_slot_deactivates_binding_without_deleting_spool(
    session: Session, printer: Printer
):
    AmsSyncService.sync_trays(session, printer.id, [make_tray()])
    physical_id = all_rows(session, PhysicalSpool)[0].id
    spool_id = all_rows(session, Spool)[0].id

    AmsSyncService.sync_trays(
        session,
        printer.id,
        [make_tray(tag_uid=None, remain=0, state="empty")],
    )

    assert active_binding(session, printer.id) is None
    bindings = all_rows(session, AmsSpoolBinding)
    assert len(bindings) == 1
    assert bindings[0].is_active is False
    assert session.get(PhysicalSpool, physical_id) is not None
    assert session.get(Spool, spool_id) is not None
    assert all_rows(session, AmsPendingSpool) == []


def test_remain_change_deducts_once_and_repeated_sync_does_not_deduct_again(
    session: Session, printer: Printer
):
    AmsSyncService.sync_trays(session, printer.id, [make_tray(remain=1000)])
    AmsSyncService.sync_trays(session, printer.id, [make_tray(remain=1000)])

    catalog = all_rows(session, Spool)[0]
    physical = all_rows(session, PhysicalSpool)[0]
    assert catalog.weight_remaining == pytest.approx(1000.0)
    assert physical.weight_remaining == pytest.approx(1000.0)

    AmsSyncService.sync_trays(session, printer.id, [make_tray(remain=825)])
    session.refresh(catalog)
    session.refresh(physical)
    assert catalog.weight_remaining == pytest.approx(825.0)
    assert physical.weight_remaining == pytest.approx(825.0)

    AmsSyncService.sync_trays(session, printer.id, [make_tray(remain=825)])
    session.refresh(catalog)
    session.refresh(physical)
    assert catalog.weight_remaining == pytest.approx(825.0)
    assert physical.weight_remaining == pytest.approx(825.0)
