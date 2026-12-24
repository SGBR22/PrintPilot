-- PrintPilot Studio — содержание проекта лаборатории: папка на диске, шаги
-- сборки, провода, детали и роли файлов (JSON, структура `ProjectDetails`).
--
-- Прежние проекты получают пустое содержание, остальные поля не меняются.
--
-- Откат до 0.7.2 (при закрытом приложении и с копией базы), перед откатом 0012:
--   ALTER TABLE lab_projects DROP COLUMN details;
--   DELETE FROM _sqlx_migrations WHERE version = 13;

ALTER TABLE lab_projects ADD COLUMN details TEXT NOT NULL DEFAULT '{}';
