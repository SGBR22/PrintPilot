-- PrintPilot Studio — история печати и виджет «История печати».
--
-- История переживает удаление принтера и катушки: ссылки обнуляются, а имя
-- принтера, материал и цвет хранятся копией. Остаток катушек эти таблицы не
-- меняют: со склада по-прежнему списывает только AMS.
--
-- Откат до 0.7.2 (при закрытом приложении и с копией базы), вместе с 0011:
--   DROP TABLE print_job_filaments;
--   DROP TABLE print_jobs;
--   DROP TABLE ams_slots;
--   DELETE FROM dashboard_widgets WHERE kind = 'print_history';
--   DELETE FROM app_settings WHERE key = 'theme_effects';
--   DELETE FROM _sqlx_migrations WHERE version IN (11, 12);
-- Остальные данные от этих таблиц не зависят.

CREATE TABLE IF NOT EXISTS print_jobs (
    id              TEXT PRIMARY KEY NOT NULL,
    printer_id      TEXT REFERENCES printers (id) ON DELETE SET NULL,
    printer_name    TEXT NOT NULL,
    -- Ключ записи Moonraker; по нему повторный импорт не создаёт дублей.
    import_key      TEXT UNIQUE,
    name            TEXT,
    plate           INTEGER,
    result          TEXT NOT NULL,
    started_at      TEXT NOT NULL,
    finished_at     TEXT,
    duration_s      INTEGER NOT NULL DEFAULT 0,
    progress        INTEGER NOT NULL DEFAULT 0,
    filament_source TEXT,
    estimated       INTEGER NOT NULL DEFAULT 0,
    -- Служебное состояние записи идущего задания (JSON).
    tracking        TEXT NOT NULL DEFAULT '{}',

    CHECK (result IN ('running', 'finished', 'failed', 'cancelled', 'unknown')),
    CHECK (filament_source IS NULL OR filament_source IN ('slicer', 'ams', 'moonraker')),
    CHECK (progress BETWEEN 0 AND 100),
    CHECK (json_valid(tracking))
);

CREATE INDEX IF NOT EXISTS idx_print_jobs_started ON print_jobs (started_at DESC);
CREATE INDEX IF NOT EXISTS idx_print_jobs_printer ON print_jobs (printer_id, started_at DESC);

CREATE TABLE IF NOT EXISTS print_job_filaments (
    job_id    TEXT    NOT NULL REFERENCES print_jobs (id) ON DELETE CASCADE,
    position  INTEGER NOT NULL,
    spool_id  TEXT    REFERENCES spools (id) ON DELETE SET NULL,
    material  TEXT,
    color_hex TEXT,
    grams     REAL,
    meters    REAL,

    PRIMARY KEY (job_id, position)
);

DROP INDEX IF EXISTS idx_dashboard_widgets_profile;

ALTER TABLE dashboard_widgets RENAME TO dashboard_widgets_legacy;

CREATE TABLE dashboard_widgets (
    id           TEXT    PRIMARY KEY NOT NULL,
    profile_id   TEXT    NOT NULL REFERENCES dashboard_profiles (id) ON DELETE CASCADE,
    kind         TEXT    NOT NULL,
    column_index INTEGER NOT NULL,
    row_index    INTEGER NOT NULL,
    width        INTEGER NOT NULL,
    height       INTEGER NOT NULL,
    hidden       INTEGER NOT NULL DEFAULT 0,
    settings     TEXT    NOT NULL DEFAULT '{}',

    CHECK (kind IN (
        'stock_summary', 'spool_detail', 'low_stock', 'material_breakdown', 'quick_actions',
        'printer_job', 'printer_temperatures', 'printer_ams', 'printer_camera', 'printer_chart',
        'printer_controls', 'printer_fans', 'printer_lights', 'printer_macros', 'printer_info',
        'printer_presets', 'fleet', 'active_jobs', 'filament_usage', 'attention',
        'print_history'
    )),
    CHECK (column_index >= 0 AND column_index < 12),
    CHECK (row_index >= 0),
    CHECK (width >= 1 AND width <= 12),
    CHECK (height >= 1),
    CHECK (hidden IN (0, 1))
);

INSERT INTO dashboard_widgets
    (id, profile_id, kind, column_index, row_index, width, height, hidden, settings)
SELECT id, profile_id, kind, column_index, row_index, width, height, hidden, settings
FROM dashboard_widgets_legacy;

DROP TABLE dashboard_widgets_legacy;

CREATE INDEX IF NOT EXISTS idx_dashboard_widgets_profile
    ON dashboard_widgets (profile_id, row_index, column_index);
