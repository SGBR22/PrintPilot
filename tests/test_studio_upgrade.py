from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timedelta, timezone
from threading import Barrier
import json
import pytest
from sqlalchemy import func
from sqlmodel import Session, select, create_engine, SQLModel
from print_pilot.core.models import (Printer, Spool, PrintJob, PrintJobCreate, SpoolAllocation,
    StockMovement, MaintenanceEvent, SchemaVersion, MaintenanceTask)
from print_pilot.services.job_service import JobService
from print_pilot.services.slicer_parser import FilamentUsage, match_spools_to_slots


@pytest.fixture(autouse=True)
def temporary_preferences(tmp_path, monkeypatch):
    from print_pilot.services import settings_service, notification_service, backup_service
    monkeypatch.setattr(settings_service, 'SETTINGS_FILE', tmp_path / 'workshop.json')
    monkeypatch.setattr(notification_service, 'SETTINGS_FILE', tmp_path / 'notifications.json')
    monkeypatch.setattr(backup_service, 'BACKUP_DIR', tmp_path / 'backups')


@pytest.mark.parametrize('patch', [
    {'weight_remaining': -1}, {'cost_per_kg': -1}, {'diameter': 0},
    {'color_hex': 'red; background:url(x)'}, {'nozzle_temp_min': 280, 'nozzle_temp_max': 200},
    {'brand': ''}, {'weight_remaining': None}, {'weight_remaining': 'Infinity'}])
def test_invalid_spool_inputs(client, seed_data, patch):
    response = client.patch(f'/api/v1/spools/{seed_data["spool"].id}', json=patch)
    assert response.status_code == 422


def test_partial_update_validates_temperature_pair(client, seed_data):
    response = client.patch(f'/api/v1/spools/{seed_data["spool"].id}', json={'nozzle_temp_min': 300})
    assert response.status_code == 422
    assert client.get(f'/api/v1/spools/{seed_data["spool"].id}').json()['nozzle_temp_min'] == 200


def test_actual_connection_result_and_unsaved_config(client, seed_data, monkeypatch):
    import print_pilot.api.routes as routes
    printer = seed_data['printer']
    client.patch(f'/api/v1/printers/{printer.id}', json={'api_key': 'secret'})
    seen = []
    def poll(**kwargs):
        seen.append(kwargs)
        return {'online': True}
    monkeypatch.setattr(routes, 'poll_moonraker', poll)
    response = client.post(f'/api/v1/printers/{printer.id}/test-connection', json={
        'connection_type': 'moonraker', 'ip_address': 'printer.local', 'port': 7125})
    assert response.json()['connected'] is True
    assert seen[0]['host'] == 'printer.local'
    assert seen[0]['api_key'] == 'secret'
    saved = client.get(f'/api/v1/printers/{printer.id}').json()
    assert saved['connection_type'] == 'offline'
    assert 'api_key' not in saved


def test_stock_and_maintenance_history(client, seed_data):
    spool, task = seed_data['spool'], seed_data['task']
    response = client.patch(f'/api/v1/spools/{spool.id}', json={'weight_remaining': 700})
    assert response.status_code == 200
    history = client.get('/api/v1/history/stock').json()
    assert history[0]['delta_grams'] == -100
    assert history[0]['balance_grams'] == 700
    assert client.post(f'/api/v1/maintenance/{task.id}/complete').status_code == 200
    history = client.get('/api/v1/history/maintenance').json()
    assert history[0]['task_id'] == task.id
    assert history[0]['performed_hours'] == 100


def test_metrics_do_not_depend_on_task_read(client, session, seed_data):
    task = seed_data['task']
    task.interval_days = 1
    task.last_performed_date = datetime.now(timezone.utc)-timedelta(days=2)
    task.status = 'OK'
    session.add(task)
    archived = Spool(brand='Archive', material='PLA', color_name='Black', weight_remaining=900, is_archived=True)
    session.add(archived)
    session.commit()
    metrics = client.get('/api/v1/metrics').json()
    assert metrics['total_spools'] == 1
    assert metrics['total_filament_remaining_grams'] == 800
    assert metrics['maintenance_overdue'] == 1


def test_matching_reserves_stock_and_never_substitutes_material():
    spool = Spool(id=1,brand='Test',material='PLA',color_name='Black',weight_remaining=100)
    slots = [FilamentUsage(material_type='PLA',used_grams=80), FilamentUsage(material_type='PLA',used_grams=80), FilamentUsage(material_type='PETG',used_grams=1)]
    match_spools_to_slots(slots,[spool])
    assert [s.matched_spool_id for s in slots] == [1, None, None]


