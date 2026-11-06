import pytest
from sqlmodel import Session
from fastapi.testclient import TestClient
from print_pilot.services.spool_service import SpoolService
from print_pilot.core.models import SpoolCreate, SpoolUpdate, Spool


def test_spool_crud_service(session: Session):
    # 1. Create spool
    data = SpoolCreate(
        brand="Prusament",
        material="PETG",
        color_name="Prusa Orange",
        color_hex="#f85a00",
        diameter=1.75,
        weight_netto=1000.0,
        spool_tare=210.0,
        weight_remaining=1000.0,
        cost_per_kg=29.90,
        nozzle_temp_min=240,
        nozzle_temp_max=260,
        bed_temp=85,
    )
    spool = SpoolService.create_spool(session, data)
    assert spool.id is not None
    assert spool.brand == "Prusament"
    assert spool.weight_remaining == 1000.0

    # 2. Get spool
    fetched = SpoolService.get_spool(session, spool.id)
    assert fetched is not None
    assert fetched.color_name == "Prusa Orange"

    # 3. Update spool
    updated = SpoolService.update_spool(
        session, spool.id, SpoolUpdate(weight_remaining=750.0, location="Drybox B")
    )
    assert updated.weight_remaining == 750.0
    assert updated.location == "Drybox B"

    # 4. List spools
    spools = SpoolService.list_spools(session, material="PETG")
    assert len(spools) == 1
    assert spools[0].id == spool.id

    # 5. Archive spool without destroying history
    assert SpoolService.delete_spool(session, spool.id) is True
    assert SpoolService.get_spool(session, spool.id).is_archived is True
    assert SpoolService.list_spools(session) == []
    assert SpoolService.list_spools(session, include_archived=True)[0].id == spool.id


def test_spool_remaining_check(session: Session):
    spool = SpoolService.create_spool(
        session,
        SpoolCreate(
            brand="Bambu",
            material="PLA",
            color_name="Jade White",
            weight_netto=1000.0,
            spool_tare=200.0,
            weight_remaining=150.0,
            cost_per_kg=25.0,
            nozzle_temp_min=210,
            nozzle_temp_max=230,
            bed_temp=60,
        ),
    )

    # Check sufficient
    res1 = SpoolService.check_remaining(session, spool.id, required_grams=100.0)
    assert res1["is_sufficient"] is True
    assert res1["shortfall_grams"] == 0.0
    assert res1["percentage_remaining"] == 15.0

    # Check insufficient
    res2 = SpoolService.check_remaining(session, spool.id, required_grams=250.0)
    assert res2["is_sufficient"] is False
    assert res2["shortfall_grams"] == 100.0


def test_spool_deduction_and_clamping(session: Session):
    spool = SpoolService.create_spool(
        session,
        SpoolCreate(
            brand="Polymaker",
            material="PolyLite PLA",
            color_name="Teal",
            weight_netto=1000.0,
            spool_tare=200.0,
            weight_remaining=120.0,
            cost_per_kg=22.0,
            nozzle_temp_min=200,
            nozzle_temp_max=220,
            bed_temp=60,
        ),
    )

    # Deduct valid amount
    spool = SpoolService.deduct_filament(session, spool.id, 50.0)
    assert spool.weight_remaining == 70.0

    # Overdraw must fail without silently losing accounting information.
    with pytest.raises(ValueError, match="Insufficient"):
        SpoolService.deduct_filament(session, spool.id, 100.0)
    assert spool.weight_remaining == 70.0

    # Negative deduction raises error
    with pytest.raises(ValueError):
        SpoolService.deduct_filament(session, spool.id, -10.0)


def test_spool_api_endpoints(client: TestClient, seed_data):
    spool_id = seed_data["spool"].id

    # GET /api/v1/spools
    resp = client.get("/api/v1/spools")
    assert resp.status_code == 200
    spools = resp.json()
    assert len(spools) >= 1

    # GET /api/v1/spools/{id}/check
    resp = client.get(f"/api/v1/spools/{spool_id}/check?required_grams=50.0")
    assert resp.status_code == 200
    assert resp.json()["is_sufficient"] is True

    # POST /api/v1/spools
    new_spool = {
        "brand": "Fiberlogy",
        "material": "ABS",
        "color_name": "Graphite",
        "color_hex": "#334155",
        "diameter": 1.75,
        "weight_netto": 850.0,
        "spool_tare": 220.0,
        "weight_remaining": 850.0,
        "cost_per_kg": 32.0,
        "nozzle_temp_min": 245,
        "nozzle_temp_max": 265,
        "bed_temp": 100,
    }
    create_resp = client.post("/api/v1/spools", json=new_spool)
    assert create_resp.status_code == 201
    created_id = create_resp.json()["id"]
    assert created_id is not None


def test_delete_spool_with_historical_job_archives_and_can_be_restored(
    client, session, seed_data
):
    from print_pilot.core.models import PrintJob

    spool = seed_data["spool"]
    job = PrintJob(
        printer_id=seed_data["printer"].id,
        spool_id=spool.id,
        job_name="Historical.gcode",
        print_duration_hours=1,
        weight_used_grams=20,
        cost_total=0.4,
    )
    session.add(job)
    session.commit()

    response = client.delete(f"/api/v1/spools/{spool.id}")
    assert response.status_code == 200
    assert response.json()["status"] == "archived"

    session.expire_all()
    assert session.get(Spool, spool.id).is_archived is True
    assert all(item["id"] != spool.id for item in client.get("/api/v1/spools").json())

    archived = client.get("/api/v1/spools?include_archived=true")
    assert archived.status_code == 200
    assert next(item for item in archived.json() if item["id"] == spool.id)["is_archived"]

    restored = client.post(f"/api/v1/spools/{spool.id}/restore")
    assert restored.status_code == 200
    assert restored.json()["is_archived"] is False
    assert any(item["id"] == spool.id for item in client.get("/api/v1/spools").json())


def test_delete_spool_with_allocation_only_history_archives_spool(client, session, seed_data):
    from print_pilot.core.models import PrintJob

    spool = seed_data["spool"]
    session.add(
        PrintJob(
            printer_id=seed_data["printer"].id,
            job_name="Multimaterial.gcode",
            print_duration_hours=1,
            weight_used_grams=20,
            cost_total=0.4,
            spool_allocations_json=f'[{{"spool_id": "{spool.id}", "grams_used": 20}}]',
        )
    )
    session.commit()

    response = client.delete(f"/api/v1/spools/{spool.id}")
    assert response.status_code == 200
    assert response.json()["status"] == "archived"


def test_archived_spool_cannot_be_used_for_new_print_job(session, seed_data):
    from print_pilot.core.models import PrintJobCreate
    from print_pilot.services.job_service import JobService

    spool = seed_data["spool"]
    spool.is_archived = True
    session.add(spool)
    session.commit()

    with pytest.raises(ValueError, match="archived"):
        JobService.create_job(
            session,
            PrintJobCreate(
                printer_id=seed_data["printer"].id,
                spool_id=spool.id,
                job_name="Archived spool.gcode",
                print_duration_hours=1,
                weight_used_grams=20,
            ),
        )
