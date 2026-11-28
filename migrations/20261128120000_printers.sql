CREATE TABLE printers (
    id TEXT PRIMARY KEY,
    serial TEXT NOT NULL UNIQUE,
    registration TEXT NOT NULL,
    secret_ref TEXT,
    tls_pin TEXT
);
