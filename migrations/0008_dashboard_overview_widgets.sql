-- PrintPilot Studio — новые виджеты главного экрана.
--
-- Пресеты прогрева принтера и виджеты «Обзора»: принтеры, текущие печати,
-- расход филамента, «Внимание». Как и в 0006, таблица пересобирается ради
-- CHECK-ограничения; строки и идентификаторы переносятся без изменений.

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
        'printer_presets', 'fleet', 'active_jobs', 'filament_usage', 'attention'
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
