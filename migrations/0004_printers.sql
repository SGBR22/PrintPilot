-- PrintPilot Studio — зарегистрированные принтеры и их подключения.
--
-- Секреты (access code для локальной сети и токен Bambu Cloud) в таблице не
-- хранятся: здесь только ссылка на запись системного хранилища (`secret_ref`).
-- Отпечаток TLS-сертификата локального принтера — публичные данные, он лежит
-- рядом со строкой регистрации.
--
-- Ограничения продублированы CHECK-ами намеренно: некорректная строка не
-- должна попасть в базу даже в обход сервисного слоя.

CREATE TABLE IF NOT EXISTS printers (
    id           TEXT PRIMARY KEY NOT NULL,
    serial       TEXT NOT NULL UNIQUE,
    registration TEXT NOT NULL,
    secret_ref   TEXT,
    tls_pin      TEXT,

    CHECK (length(trim(serial)) BETWEEN 1 AND 64),
    CHECK (serial NOT GLOB '*[^A-Z0-9]*'),
    CHECK (json_valid(registration) AND length(registration) BETWEEN 2 AND 4096),
    CHECK (secret_ref IS NULL OR length(trim(secret_ref)) BETWEEN 1 AND 128),
    -- Отпечаток SHA-256 в нижнем регистре, ровно 64 шестнадцатеричных символа.
    CHECK (tls_pin IS NULL OR (length(tls_pin) = 64 AND tls_pin NOT GLOB '*[^0-9a-f]*'))
);
