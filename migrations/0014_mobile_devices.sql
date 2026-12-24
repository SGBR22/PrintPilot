-- PrintPilot Studio — телефоны, подключённые к этой программе.
--
-- Токен телефона в базе не хранится, только его SHA-256. Удаление строки
-- отзывает доступ. Существующие таблицы не меняются.
--
-- Откат до 0.8.1 (при закрытом приложении и с копией базы):
--   DROP TABLE mobile_devices;
--   DELETE FROM _sqlx_migrations WHERE version = 14;

CREATE TABLE mobile_devices (
    id           TEXT PRIMARY KEY,
    name         TEXT NOT NULL,
    token_hash   TEXT NOT NULL UNIQUE,
    created_at   TEXT NOT NULL,
    last_seen_at TEXT NOT NULL
);
