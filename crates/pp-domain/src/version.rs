//! Значения версий и идентификаторов ядра.

/// Отображаемое имя продукта.
pub const APP_NAME: &str = "PrintPilot Studio";

/// Версия крейтов рабочего пространства.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Версия HTTP API, входящая в префикс маршрутов.
pub const API_VERSION: &str = "v1";

/// Версия схемы настроек, которую понимает текущее ядро.
pub const SETTINGS_SCHEMA_VERSION: i64 = 1;

/// Целевая платформа сборки ядра в виде `os-arch` (для диагностики в UI).
#[must_use]
pub fn build_target() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}
