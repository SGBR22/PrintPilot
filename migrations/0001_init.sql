-- PrintPilot Studio — начальная схема ядра.
-- Схема намеренно минимальна: настройки, метаданные установки и журнал событий ядра.
-- Новые предметные таблицы (принтеры, материалы, задания) добавляются отдельными
-- миграциями 0002+ без изменения этой.

CREATE TABLE IF NOT EXISTS app_meta (
    key        TEXT PRIMARY KEY NOT NULL,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS app_settings (
    key        TEXT PRIMARY KEY NOT NULL,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS app_events (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    level      TEXT NOT NULL,
    kind       TEXT NOT NULL,
    message    TEXT NOT NULL,
    payload    TEXT,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_app_events_created_at ON app_events (created_at DESC);
