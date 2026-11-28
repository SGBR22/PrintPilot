//! Разделяемое состояние HTTP-слоя.

use std::sync::Arc;

use pp_service::{DashboardService, SettingsService, SpoolService, SystemService};
use tokio_util::sync::CancellationToken;

/// Состояние, доступное каждому обработчику.
#[derive(Debug, Clone)]
pub struct ApiState {
    /// Сервис настроек.
    pub settings: SettingsService,
    /// Сервис склада катушек.
    pub spools: SpoolService,
    /// Сервис рабочего пространства главной страницы.
    pub dashboard: DashboardService,
    /// Сервис диагностики ядра.
    pub system: SystemService,
    /// Токен текущей локальной сессии.
    ///
    /// Токен живёт только в памяти процесса и передаётся фронтенду через
    /// Tauri-команду `bootstrap_info`. Это не замена полноценной
    /// аутентификации: цель — не пустить к API другие локальные процессы.
    pub session_token: Arc<str>,
    /// Сигнал корректного завершения ядра.
    pub shutdown: CancellationToken,
    /// Подключения оборудования.
    pub printers: Option<pp_service::printers::PrinterService>,
    /// Сценарий авторизации Bambu Cloud.
    pub cloud_login: Option<Arc<pp_service::printer_cloud::CloudLogin>>,
}

impl ApiState {
    /// Создаёт состояние API.
    #[must_use]
    pub fn new(
        settings: SettingsService,
        spools: SpoolService,
        dashboard: DashboardService,
        system: SystemService,
        session_token: impl Into<Arc<str>>,
        shutdown: CancellationToken,
    ) -> Self {
        Self {
            settings,
            spools,
            dashboard,
            system,
            session_token: session_token.into(),
            shutdown,
            printers: None,
            cloud_login: None,
        }
    }
}
