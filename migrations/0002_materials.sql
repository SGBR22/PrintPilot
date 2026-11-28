-- PrintPilot Studio — склад физических катушек филамента.
--
-- Каждая строка — одна физическая катушка со своим идентификатором (UUID v4),
-- даже если на складе лежат несколько одинаковых катушек. Номинальная масса
-- относится только к пластику: масса пустой катушки (тары) сюда не входит.
--
-- Ограничения продублированы CHECK-ами намеренно: пока схема существует,
-- некорректная строка не попадёт в базу ни через какой клиент.

CREATE TABLE IF NOT EXISTS spools (
    id                  TEXT    PRIMARY KEY NOT NULL,
    manufacturer        TEXT    NOT NULL,
    name                TEXT    NOT NULL,
    material            TEXT    NOT NULL,
    color_hex           TEXT    NOT NULL,
    color_name          TEXT,
    nominal_weight_g    INTEGER NOT NULL,
    remaining_weight_g  INTEGER NOT NULL,
    purchase_cost_minor INTEGER,
    purchase_currency   TEXT,
    note                TEXT,
    added_at            TEXT    NOT NULL,
    updated_at          TEXT    NOT NULL,

    CHECK (length(trim(manufacturer)) BETWEEN 1 AND 80),
    CHECK (length(trim(name)) BETWEEN 1 AND 120),
    CHECK (material IN ('pla', 'petg', 'abs', 'asa', 'tpu', 'pa', 'pc', 'hips', 'support', 'other')),
    -- Цвет хранится в нормализованном виде: #rrggbb в нижнем регистре.
    CHECK (color_hex LIKE '#%' AND length(color_hex) = 7 AND color_hex = lower(color_hex)),
    CHECK (color_name IS NULL OR length(trim(color_name)) BETWEEN 1 AND 40),
    CHECK (nominal_weight_g >= 50 AND nominal_weight_g <= 20000),
    CHECK (remaining_weight_g >= 0 AND remaining_weight_g <= nominal_weight_g),
    CHECK (purchase_cost_minor IS NULL OR (purchase_cost_minor >= 0 AND purchase_cost_minor <= 100000000)),
    -- Стоимость и валюта — либо обе, либо ни одной.
    CHECK ((purchase_cost_minor IS NULL) = (purchase_currency IS NULL)),
    CHECK (purchase_currency IS NULL OR purchase_currency IN ('rub', 'usd', 'eur')),
    CHECK (note IS NULL OR length(trim(note)) BETWEEN 1 AND 500)
);

CREATE INDEX IF NOT EXISTS idx_spools_material ON spools (material);
CREATE INDEX IF NOT EXISTS idx_spools_added_at ON spools (added_at DESC);
CREATE INDEX IF NOT EXISTS idx_spools_manufacturer ON spools (manufacturer);
