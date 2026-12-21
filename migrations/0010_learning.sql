-- PrintPilot Studio — самообучение помощника.
--
-- Только добавления: у фактов появляются источник и оценка, у помощника —
-- опыт: вопрос, что он сделал, как это оценил пользователь и как было правильно.

ALTER TABLE assistant_memory ADD COLUMN learned INTEGER NOT NULL DEFAULT 0;
ALTER TABLE assistant_memory ADD COLUMN score   INTEGER NOT NULL DEFAULT 0;

CREATE TABLE IF NOT EXISTS assistant_episodes (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    question   TEXT    NOT NULL,
    tools      TEXT    NOT NULL DEFAULT '[]',
    answer     TEXT    NOT NULL,
    facts      TEXT    NOT NULL DEFAULT '[]',
    correction TEXT,
    score      INTEGER NOT NULL DEFAULT 0,
    created_at TEXT    NOT NULL
);
