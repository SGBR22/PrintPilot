-- PrintPilot Studio — память помощника и лаборатория (проекты, заметки, эксперименты).
--
-- Только новые таблицы: существующие не меняются. Ссылки на катушки и принтеры
-- обнуляются при их удалении (ON DELETE SET NULL), связи проекта с катушками
-- удаляются вместе с проектом или катушкой (CASCADE): удаление на складе
-- никогда не упирается в лабораторию.

CREATE TABLE IF NOT EXISTS assistant_memory (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    text       TEXT    NOT NULL UNIQUE CHECK (length(text) BETWEEN 1 AND 300),
    created_at TEXT    NOT NULL
);

CREATE TABLE IF NOT EXISTS lab_projects (
    id          TEXT PRIMARY KEY NOT NULL,
    name        TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 120),
    status      TEXT NOT NULL CHECK (status IN ('idea', 'active', 'done', 'archived')),
    description TEXT NOT NULL DEFAULT '' CHECK (length(description) <= 4000),
    due_date    TEXT,
    tags        TEXT NOT NULL DEFAULT '[]',
    files       TEXT NOT NULL DEFAULT '[]',
    created_at  TEXT NOT NULL,
    updated_at  TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS lab_project_spools (
    project_id TEXT NOT NULL REFERENCES lab_projects (id) ON DELETE CASCADE,
    spool_id   TEXT NOT NULL REFERENCES spools (id) ON DELETE CASCADE,
    PRIMARY KEY (project_id, spool_id)
);

CREATE INDEX IF NOT EXISTS idx_lab_project_spools_spool ON lab_project_spools (spool_id);

-- Заметка или запись эксперимента (kind). У эксперимента есть параметры
-- (JSON-объект «что меняли»), итог и оценка 1–5.
CREATE TABLE IF NOT EXISTS lab_notes (
    id         TEXT PRIMARY KEY NOT NULL,
    kind       TEXT NOT NULL CHECK (kind IN ('note', 'experiment')),
    title      TEXT NOT NULL CHECK (length(title) BETWEEN 1 AND 200),
    body       TEXT NOT NULL DEFAULT '' CHECK (length(body) <= 20000),
    tags       TEXT NOT NULL DEFAULT '[]',
    project_id TEXT REFERENCES lab_projects (id) ON DELETE SET NULL,
    printer_id TEXT REFERENCES printers (id) ON DELETE SET NULL,
    spool_id   TEXT REFERENCES spools (id) ON DELETE SET NULL,
    params     TEXT NOT NULL DEFAULT '{}',
    result     TEXT NOT NULL DEFAULT '' CHECK (length(result) <= 2000),
    rating     INTEGER CHECK (rating BETWEEN 1 AND 5),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_lab_notes_updated ON lab_notes (updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_lab_notes_project ON lab_notes (project_id);
CREATE INDEX IF NOT EXISTS idx_lab_notes_spool ON lab_notes (spool_id);
CREATE INDEX IF NOT EXISTS idx_lab_notes_printer ON lab_notes (printer_id);
