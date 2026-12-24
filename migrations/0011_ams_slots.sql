-- PrintPilot Studio — что стояло в слотах AMS при прошлом отчёте.
--
-- Только добавление таблицы. По ней ядро замечает смену катушки, даже если её
-- поменяли при закрытом приложении, и помнит ответ «Пропустить».

CREATE TABLE IF NOT EXISTS ams_slots (
    printer_id        TEXT    NOT NULL REFERENCES printers(id) ON DELETE CASCADE,
    ams_unit          INTEGER NOT NULL,
    slot              INTEGER NOT NULL,
    uuid              TEXT,
    material          TEXT,
    color_hex         TEXT,
    percent           INTEGER,
    present           INTEGER NOT NULL,
    pending           INTEGER NOT NULL DEFAULT 0,
    skipped           INTEGER NOT NULL DEFAULT 0,
    previous_spool_id TEXT    REFERENCES spools(id) ON DELETE SET NULL,

    PRIMARY KEY (printer_id, ams_unit, slot)
);
