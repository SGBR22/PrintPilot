-- PrintPilot Studio — «живой проект»: план печати и связь печатей с проектами.
--
-- План (детали, пластины, комплекты) — JSON структуры `PrintPlan`. Связь
-- хранится отдельно от проекта: печать может закончиться, пока проект правят.
-- Удаление проекта оставляет запись без проекта, чтобы его печати сами не
-- перешли к другому; история печати от этой таблицы не зависит.
--
-- Откат до 0.9.0 (при закрытом приложении и с копией базы):
--   DROP TABLE lab_project_jobs;
--   ALTER TABLE lab_projects DROP COLUMN plan;
--   UPDATE lab_projects SET details = json_set(details, '$.parts', json((SELECT json_group_array(json(json_remove(value, '$.have_qty', '$.url'))) FROM json_each(lab_projects.details, '$.parts')))) WHERE json_type(details, '$.parts') = 'array';
--   DELETE FROM _sqlx_migrations WHERE version = 15;

ALTER TABLE lab_projects ADD COLUMN plan TEXT NOT NULL DEFAULT '{}';

CREATE TABLE lab_project_jobs (
    job_id     TEXT PRIMARY KEY NOT NULL REFERENCES print_jobs (id) ON DELETE CASCADE,
    project_id TEXT REFERENCES lab_projects (id) ON DELETE SET NULL,
    plate_id   TEXT,
    state      TEXT NOT NULL CHECK (state IN ('linked', 'nobody', 'ask')),
    auto       INTEGER NOT NULL CHECK (auto IN (0, 1)),
    contents   TEXT NOT NULL CHECK (json_valid(contents)),
    good       TEXT CHECK (good IS NULL OR json_valid(good)),
    updated_at TEXT NOT NULL
);

CREATE INDEX idx_lab_project_jobs_project ON lab_project_jobs (project_id);
