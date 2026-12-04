-- PrintPilot Studio — связка слотов AMS с катушками склада.
--
-- Каждая строка связывает конкретный слот AMS конкретного принтера с одной
-- физической катушкой склада. Слот — естественный ключ дедупликации: одна и
-- та же физическая катушка не может числиться дважды (UNIQUE по spool_id),
-- а два слота с одинаковым материалом и цветом — это легально разные
-- катушки. Ограничения продублированы намеренно: некорректная строка не
-- должна попасть в базу ни через какой клиент.

CREATE TABLE IF NOT EXISTS ams_spool_links (
    printer_id  TEXT    NOT NULL REFERENCES printers(id) ON DELETE CASCADE,
    ams_unit    INTEGER NOT NULL,
    slot        INTEGER NOT NULL,
    spool_id    TEXT    NOT NULL REFERENCES spools(id) ON DELETE CASCADE,
    linked_at   TEXT    NOT NULL,
    updated_at  TEXT    NOT NULL,

    PRIMARY KEY (printer_id, ams_unit, slot),
    UNIQUE (spool_id)
);

CREATE INDEX IF NOT EXISTS idx_ams_spool_links_spool ON ams_spool_links (spool_id);
