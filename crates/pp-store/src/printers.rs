//! Хранение регистраций оборудования.

use pp_domain::printers::Printer;
use sqlx::SqlitePool;

use crate::StoreError;

/// Регистрация и служебные ссылки для подключения.
#[derive(Debug, Clone)]
pub struct Registration {
    pub printer: Printer,
    pub secret_ref: Option<String>,
    pub tls_pin: Option<String>,
}

/// Загружает регистрации для восстановления подключений.
pub async fn list(pool: &SqlitePool) -> Result<Vec<Registration>, StoreError> {
    let rows: Vec<(String, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT registration, secret_ref, tls_pin FROM printers ORDER BY serial")
            .fetch_all(pool)
            .await?;
    rows.into_iter()
        .map(|(json, secret_ref, tls_pin)| {
            Ok(Registration {
                printer: serde_json::from_str(&json).map_err(invalid_json)?,
                secret_ref,
                tls_pin,
            })
        })
        .collect()
}

/// Создаёт или обновляет одну регистрацию.
pub async fn save(pool: &SqlitePool, row: &Registration) -> Result<(), StoreError> {
    let json = serde_json::to_string(&row.printer).map_err(invalid_json)?;
    sqlx::query(
        "INSERT INTO printers (id, serial, registration, secret_ref, tls_pin)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT(id) DO UPDATE SET serial=excluded.serial,
             registration=excluded.registration, secret_ref=excluded.secret_ref,
             tls_pin=excluded.tls_pin",
    )
    .bind(&row.printer.id)
    .bind(&row.printer.serial)
    .bind(json)
    .bind(&row.secret_ref)
    .bind(&row.tls_pin)
    .execute(pool)
    .await?;
    Ok(())
}

/// Удаляет регистрацию.
pub async fn remove(pool: &SqlitePool, id: &str) -> Result<(), StoreError> {
    sqlx::query("DELETE FROM printers WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

fn invalid_json(source: serde_json::Error) -> StoreError {
    StoreError::InvalidJson {
        key: "printer registration".into(),
        source,
    }
}
