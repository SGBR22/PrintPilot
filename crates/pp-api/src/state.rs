//! Разделяемое состояние HTTP-слоя.

use std::sync::Arc;

use pp_service::{
    AmsSyncService, DashboardService, HistoryService, LabService, SettingsService, SpoolService,
    SystemService,
};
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
    /// Синхронизация AMS со складом катушек.
    pub ams_sync: AmsSyncService,
    /// Лаборатория: проекты, заметки, эксперименты.
    pub lab: LabService,
    /// История печати.
    pub history: HistoryService,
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
    /// Приём печати из Bambu Studio.
    pub bridge: Option<pp_service::BridgeService>,
    /// Встроенный ИИ-помощник.
    pub assistant: Option<pp_service::assistant::AssistantService>,
    /// Подключение телефонов.
    pub mobile: Option<pp_service::MobileService>,
    /// Номера версий разделов для живого обновления экранов.
    pub changes: pp_service::ChangeFeed,
    /// Измеритель нагрузки программы на компьютер.
    pub load: pp_service::LoadMeter,
    /// Сценарий авторизации Bambu Cloud.
    pub cloud_login: Option<Arc<pp_service::printer_cloud::CloudLogin>>,
}

impl ApiState {
    /// Создаёт состояние API.
    #[must_use]
    // Каждое поле — отдельный сервис ядра; группировать их в структуру ради
    // счётчика аргументов значит лишь переименовать то же самое.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        settings: SettingsService,
        spools: SpoolService,
        dashboard: DashboardService,
        system: SystemService,
        ams_sync: AmsSyncService,
        lab: LabService,
        history: HistoryService,
        session_token: impl Into<Arc<str>>,
        shutdown: CancellationToken,
    ) -> Self {
        Self {
            settings,
            spools,
            dashboard,
            system,
            ams_sync,
            lab,
            history,
            session_token: session_token.into(),
            shutdown,
            printers: None,
            bridge: None,
            assistant: None,
            mobile: None,
            changes: pp_service::ChangeFeed::default(),
            load: pp_service::LoadMeter::default(),
            cloud_login: None,
        }
    }
}
