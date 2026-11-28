-- PrintPilot Studio — персонализируемое рабочее пространство главной страницы.
--
-- Профиль — именованный набор виджетов. Положение виджета хранится в единицах
-- сетки (двенадцать колонок), а не в пикселях: размеры окна не влияют на
-- сохранённую компоновку, поэтому одна и та же раскладка корректно выглядит
-- и на ноутбуке, и на большом мониторе.
--
-- Активный профиль вынесен в отдельную таблицу-синглтон: ровно одна строка,
-- поэтому «двух активных профилей» не может быть даже при сбое записи.
-- Настройки виджета лежат в JSON: набор полей зависит от типа виджета и
-- проверяется доменным слоем, а не схемой.

CREATE TABLE IF NOT EXISTS dashboard_profiles (
    id         TEXT    PRIMARY KEY NOT NULL,
    name       TEXT    NOT NULL,
    position   INTEGER NOT NULL,
    created_at TEXT    NOT NULL,
    updated_at TEXT    NOT NULL,

    -- Пустое имя означает «имя по умолчанию»: интерфейс показывает его
    -- на языке пользователя и не хранит перевод в базе.
    CHECK (length(name) <= 40),
    CHECK (position >= 0)
);

CREATE TABLE IF NOT EXISTS dashboard_widgets (
    id           TEXT    PRIMARY KEY NOT NULL,
    profile_id   TEXT    NOT NULL REFERENCES dashboard_profiles (id) ON DELETE CASCADE,
    kind         TEXT    NOT NULL,
    column_index INTEGER NOT NULL,
    row_index    INTEGER NOT NULL,
    width        INTEGER NOT NULL,
    height       INTEGER NOT NULL,
    hidden       INTEGER NOT NULL DEFAULT 0,
    settings     TEXT    NOT NULL DEFAULT '{}',

    CHECK (kind IN ('stock_summary', 'spool_detail', 'low_stock', 'material_breakdown', 'quick_actions')),
    CHECK (column_index >= 0 AND column_index < 12),
    CHECK (row_index >= 0),
    CHECK (width >= 1 AND width <= 12),
    CHECK (height >= 1),
    CHECK (hidden IN (0, 1))
);

CREATE INDEX IF NOT EXISTS idx_dashboard_widgets_profile
    ON dashboard_widgets (profile_id, row_index, column_index);

CREATE TABLE IF NOT EXISTS dashboard_active (
    singleton  INTEGER PRIMARY KEY NOT NULL CHECK (singleton = 1),
    profile_id TEXT    NOT NULL REFERENCES dashboard_profiles (id) ON DELETE RESTRICT
);