def test_server_cost_and_snapshot_rates(client, session, seed_data):
    assert client.post('/api/v1/settings/workshop',json={'currency':'RUB',
        'electricity_per_kwh':10,'power_watts':200,'machine_hourly_rate':30}).status_code == 200
    body = {'printer_id':seed_data['printer'].id,'print_duration_hours':2,
            'spool_allocations':[{'spool_id':seed_data['spool'].id,'grams_used':100}]}
    estimate = client.post('/api/v1/jobs/estimate',json=body).json()
    assert estimate['cost_filament'] == 2
    assert estimate['cost_machine'] == 60
    assert estimate['cost_electricity'] == 4
    saved = client.post('/api/v1/jobs', json={**body,'job_name':'Cost test','weight_used_grams':100,'cost_total':0.01})
    assert saved.status_code == 201
    assert saved.json()['cost_total'] == estimate['cost_total'] == 66
    assert json.loads(saved.json()['cost_settings_json'])['power_watts'] == 200
    assert client.get('/api/v1/history/stock').json()[0]['job_id'] == saved.json()['id']


def test_backup_round_trip_and_invalid_restore(client, session, seed_data, tmp_path):
    session.add(SchemaVersion(version=1)); session.commit()
    download = client.get('/api/v1/backup')
    assert download.status_code == 200
    assert download.json()['format'] == 'printpilot'
    client.patch(f'/api/v1/spools/{seed_data["spool"].id}',json={'weight_remaining':20})
    response = client.post('/api/v1/backup/restore', files={'file':('backup.json',download.content,'application/json')})
    assert response.status_code == 200, response.text
    assert client.get('/api/v1/spools').json()[0]['weight_remaining'] == 800
    assert list((tmp_path/'backups').glob('before-restore-*.json'))
    broken = download.json();broken['tables']['printjob']=[{'id':1,'printer_id':999,'spool_id':1,'job_name':'Broken','print_duration_hours':1,'weight_used_grams':1}]
    assert client.post('/api/v1/backup/restore',files={'file':('broken.json',json.dumps(broken),'application/json')}).status_code == 422
    assert client.get('/api/v1/spools').json()[0]['weight_remaining'] == 800


def test_concurrent_jobs_cannot_overdraw(tmp_path, monkeypatch):
    engine = create_engine(f'sqlite:///{tmp_path / "concurrent.db"}',connect_args={'check_same_thread':False})
    SQLModel.metadata.create_all(engine)
    with Session(engine) as session:
        session.add(Printer(name='Test',model='Test'))
        session.add(Spool(brand='Test',material='PLA',color_name='Black',weight_remaining=100))
        session.commit()
    barrier = Barrier(2)
    original = JobService.estimate_cost
    def estimate(*args,**kwargs):
        result=original(*args,**kwargs);barrier.wait(timeout=10);return result
    monkeypatch.setattr(JobService,'estimate_cost',estimate)
    def log(_):
        with Session(engine) as session:
            try:
                JobService.log_job(session,PrintJobCreate(printer_id=1,spool_id=1,job_name='Concurrent',print_duration_hours=1,weight_used_grams=80))
                return True
            except ValueError:
                return False
    with ThreadPoolExecutor(max_workers=2) as pool:
        assert sorted(pool.map(log,range(2))) == [False,True]
    with Session(engine) as session:
        assert session.get(Spool,1).weight_remaining == 20
        assert session.get(Printer,1).total_print_hours == 1
        assert session.exec(select(func.count()).select_from(PrintJob)).one() == 1
    engine.dispose()


def test_legacy_database_upgrade_is_backed_up(tmp_path):
    import sqlite3
    from print_pilot.core.database import init_db
    db = tmp_path / 'legacy.db'
    with sqlite3.connect(db) as connection:
        connection.execute('CREATE TABLE printer (id INTEGER PRIMARY KEY, name TEXT, model TEXT, kinematics TEXT, nozzle_diameter REAL, nozzle_material TEXT, total_print_hours REAL, created_at TIMESTAMP)')
        connection.execute("INSERT INTO printer VALUES (1,'Legacy','Old','CoreXY',0.4,'Steel',123,'2026-01-01 00:00:00')")
    engine=create_engine(f'sqlite:///{db}')
    init_db(engine)
    with Session(engine) as session:
        assert session.get(Printer,1).total_print_hours == 123
        assert session.get(SchemaVersion,1)
    assert len(list((tmp_path/'backups').glob('pre-studio-schema-*.db'))) == 1
    init_db(engine)
    assert len(list((tmp_path/'backups').glob('pre-studio-schema-*.db'))) == 1
    engine.dispose()


def test_future_schema_is_not_downgraded(tmp_path):
    from print_pilot.core.database import init_db
    engine=create_engine(f'sqlite:///{tmp_path / "future.db"}')
    SQLModel.metadata.create_all(engine)
    with Session(engine) as session:
        session.add(SchemaVersion(version=2));session.commit()
    with pytest.raises(RuntimeError,match='newer'):
        init_db(engine)
    engine.dispose()
