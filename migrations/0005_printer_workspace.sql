-- PrintPilot Studio — компоновка рабочего места принтера.
--
-- Раскладка хранится одним документом: интерфейс присылает готовый набор
-- виджетов, и «половина применилась» быть не может. Валидация документа
-- выполняется в доменном слое, ограничения здесь продублированы намеренно:
-- повреждённая запись не должна попасть в базу в обход ядра.

CREATE TABLE IF NOT EXISTS printer_workspace (
    singleton   INTEGER PRIMARY KEY NOT NULL,
    layout      TEXT NOT NULL,
    updated_at  TEXT NOT NULL,

    CHECK (singleton = 1),
    CHECK (json_valid(layout) AND length(layout) BETWEEN 2 AND 16384)
);
