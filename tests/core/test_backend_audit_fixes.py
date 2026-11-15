import sqlite3

import pytest
from fastapi.testclient import TestClient

from print_pilot.app import app
from print_pilot.core.database import _migrate_tables
from print_pilot.core.models import NotificationSettings, Printer
from print_pilot.services import notification_service


def test_printer_api_accepts_key_but_never_returns_it(client: TestClient, session):
    create = client.post(
        "/api/v1/printers",
        json={
            "name": "Private Key Printer",
            "model": "Test",
            "connection_type": "offline",
            "api_key": "do-not-return-this",
        },
    )
    assert create.status_code == 201
    printer_id = create.json()["id"]
    assert "api_key" not in create.json()

    listed = client.get("/api/v1/printers")
    fetched = client.get(f"/api/v1/printers/{printer_id}")
    updated = client.patch(f"/api/v1/printers/{printer_id}", json={"api_key": "updated-secret"})
    synced = client.post(f"/api/v1/printers/{printer_id}/sync")

    for response in (listed, fetched, updated, synced):
        assert response.status_code == 200
        serialized = response.json()
        if isinstance(serialized, list):
            assert all("api_key" not in item for item in serialized)
        else:
            assert "api_key" not in serialized
    session.refresh(session.get(Printer, printer_id))
    assert session.get(Printer, printer_id).api_key == "updated-secret"


def test_app_does_not_emit_wildcard_credentialed_cors(client: TestClient):
    response = client.get("/api/v1/status", headers={"Origin": "https://untrusted.example"})
    assert response.status_code == 200
    assert "access-control-allow-origin" not in response.headers


def test_frontend_assets_are_revalidated_after_deploy(client: TestClient):
    for path in ("/", "/static/js/spools.js"):
        response = client.get(path)
        assert response.status_code == 200
        assert response.headers["cache-control"] == "no-cache"


def test_corrupt_notification_settings_are_reported(tmp_path, monkeypatch):
    settings_file = tmp_path / "notifications.json"
    settings_file.write_text("{", encoding="utf-8")
    monkeypatch.setattr(notification_service, "SETTINGS_FILE", settings_file)
    with pytest.raises(RuntimeError, match="Could not load notification settings"):
        notification_service.load_notification_settings()


def test_non_loopback_clients_are_rejected():
    with TestClient(app, client=("198.51.100.10", 12345)) as remote_client:
        response = remote_client.get("/api/v1/status")
    assert response.status_code == 403


def test_configured_reverse_proxy_can_access_application(monkeypatch):
    from print_pilot.config import settings

    monkeypatch.setattr(settings, "trusted_proxy_ips", ["172.31.240.2"])
    with TestClient(app, client=("172.31.240.2", 12345)) as proxy_client:
        response = proxy_client.get("/api/v1/status")
    assert response.status_code == 200


def test_database_migration_failure_is_reported():
    class Connection:
        def exec_driver_sql(self, statement):
            if statement.startswith("ALTER TABLE"):
                raise sqlite3.OperationalError("simulated denied schema change")
            return self

        def __enter__(self):
            return self

        def fetchall(self):
            return [(0, "id", "INTEGER", 0, None, 1)]

        def __exit__(self, *_args):
            pass

    class Engine:
        def begin(self):
            return Connection()

    with pytest.raises(RuntimeError, match="migration.*printer"):
        _migrate_tables(Engine())


def test_database_migration_adds_legacy_printer_columns():
    from sqlalchemy import create_engine

    engine = create_engine("sqlite:///:memory:")
    with engine.begin() as connection:
        connection.exec_driver_sql("CREATE TABLE printer (id INTEGER PRIMARY KEY)")
        connection.exec_driver_sql("CREATE TABLE spool (id INTEGER PRIMARY KEY)")

    _migrate_tables(engine)
    with engine.connect() as connection:
        printer_names = {
            row[1] for row in connection.exec_driver_sql("PRAGMA table_info(printer)")
        }
        spool_names = {row[1] for row in connection.exec_driver_sql("PRAGMA table_info(spool)")}
    engine.dispose()
    assert {"connection_type", "api_key", "last_seen"} <= printer_names
    assert "is_archived" in spool_names


def test_empty_database_does_not_get_demo_records_by_default(tmp_path, monkeypatch):
    from sqlalchemy import create_engine
    from sqlmodel import Session, select

    import print_pilot.core.database as database
    from print_pilot.core.models import Printer, Spool

    test_engine = create_engine(f"sqlite:///{tmp_path / 'empty.db'}")
    monkeypatch.setattr(database.settings, "seed_demo_data", False)

    database.init_db(test_engine)

    with Session(test_engine) as session:
        assert session.exec(select(Printer)).first() is None
        assert session.exec(select(Spool)).first() is None
    test_engine.dispose()


def test_print_completion_notification_escapes_user_controlled_html(monkeypatch):
    sent = []
    monkeypatch.setattr(
        notification_service,
        "send_telegram_notification",
        lambda _token, _chat_id, message: sent.append(message) or {"success": True},
    )
    settings = NotificationSettings(
        telegram_enabled=True,
        telegram_bot_token="token",
        telegram_chat_id="chat",
        webhook_enabled=False,
    )
    notification_service.notify_print_complete(
        {
            "job_name": '<b>job</b> & "quotes"',
            "printer_name": "<img src=x>",
            "print_duration_hours": 1,
            "weight_used_grams": 2,
            "cost_total": 3,
        },
        settings,
    )
    assert len(sent) == 1
    assert "&lt;b&gt;job&lt;/b&gt; &amp; &quot;quotes&quot;" in sent[0]
    assert "&lt;img src=x&gt;" in sent[0]
