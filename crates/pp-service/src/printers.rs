//! Регистрация оборудования и жизненный цикл подключений.
//!
//! Один сервис владеет всеми принтерами профиля: задачи опроса, актуальные
//! снимки, кэш кадров камеры и типизированные команды. Транспорты живут в
//! `printer_bambu` и `printer_klipper`; здесь только общий сценарий.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    net::IpAddr,
    sync::Arc,
    time::{Duration, Instant},
};

use chrono::Utc;
use pp_domain::{
    printer_workspace::PrinterWorkspace,
    printers::{
        ConnectionState, MOONRAKER_PORT, Printer, PrinterCapabilities, PrinterCommand,
        PrinterConnection, PrinterProtocol, PrinterSnapshot, Telemetry,
    },
};
use pp_store::{
    printers::{self as store, Registration},
    printers_workspace,
};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tokio::{
    sync::{Mutex, watch},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

use crate::{printer_bambu as bambu, printer_klipper as klipper};

/// Ошибки подключения и управления регистрациями.
#[derive(Debug, thiserror::Error)]
pub enum PrinterError {
    #[error("Некорректные параметры принтера")]
    Invalid,
    #[error("Принтер уже зарегистрирован")]
    Duplicate,
    #[error("Принтер не найден")]
    NotFound,
    #[error("Требуется проверить учётные данные или войти в Bambu Cloud")]
    Authentication,
    #[error("Не удалось проверить сертификат принтера")]
    Tls,
    #[error("Не удалось связаться с принтером или облаком")]
    Network,
    #[error("Принтер не прислал телеметрию вовремя")]
    Timeout,
    #[error("Системное хранилище учётных данных недоступно")]
    Vault,
    #[error("Принтер не поддерживает эту операцию")]
    Unsupported,
    #[error("Принтер занят: дождитесь окончания печати")]
    Busy,
    #[error("Камера доступна только в локальной сети принтера")]
    CameraOffline,
    #[error("Не удалось получить код доступа к камере: введите его в настройках принтера")]
    CameraCode,
    #[error("Сертификат камеры не подтверждён")]
    CameraTrust,
    #[error(transparent)]
    Store(#[from] pp_store::StoreError),
}

/// Входные параметры. Access Code используется только для Bambu LAN,
/// API key — только для Klipper, camera_access_code — для камеры облачного принтера.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrinterInput {
    pub name: String,
    pub serial: String,
    pub model: Option<String>,
    pub connection: PrinterConnection,
    pub access_code: Option<String>,
    pub tls_pin: Option<String>,
    #[serde(default)]
    pub api_key: Option<String>,
    /// Код доступа для камеры облачного принтера (необязательный).
    #[serde(default)]
    pub camera_access_code: Option<String>,
}

/// Код доступа к камере и подтверждённый отпечаток TLS.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct CameraSecret {
    #[serde(default)]
    code: String,
    #[serde(default)]
    pin: String,
}

#[derive(Debug)]
struct Job {
    stop: CancellationToken,
    task: JoinHandle<()>,
}

type Snapshots = BTreeMap<String, PrinterSnapshot>;

/// Кадр камеры и момент его получения.
type CachedFrame = (Instant, Vec<u8>);

/// Слот кэша кадра одного принтера.
type FrameSlot = Arc<Mutex<Option<CachedFrame>>>;

/// Сколько живёт кадр в кэше.
const FRAME_MAX_AGE: Duration = Duration::from_millis(500);

/// Отдаёт свежий кадр из слота или получает новый, удерживая замок слота.
async fn cached<F, Fut>(
    slot: &FrameSlot,
    max_age: Duration,
    fetch: F,
) -> Result<Vec<u8>, PrinterError>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>, PrinterError>>,
{
    let mut slot = slot.lock().await;
    if let Some((at, frame)) = slot.as_ref() {
        if at.elapsed() < max_age {
            return Ok(frame.clone());
        }
    }
    let frame = fetch().await?;
    *slot = Some((Instant::now(), frame.clone()));
    Ok(frame)
}

/// Владелец регистраций и источника актуальных снимков.
#[derive(Clone)]
pub struct PrinterService {
    pool: SqlitePool,
    namespace: Arc<str>,
    stop: CancellationToken,
    jobs: Arc<Mutex<HashMap<String, Job>>>,
    snapshots: watch::Sender<Snapshots>,
    http: reqwest::Client,
    /// Кадр камеры на каждый принтер; замок слота держится на время запроса,
    /// поэтому одновременные виджеты получают один кадр по одному соединению.
    camera: Arc<std::sync::Mutex<HashMap<String, FrameSlot>>>,
    /// Профили Klipper, найденные циклом опроса: команды и камера не
    /// повторяют discover на каждый запрос.
    profiles: Arc<std::sync::Mutex<HashMap<String, klipper::Profile>>>,
    /// Живые MQTT-каналы Bambu: команды идут через соединение телеметрии.
    links: Arc<std::sync::Mutex<HashMap<String, bambu::Link>>>,
    /// Команды одного принтера выполняются по одной: два одновременных
    /// перемещения не должны обгонять друг друга. Другие принтеры не ждут.
    commands: Arc<std::sync::Mutex<HashMap<String, Arc<Mutex<()>>>>>,
    /// Принтеры, на которых сработала аварийная остановка. Обычные команды
    /// ждут переподключения, чтобы не уйти в очередь после M112.
    emergency: Arc<std::sync::Mutex<HashSet<String>>>,
}

impl std::fmt::Debug for PrinterService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PrinterService")
            .field("namespace", &self.namespace)
            .field("http", &self.http)
            .finish_non_exhaustive()
    }
}

impl PrinterService {
    /// Восстанавливает регистрации текущего профиля.
    ///
    /// # Errors
    ///
    /// Возвращает ошибку, если не удалось создать HTTP-клиент или прочитать
    /// сохранённые регистрации.
    pub async fn start(
        pool: SqlitePool,
        namespace: String,
        stop: CancellationToken,
    ) -> Result<Self, PrinterError> {
        let service = Self {
            pool,
            namespace: namespace.into(),
            stop,
            jobs: Default::default(),
            snapshots: watch::channel(BTreeMap::new()).0,
            http: klipper::client()?,
            camera: Default::default(),
            profiles: Default::default(),
            links: Default::default(),
            commands: Default::default(),
            emergency: Default::default(),
        };
        let mut jobs = service.jobs.lock().await;
        for row in store::list(&service.pool).await? {
            service.launch(&mut jobs, row);
        }
        drop(jobs);
        Ok(service)
    }

    /// Подписка на объединённое состояние оборудования.
    pub fn subscribe(&self) -> watch::Receiver<Snapshots> {
        self.snapshots.subscribe()
    }

    /// Актуальный снимок одного принтера.
    ///
    /// # Errors
    ///
    /// Возвращает [`PrinterError::NotFound`], если регистрации нет.
    pub fn snapshot(&self, id: &str) -> Result<PrinterSnapshot, PrinterError> {
        self.snapshots
            .borrow()
            .get(id)
            .cloned()
            .ok_or(PrinterError::NotFound)
    }

    /// Ищет принтеры Bambu Lab в локальной сети (SSDP, около 11 секунд): принтер
    /// рассылает NOTIFY примерно раз в 10 секунд и на M-SEARCH не отвечает (P1S).
    pub async fn discover(
        &self,
    ) -> Result<Vec<pp_domain::printers::DiscoveredPrinter>, PrinterError> {
        bambu::discover_lan(Duration::from_secs(11), None).await
    }

    /// Получает отпечаток и серийный номер из сертификата без передачи учётных данных.
    pub async fn certificate(
        &self,
        address: IpAddr,
    ) -> Result<pp_domain::printers::PrinterCertificate, PrinterError> {
        if address.is_unspecified() || address.is_multicast() {
            return Err(PrinterError::Invalid);
        }
        tokio::time::timeout(Duration::from_secs(6), bambu::fingerprint(address))
            .await
            .map_err(|_| PrinterError::Timeout)?
    }

    /// Проверяет связь до сохранения регистрации.
    pub async fn check(&self, input: PrinterInput) -> Result<(), PrinterError> {
        let (row, supplied) = registration(String::new(), input)?;
        let secret = self.secret(&row, supplied).await?;
        match &row.printer.connection {
            PrinterConnection::Local {
                protocol: PrinterProtocol::Klipper,
                ..
            } => {
                tokio::time::timeout(
                    Duration::from_secs(10),
                    klipper::discover(&self.http, &row, secret.as_deref()),
                )
                .await
                .map_err(|_| PrinterError::Timeout)??;
                Ok(())
            }
            _ => {
                let secret = secret.ok_or(PrinterError::Authentication)?;
                let mut telemetry = Telemetry::default();
                tokio::time::timeout(
                    Duration::from_secs(10),
                    bambu::reports(&row, secret, |report| {
                        bambu::merge_with_model(
                            &mut telemetry,
                            report,
                            row.printer.model.as_deref(),
                        )
                    }),
                )
                .await
                .map_err(|_| PrinterError::Timeout)?
            }
        }
    }

    /// Сохраняет настройки и запускает ровно одну задачу для регистрации.
    pub async fn save(
        &self,
        id: Option<String>,
        input: PrinterInput,
    ) -> Result<Printer, PrinterError> {
        let mut jobs = self.jobs.lock().await;
        let rows = store::list(&self.pool).await?;
        let previous = match &id {
            Some(id) => Some(
                rows.iter()
                    .find(|row| &row.printer.id == id)
                    .ok_or(PrinterError::NotFound)?,
            ),
            None => None,
        };
        let id = id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let mut input = input;
        // Пустой API key в запросе — явная просьба удалить сохранённый ключ;
        // отсутствие поля оставляет ключ как есть.
        let clear_key = input.api_key.as_deref() == Some("");
        let camera_code = input
            .camera_access_code
            .clone()
            .map(|code| code.trim().to_owned())
            .filter(|code| !code.is_empty());
        if camera_code.as_ref().is_some_and(|code| code.len() > 128) {
            return Err(PrinterError::Invalid);
        }
        if let Some(old) = previous {
            if let (
                PrinterConnection::Local {
                    address,
                    protocol: PrinterProtocol::Bambu,
                    ..
                },
                PrinterConnection::Local {
                    address: old_address,
                    protocol: PrinterProtocol::Bambu,
                    ..
                },
            ) = (&input.connection, &old.printer.connection)
            {
                if address == old_address
                    && input
                        .serial
                        .trim()
                        .eq_ignore_ascii_case(&old.printer.serial)
                {
                    if input.tls_pin.is_none() {
                        input.tls_pin.clone_from(&old.tls_pin);
                    }
                } else if input.access_code.as_ref().is_none_or(String::is_empty) {
                    return Err(PrinterError::Authentication);
                }
            }
        }
        // Номер Klipper без введённого — случайный: при правке он сохраняется.
        if let Some(old) = previous.filter(|old| {
            input.serial.trim().is_empty()
                && klipper_endpoint(&input.connection).is_some()
                && klipper_endpoint(&old.printer.connection).is_some()
        }) {
            input.serial.clone_from(&old.printer.serial);
        }
        let (mut row, supplied) = registration(id.clone(), input)?;
        let endpoint = klipper_endpoint(&row.printer.connection);
        if rows.iter().any(|other| {
            other.printer.id != id
                && (other.printer.serial == row.printer.serial
                    || endpoint.is_some()
                        && klipper_endpoint(&other.printer.connection) == endpoint)
        }) {
            return Err(PrinterError::Duplicate);
        }
        let old_ref = previous.and_then(|other| other.secret_ref.clone());
        let mut new_ref = None;
        match &row.printer.connection {
            PrinterConnection::Local {
                protocol: PrinterProtocol::Bambu,
                ..
            } => {
                if let Some(secret) = supplied {
                    let key = format!("local-{}", uuid::Uuid::new_v4());
                    self.put_secret(&key, secret).await?;
                    new_ref = Some(key.clone());
                    row.secret_ref = Some(key);
                } else {
                    row.secret_ref = old_ref.clone();
                    if old_ref.is_none() {
                        return Err(PrinterError::Authentication);
                    }
                }
            }
            PrinterConnection::Local {
                protocol: PrinterProtocol::Klipper,
                ..
            } => {
                if let Some(secret) = supplied {
                    let key = format!("klipper-{}", uuid::Uuid::new_v4());
                    self.put_secret(&key, secret).await?;
                    new_ref = Some(key.clone());
                    row.secret_ref = Some(key);
                } else {
                    // API key не обязателен: локальная сеть Moonraker может
                    // доверять клиенту без учётных данных.
                    row.secret_ref = kept_klipper_key(clear_key, old_ref.clone());
                }
            }
            PrinterConnection::Cloud { .. } => {
                self.secret(&row, None)
                    .await?
                    .ok_or(PrinterError::Authentication)?;
            }
        }
        if let Err(error) = store::save(&self.pool, &row).await {
            if let Some(key) = new_ref {
                self.erase_secret(&key).await;
            }
            return Err(error.into());
        }
        stop_job(jobs.remove(&id)).await;
        self.forget(&id);
        if let Some(key) = old_ref.filter(|key| Some(key) != row.secret_ref.as_ref()) {
            self.erase_secret(&key).await;
        }
        let printer = row.printer.clone();
        if let Some(code) = camera_code {
            let mut secret = self.camera_secret(&id).await?.unwrap_or_default();
            secret.code = code;
            if let Err(error) = self.put_camera_secret(&id, &secret).await {
                tracing::warn!(printer = %id, %error, "camera access code was not stored");
            }
        }
        self.launch(&mut jobs, row);
        Ok(printer)
    }

    /// Переподключает принтер сейчас, не дожидаясь паузы между повторами (#63).
    ///
    /// # Errors
    ///
    /// [`PrinterError::NotFound`], если принтер не зарегистрирован.
    pub async fn reconnect(&self, id: &str) -> Result<(), PrinterError> {
        let mut jobs = self.jobs.lock().await;
        let row = self.row(id).await?;
        stop_job(jobs.remove(id)).await;
        self.launch(&mut jobs, row);
        Ok(())
    }

    /// Удаляет регистрацию и завершает её подключение.
    pub async fn remove(&self, id: &str) -> Result<(), PrinterError> {
        let mut jobs = self.jobs.lock().await;
        let row = store::list(&self.pool)
            .await?
            .into_iter()
            .find(|row| row.printer.id == id)
            .ok_or(PrinterError::NotFound)?;
        store::remove(&self.pool, id).await?;
        stop_job(jobs.remove(id)).await;
        self.forget(id);
        self.commands
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(id);
        self.snapshots.send_modify(|snapshots| {
            snapshots.remove(id);
        });
        if let Some(key) = row.secret_ref {
            self.erase_secret(&key).await;
        }
        self.erase_camera_secret(id).await;
        // Токен Bambu Cloud принадлежит аккаунту, а не принтеру. Когда снята
        // последняя регистрация этого аккаунта, секрет больше не нужен:
        // иначе bearer-токен оставался бы в системном хранилище бессрочно.
        if let PrinterConnection::Cloud { account_id } = &row.printer.connection {
            let still_used = store::list(&self.pool).await?.iter().any(|other| {
                matches!(
                    &other.printer.connection,
                    PrinterConnection::Cloud { account_id: other_account } if other_account == account_id
                )
            });
            if !still_used {
                self.erase_secret(account_id).await;
            }
        }
        Ok(())
    }

    /// Отправляет типизированную команду принтеру.
    ///
    /// # Errors
    ///
    /// Возвращает [`PrinterError::Busy`], если команда требует простоя, а
    /// принтер печатает, и ошибку транспорта, если команда не принята.
    pub async fn command(&self, id: &str, command: PrinterCommand) -> Result<(), PrinterError> {
        command.validate().map_err(|_| PrinterError::Invalid)?;
        let row = self.row(id).await?;
        let snapshot = self.snapshot(id)?;
        command
            .validate_limits(snapshot.capabilities.limits)
            .map_err(|_| PrinterError::Invalid)?;

        if command.is_emergency() {
            // Аварийный путь не ждёт очередь обычных команд и не трогает
            // вентиляторы: при аварии это решает прошивка.
            self.set_emergency(id);
            let secret = self.secret(&row, None).await;
            let result = match &row.printer.connection {
                PrinterConnection::Local {
                    protocol: PrinterProtocol::Klipper,
                    ..
                } => match secret {
                    Ok(key) => klipper::emergency_stop(&self.http, &row, key.as_deref()).await,
                    Err(error) => Err(error),
                },
                _ => {
                    let secret = secret.and_then(|s| s.ok_or(PrinterError::Authentication));
                    bambu::emergency_stop(&row, secret, self.link(id).as_ref()).await
                }
            };
            if result.is_err() {
                // Команда не ушла: не блокируем принтер навсегда.
                self.clear_emergency(id);
            }
            return result;
        }

        if self.is_emergency(id) {
            return Err(PrinterError::Busy);
        }
        if command.needs_idle() && self.is_busy(id) {
            return Err(PrinterError::Busy);
        }
        match &command {
            PrinterCommand::SetFanSpeed { fan, .. } => {
                let known = snapshot
                    .telemetry
                    .fans
                    .iter()
                    .any(|state| &state.id == fan && state.controllable);
                if !known {
                    return Err(PrinterError::Invalid);
                }
            }
            PrinterCommand::SetLight { node, .. }
                if !snapshot
                    .telemetry
                    .lights
                    .iter()
                    .any(|light| &light.node == node) =>
            {
                return Err(PrinterError::Invalid);
            }
            PrinterCommand::SetOutput { output, .. }
                if !snapshot
                    .telemetry
                    .outputs
                    .iter()
                    .any(|state| &state.id == output) =>
            {
                return Err(PrinterError::Invalid);
            }
            _ => {}
        }

        match &row.printer.connection {
            PrinterConnection::Local {
                protocol: PrinterProtocol::Klipper,
                ..
            } => {
                let secret = self.secret(&row, None).await?;
                let queue = self.queue(id);
                let _gate = queue.lock().await;
                let profile = self.klipper_profile(&row, secret.as_deref()).await?;
                klipper::command(&self.http, &row, secret.as_deref(), &profile, &command).await
            }
            _ => {
                // Живой MQTT-канал уже авторизован: без похода в хранилище ключей
                // и без общей очереди — публикация QoS 0 занимает миллисекунды.
                // Канал, который замолчал, мог уже оборваться: там команда пропала
                // бы без ошибки, поэтому она идёт отдельным соединением с ответом.
                if let Some(link) = self
                    .link(id)
                    .filter(|_| recently_heard(&snapshot, Utc::now()))
                {
                    return bambu::command_via(&link, &command).await;
                }
                let secret = self
                    .secret(&row, None)
                    .await?
                    .ok_or(PrinterError::Authentication)?;
                let queue = self.queue(id);
                let _gate = queue.lock().await;
                bambu::command(&row, secret, &command).await
            }
        }
    }

    /// Очередь команд принтера.
    fn queue(&self, id: &str) -> Arc<Mutex<()>> {
        self.commands
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(id.to_owned())
            .or_default()
            .clone()
    }

    fn link(&self, id: &str) -> Option<bambu::Link> {
        self.links
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .cloned()
    }

    /// Возвращает один кадр с камеры принтера.
    ///
    /// Кадр кэшируется на полсекунды: несколько вкладок и виджетов не должны
    /// открывать отдельные потоки к принтеру.
    pub async fn camera_frame(&self, id: &str) -> Result<Vec<u8>, PrinterError> {
        // Слот создаётся только для зарегистрированного принтера, чтобы
        // запросы с чужими id не накапливали записи.
        let snapshot = self.snapshot(id)?;
        let slot = self
            .camera
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(id.to_owned())
            .or_default()
            .clone();
        cached(&slot, FRAME_MAX_AGE, || self.fetch_frame(id, snapshot)).await
    }

    async fn fetch_frame(
        &self,
        id: &str,
        snapshot: PrinterSnapshot,
    ) -> Result<Vec<u8>, PrinterError> {
        let row = self.row(id).await?;
        let frame = match &row.printer.connection {
            PrinterConnection::Local {
                protocol: PrinterProtocol::Klipper,
                ..
            } => {
                if !snapshot.capabilities.camera {
                    return Err(PrinterError::Unsupported);
                }
                let secret = self.secret(&row, None).await?;
                let profile = self.klipper_profile(&row, secret.as_deref()).await?;
                let url = profile.camera_snapshot.ok_or(PrinterError::Unsupported)?;
                tokio::time::timeout(
                    Duration::from_secs(8),
                    klipper::snapshot(&self.http, &row, secret.as_deref(), &url),
                )
                .await
                .map_err(|_| PrinterError::Timeout)??
            }
            _ => match snapshot.capabilities.camera_mode {
                pp_domain::printers::CameraMode::Local => {
                    let secret = self.secret(&row, None).await?;
                    let code = secret.ok_or(PrinterError::Authentication)?;
                    tokio::time::timeout(Duration::from_secs(8), bambu::frame(&row, &code))
                        .await
                        .map_err(|_| PrinterError::Timeout)??
                }
                pp_domain::printers::CameraMode::CloudViaLan => {
                    let address = snapshot
                        .telemetry
                        .local_ip
                        .ok_or(PrinterError::CameraOffline)?;
                    let mut camera = self.camera_secret(id).await?.unwrap_or_default();
                    // Сначала доверие сертификату: именно этот шаг сам получает
                    // код камеры по MQTT. Раньше проверка кода шла первой, и
                    // интерфейс застревал на «нужен код», не показывая шаг доверия.
                    if camera.pin.is_empty() {
                        return Err(PrinterError::CameraTrust);
                    }
                    if camera.code.is_empty() {
                        camera.code = self.fetch_camera_code(&row).await?;
                        self.put_camera_secret(id, &camera).await?;
                    }
                    tokio::time::timeout(
                        Duration::from_secs(8),
                        bambu::frame_with(address, &camera.code, &camera.pin, bambu::CAMERA_PORT),
                    )
                    .await
                    .map_err(|_| PrinterError::Timeout)??
                }
                _ => return Err(PrinterError::Unsupported),
            },
        };
        Ok(frame)
    }

    /// План расхода из файла задания на карте принтера Bambu.
    ///
    /// `Ok(None)` — файла нет или неясно, какая пластина печатается.
    pub(crate) async fn slicer_plan(
        &self,
        id: &str,
        task: &pp_domain::printers::PrintTask,
    ) -> Result<Option<pp_domain::history::SliceDetails>, PrinterError> {
        let (address, code, pin) = self.lan_access(id).await?;
        crate::printer_files::slicer_plan(
            address,
            crate::printer_files::FTPS_PORT,
            &code,
            &bambu::pinned_connector(&pin)?,
            task.name.as_deref(),
            task.file.as_deref(),
            task.plate(),
        )
        .await
    }

    /// Адрес, код доступа и отпечаток принтера Bambu в локальной сети.
    pub(crate) async fn lan_access(
        &self,
        id: &str,
    ) -> Result<(IpAddr, String, String), PrinterError> {
        let row = self.row(id).await?;
        let (address, code, pin) = match &row.printer.connection {
            PrinterConnection::Local {
                address,
                protocol: PrinterProtocol::Bambu,
                ..
            } => (
                *address,
                self.secret(&row, None).await?.unwrap_or_default(),
                row.tls_pin.clone().unwrap_or_default(),
            ),
            // Облачному принтеру доверяем так же, как его камере: по адресу в
            // локальной сети и отпечатку, который подтвердил пользователь.
            PrinterConnection::Cloud { .. } => {
                let address = self
                    .snapshot(id)?
                    .telemetry
                    .local_ip
                    .ok_or(PrinterError::Unsupported)?;
                let camera = self.camera_secret(id).await?.unwrap_or_default();
                (address, camera.code, camera.pin)
            }
            _ => return Err(PrinterError::Unsupported),
        };
        if pin.is_empty() || code.is_empty() {
            return Err(PrinterError::Unsupported);
        }
        Ok((address, code, pin))
    }

    /// Картинка модели из каталога заданий Klipper.
    pub(crate) async fn klipper_thumbnail(
        &self,
        id: &str,
        path: &str,
    ) -> Result<Vec<u8>, PrinterError> {
        let row = self.row(id).await?;
        let secret = self.secret(&row, None).await?;
        klipper::thumbnail(&self.http, &row, secret.as_deref(), path).await
    }

    /// Страница истории Moonraker, сначала новые задания.
    pub(crate) async fn klipper_history(
        &self,
        id: &str,
        start: usize,
        limit: usize,
    ) -> Result<Vec<serde_json::Value>, PrinterError> {
        let row = self.row(id).await?;
        let secret = self.secret(&row, None).await?;
        klipper::history(&self.http, &row, secret.as_deref(), start, limit).await
    }

    /// Отпечаток TLS-сертификата камеры (для подтверждения пользователем).
    pub async fn camera_certificate(&self, id: &str) -> Result<String, PrinterError> {
        let row = self.row(id).await?;
        let snapshot = self.snapshot(id)?;
        let address = match &row.printer.connection {
            PrinterConnection::Local {
                address,
                protocol: PrinterProtocol::Bambu,
                ..
            } => *address,
            PrinterConnection::Cloud { .. } => snapshot
                .telemetry
                .local_ip
                .ok_or(PrinterError::CameraOffline)?,
            _ => return Err(PrinterError::Unsupported),
        };
        tokio::time::timeout(Duration::from_secs(8), bambu::camera_fingerprint(address))
            .await
            .map_err(|_| PrinterError::Timeout)?
    }

    /// Подтверждает отпечаток камеры и сохраняет его вместе с кодом доступа.
    ///
    /// Без этого шага камера не отдаёт кадры: тихого доверия сертификату нет.
    pub async fn trust_camera(&self, id: &str, fingerprint: &str) -> Result<(), PrinterError> {
        let fingerprint = fingerprint.trim().replace(':', "").to_ascii_lowercase();
        if fingerprint.len() != 64 || !fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(PrinterError::Invalid);
        }
        let actual = self.camera_certificate(id).await?;
        if actual != fingerprint {
            return Err(PrinterError::Tls);
        }
        let row = self.row(id).await?;
        let mut secret = self.camera_secret(id).await?.unwrap_or_default();
        if secret.code.is_empty() {
            secret.code = self.fetch_camera_code(&row).await?;
        }
        secret.pin = actual;
        self.put_camera_secret(id, &secret).await
    }

    /// Запрашивает у принтера LAN-код камеры по MQTT (работает и через облако).
    async fn fetch_camera_code(&self, row: &Registration) -> Result<String, PrinterError> {
        let mqtt = self.secret(row, None).await?;
        let mqtt = mqtt.ok_or(PrinterError::Authentication)?;
        tokio::time::timeout(Duration::from_secs(8), bambu::access_code(row, mqtt))
            .await
            .map_err(|_| PrinterError::Timeout)?
            .map_err(|_| PrinterError::CameraCode)
    }

    /// Текущая компоновка рабочего места принтера.
    pub async fn workspace(&self) -> Result<PrinterWorkspace, PrinterError> {
        let stored = printers_workspace::load(&self.pool).await?;
        let Some(mut workspace) = stored else {
            return Ok(PrinterWorkspace::default());
        };
        if workspace.upgrade() {
            printers_workspace::save(&self.pool, &workspace).await?;
        }
        Ok(workspace)
    }

    /// Сохраняет компоновку рабочего места принтера.
    pub async fn save_workspace(&self, workspace: &PrinterWorkspace) -> Result<(), PrinterError> {
        printers_workspace::save(&self.pool, workspace).await?;
        Ok(())
    }

    /// Возвращает компоновку к раскладке по умолчанию.
    pub async fn reset_workspace(&self) -> Result<(), PrinterError> {
        printers_workspace::reset(&self.pool).await?;
        Ok(())
    }

    /// Останавливает и дожидается сетевых задач.
    pub async fn shutdown(&self) {
        self.stop.cancel();
        for (_, job) in self.jobs.lock().await.drain() {
            stop_job(Some(job)).await;
        }
    }

    /// Профиль Klipper из цикла опроса; discover — только если его ещё нет.
    async fn klipper_profile(
        &self,
        row: &Registration,
        secret: Option<&str>,
    ) -> Result<klipper::Profile, PrinterError> {
        let cached = self
            .profiles
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&row.printer.id)
            .cloned();
        if let Some(profile) = cached {
            return Ok(profile);
        }
        let profile = klipper::discover(&self.http, row, secret).await?;
        self.profiles
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(row.printer.id.clone(), profile.clone());
        Ok(profile)
    }

    /// Забывает кэш кадра и профиль принтера.
    fn forget(&self, id: &str) {
        self.camera
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(id);
        self.profiles
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(id);
    }

    /// Есть ли принтер в базе; снимок мог ещё не появиться.
    pub(crate) async fn registered(&self, id: &str) -> Result<bool, PrinterError> {
        match self.row(id).await {
            Ok(_) => Ok(true),
            Err(PrinterError::NotFound) => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn row(&self, id: &str) -> Result<Registration, PrinterError> {
        store::list(&self.pool)
            .await?
            .into_iter()
            .find(|row| row.printer.id == id)
            .ok_or(PrinterError::NotFound)
    }

    fn is_busy(&self, id: &str) -> bool {
        snapshot_busy(self.snapshots.borrow().get(id))
    }

    fn launch(&self, jobs: &mut HashMap<String, Job>, mut row: Registration) {
        let id = row.printer.id.clone();
        let mut snapshot = PrinterSnapshot {
            printer: row.printer.clone(),
            connection: ConnectionState::Connecting,
            stale: true,
            received_at: None,
            telemetry: Default::default(),
            capabilities: initial_capabilities(&row),
        };
        self.snapshots.send_modify(|snapshots| {
            snapshots.insert(id.clone(), snapshot.clone());
        });
        let service = self.clone();
        let stop = self.stop.child_token();
        let task_stop = stop.clone();
        let task = tokio::spawn(async move {
            let mut delay = 1;
            loop {
                let result = tokio::select! {
                    _ = task_stop.cancelled() => break,
                    result = service.run(&row, &mut snapshot, &mut delay) => result,
                };
                snapshot.stale = true;
                // Только первая неудача подряд: выключенный принтер не забивает журнал.
                if let (1, Err(error)) = (delay, &result) {
                    tracing::warn!(printer = %row.printer.id, %error, "printer connection lost");
                }
                let lost = matches!(
                    result,
                    Err(PrinterError::Network | PrinterError::Timeout | PrinterError::Tls)
                );
                snapshot.connection = match result {
                    Err(PrinterError::Authentication | PrinterError::Vault) => {
                        ConnectionState::AuthenticationRequired
                    }
                    _ => ConnectionState::Disconnected,
                };
                service.publish(&snapshot);
                if lost {
                    let moved = tokio::select! {
                        _ = task_stop.cancelled() => break,
                        moved = service.relocate(&row) => moved,
                    };
                    if let Some(moved) = moved {
                        row = moved;
                        snapshot.printer = row.printer.clone();
                        delay = 1;
                        continue;
                    }
                }
                let jitter = rand::random_range(0..500);
                tokio::select! {
                    _ = task_stop.cancelled() => break,
                    _ = tokio::time::sleep(Duration::from_millis(delay * 1000 + jitter)) => {}
                }
                delay = (delay * 2).min(30);
            }
        });
        jobs.insert(id, Job { stop, task });
    }

    /// Находит принтер Bambu, которому роутер выдал новый адрес.
    ///
    /// Адрес из сети принимается, только если по нему тот же TLS-сертификат,
    /// что закреплён при добавлении: чужое объявление код доступа не получит.
    async fn relocate(&self, row: &Registration) -> Option<Registration> {
        let pin = row.tls_pin.as_deref()?;
        if !matches!(
            row.printer.connection,
            PrinterConnection::Local {
                protocol: PrinterProtocol::Bambu,
                ..
            }
        ) {
            return None;
        }
        let found = bambu::discover_lan(Duration::from_secs(11), Some(&row.printer.serial))
            .await
            .ok()?;
        let moved = with_new_address(row, &found)?;
        let PrinterConnection::Local { address, .. } = &moved.printer.connection else {
            return None;
        };
        let certificate = self.certificate(*address).await.ok()?;
        if !certificate.fingerprint.eq_ignore_ascii_case(pin) {
            tracing::warn!(printer = %row.printer.id, "announced address has another certificate");
            return None;
        }
        // Под замком задач удаление и правка принтера не разойдутся с записью.
        let _jobs = self.jobs.lock().await;
        store::save(&self.pool, &moved).await.ok()?;
        tracing::info!(printer = %row.printer.id, "printer moved to a new address");
        Some(moved)
    }

    async fn run(
        &self,
        row: &Registration,
        snapshot: &mut PrinterSnapshot,
        delay: &mut u64,
    ) -> Result<(), PrinterError> {
        match &row.printer.connection {
            PrinterConnection::Local {
                protocol: PrinterProtocol::Klipper,
                ..
            } => self.run_klipper(row, snapshot, delay).await,
            _ => self.run_bambu(row, snapshot, delay).await,
        }
    }

    async fn run_bambu(
        &self,
        row: &Registration,
        snapshot: &mut PrinterSnapshot,
        delay: &mut u64,
    ) -> Result<(), PrinterError> {
        let secret = self
            .secret(row, None)
            .await?
            .ok_or(PrinterError::Authentication)?;
        snapshot.connection = ConnectionState::Connecting;
        self.publish(snapshot);
        let mut next = snapshot.clone();
        // Состояние от прошлого соединения могло устареть на часы.
        next.telemetry.task.state_known = false;
        let (last_report, mut reports_received) = watch::channel(tokio::time::Instant::now());
        let id = row.printer.id.clone();
        let links = self.links.clone();
        let on_ready = move |link| {
            links
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(id.clone(), link);
        };
        let connection = bambu::reports_linked(row, secret, on_ready, |report| {
            if bambu::merge_with_model(&mut next.telemetry, report, row.printer.model.as_deref()) {
                next.connection = ConnectionState::Connected;
                next.received_at = Some(Utc::now());
                next.stale = false;
                next.capabilities = bambu::capabilities(row, &next.telemetry);
                self.clear_emergency(&next.printer.id);
                *delay = 1;
                *snapshot = next.clone();
                self.publish(snapshot);
                last_report.send_replace(tokio::time::Instant::now());
            }
            false
        });
        let silence = async {
            loop {
                let deadline = *reports_received.borrow_and_update() + Duration::from_secs(65);
                tokio::select! {
                    _ = tokio::time::sleep_until(deadline) => return Err(PrinterError::Timeout),
                    changed = reports_received.changed() => {
                        if changed.is_err() { return Err(PrinterError::Network); }
                    }
                }
            }
        };
        let result = tokio::select! { result = connection => result, result = silence => result };
        // Соединение закрыто: канал больше не доставит команду.
        self.links
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&row.printer.id);
        result
    }

    async fn run_klipper(
        &self,
        row: &Registration,
        snapshot: &mut PrinterSnapshot,
        delay: &mut u64,
    ) -> Result<(), PrinterError> {
        let secret = self.secret(row, None).await?;
        snapshot.connection = ConnectionState::Connecting;
        self.publish(snapshot);
        let profile = klipper::discover(&self.http, row, secret.as_deref()).await?;
        self.profiles
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(row.printer.id.clone(), profile.clone());
        let mut next = snapshot.clone();
        next.capabilities = klipper::capabilities(&profile);
        *snapshot = next.clone();
        let mut failures = 0;
        loop {
            match klipper::query(&self.http, row, secret.as_deref(), &profile).await {
                Ok(telemetry) => {
                    failures = 0;
                    next.telemetry = telemetry;
                    next.connection = ConnectionState::Connected;
                    next.received_at = Some(Utc::now());
                    next.stale = false;
                    self.clear_emergency(&next.printer.id);
                    *delay = 1;
                    *snapshot = next.clone();
                    self.publish(snapshot);
                }
                Err(error) => {
                    failures += 1;
                    if failures >= 3 {
                        return Err(error);
                    }
                }
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }

    fn publish(&self, snapshot: &PrinterSnapshot) {
        self.snapshots.send_modify(|snapshots| {
            snapshots.insert(snapshot.printer.id.clone(), snapshot.clone());
        });
    }

    fn is_emergency(&self, id: &str) -> bool {
        self.emergency
            .lock()
            .map(|set| set.contains(id))
            .unwrap_or(false)
    }

    fn set_emergency(&self, id: &str) {
        if let Ok(mut set) = self.emergency.lock() {
            set.insert(id.to_owned());
        }
    }

    fn clear_emergency(&self, id: &str) {
        if let Ok(mut set) = self.emergency.lock() {
            set.remove(id);
        }
    }

    fn camera_key(id: &str) -> String {
        format!("camera-{id}")
    }

    async fn camera_secret(&self, id: &str) -> Result<Option<CameraSecret>, PrinterError> {
        let key = Self::camera_key(id);
        match self.vault(&key, |entry| entry.get_password()).await {
            Ok(json) => Ok(serde_json::from_str(&json).ok()),
            Err(PrinterError::Authentication) => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn put_camera_secret(&self, id: &str, secret: &CameraSecret) -> Result<(), PrinterError> {
        let json = serde_json::to_string(secret).map_err(|_| PrinterError::Vault)?;
        self.put_secret(&Self::camera_key(id), json).await
    }

    async fn erase_camera_secret(&self, id: &str) {
        self.erase_secret(&Self::camera_key(id)).await;
    }

    async fn secret(
        &self,
        row: &Registration,
        supplied: Option<String>,
    ) -> Result<Option<String>, PrinterError> {
        if let Some(secret) = supplied {
            return Ok(Some(secret));
        }
        match &row.printer.connection {
            PrinterConnection::Local { .. } => match &row.secret_ref {
                Some(key) => Ok(Some(self.vault(key, |entry| entry.get_password()).await?)),
                // Klipper может работать без API key, Bambu LAN — нет.
                None => match row.printer.connection.protocol() {
                    PrinterProtocol::Klipper => Ok(None),
                    PrinterProtocol::Bambu => Err(PrinterError::Authentication),
                },
            },
            PrinterConnection::Cloud { account_id } => Ok(Some(
                self.vault(account_id, |entry| entry.get_password()).await?,
            )),
        }
    }

    pub(crate) async fn put_secret(&self, key: &str, secret: String) -> Result<(), PrinterError> {
        self.vault(key, move |entry| entry.set_password(&secret))
            .await
    }

    pub(crate) async fn read_secret(&self, key: &str) -> Result<Option<String>, PrinterError> {
        match self.vault(key, |entry| entry.get_password()).await {
            Ok(secret) => Ok(Some(secret)),
            Err(PrinterError::Authentication) => Ok(None),
            Err(error) => Err(error),
        }
    }

    async fn erase_secret(&self, key: &str) {
        if self
            .vault(key, |entry| entry.delete_credential())
            .await
            .is_err()
        {
            tracing::warn!("could not remove an obsolete printer credential");
        }
    }

    async fn vault<T: Send + 'static>(
        &self,
        key: &str,
        action: impl FnOnce(keyring::Entry) -> keyring::Result<T> + Send + 'static,
    ) -> Result<T, PrinterError> {
        let service = self.namespace.clone();
        let key = key.to_owned();
        tokio::task::spawn_blocking(move || keyring::Entry::new(&service, &key).and_then(action))
            .await
            .map_err(|_| PrinterError::Vault)?
            .map_err(|error| match error {
                keyring::Error::NoEntry => PrinterError::Authentication,
                _ => PrinterError::Vault,
            })
    }
}

/// Отвечал ли принтер недавно: полный отчёт запрашивается каждые 25 секунд.
fn recently_heard(snapshot: &PrinterSnapshot, now: chrono::DateTime<Utc>) -> bool {
    !snapshot.stale
        && snapshot
            .received_at
            .is_some_and(|at| now - at < chrono::Duration::seconds(30))
}

/// Регистрация с новым адресом, если принтер с тем же серийным номером
/// объявил себя по другому адресу; остальное не меняется.
fn with_new_address(
    row: &Registration,
    found: &[pp_domain::printers::DiscoveredPrinter],
) -> Option<Registration> {
    let announced = found
        .iter()
        .find(|printer| printer.serial.eq_ignore_ascii_case(&row.printer.serial))?;
    let mut moved = row.clone();
    let PrinterConnection::Local { address, .. } = &mut moved.printer.connection else {
        return None;
    };
    if *address == announced.address {
        return None;
    }
    *address = announced.address;
    Some(moved)
}

/// Ссылка на API key Klipper, когда новый ключ не передан: пустое поле
/// удаляет ключ (старый секрет стирается после сохранения), отсутствие поля
/// сохраняет прежний.
fn kept_klipper_key(clear: bool, old: Option<String>) -> Option<String> {
    if clear { None } else { old }
}

/// Можно ли двигать принтер. Неизвестное или устаревшее состояние считается
/// занятым: после запуска и переподключения принтер может уже печатать.
fn snapshot_busy(snapshot: Option<&PrinterSnapshot>) -> bool {
    let Some(snapshot) = snapshot else {
        return true;
    };
    snapshot.stale
        || matches!(
            snapshot.telemetry.state.as_deref(),
            None | Some("RUNNING" | "PREPARE" | "PAUSE" | "printing" | "paused")
        )
}

async fn stop_job(job: Option<Job>) {
    if let Some(job) = job {
        job.stop.cancel();
        let _ = job.task.await;
    }
}

/// Возможности, известные до первого отчёта.
fn initial_capabilities(row: &Registration) -> PrinterCapabilities {
    let (camera, camera_mode) = match &row.printer.connection {
        PrinterConnection::Local {
            protocol: PrinterProtocol::Klipper,
            ..
        } => (false, pp_domain::printers::CameraMode::None),
        _ => {
            let mode = bambu::camera_mode(row);
            (
                matches!(
                    mode,
                    pp_domain::printers::CameraMode::Local
                        | pp_domain::printers::CameraMode::CloudViaLan
                ),
                mode,
            )
        }
    };
    PrinterCapabilities {
        camera,
        camera_mode,
        limits: bambu::model_limits(row.printer.model.as_deref()),
        ams: false,
        controls: true,
        jog: true,
        macros: Vec::new(),
    }
}

/// Нормализует и проверяет серийный номер.
fn validate_serial(serial: &str) -> Result<String, PrinterError> {
    let serial = serial.trim().to_ascii_uppercase();
    if serial.is_empty()
        || serial.len() > 64
        || !serial.bytes().all(|byte| byte.is_ascii_alphanumeric())
    {
        return Err(PrinterError::Invalid);
    }
    Ok(serial)
}

/// Номер для Klipper, который его не сообщает. Случайный: адрес может
/// смениться или достаться другому принтеру.
fn random_serial() -> String {
    format!(
        "KLIPPER{}",
        uuid::Uuid::new_v4()
            .simple()
            .to_string()
            .to_ascii_uppercase()
    )
}

/// Адрес и порт Moonraker; `None` — это не Klipper.
fn klipper_endpoint(connection: &PrinterConnection) -> Option<(IpAddr, u16)> {
    match connection {
        PrinterConnection::Local {
            address,
            protocol: PrinterProtocol::Klipper,
            port,
        } => Some((*address, port.unwrap_or(MOONRAKER_PORT))),
        _ => None,
    }
}

fn registration(
    id: String,
    input: PrinterInput,
) -> Result<(Registration, Option<String>), PrinterError> {
    let name = input.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 128 {
        return Err(PrinterError::Invalid);
    }
    if input
        .model
        .as_ref()
        .is_some_and(|model| model.chars().count() > 80)
    {
        return Err(PrinterError::Invalid);
    }
    let secret = input
        .access_code
        .or(input.api_key)
        .filter(|value| !value.is_empty());
    if secret.as_ref().is_some_and(|value| value.len() > 128) {
        return Err(PrinterError::Invalid);
    }

    let tls_pin = match &input.connection {
        PrinterConnection::Local {
            protocol: PrinterProtocol::Bambu,
            ..
        } => {
            let pin = input
                .tls_pin
                .as_deref()
                .unwrap_or_default()
                .replace(':', "")
                .to_ascii_lowercase();
            if pin.len() != 64 || !pin.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(PrinterError::Tls);
            }
            Some(pin)
        }
        _ => None,
    };
    let serial = match &input.connection {
        PrinterConnection::Local {
            address,
            protocol: PrinterProtocol::Klipper,
            port,
        } => {
            if address.is_unspecified() || address.is_multicast() {
                return Err(PrinterError::Invalid);
            }
            if port.is_some_and(|port| port == 0) {
                return Err(PrinterError::Invalid);
            }
            if input.serial.trim().is_empty() {
                random_serial()
            } else {
                validate_serial(&input.serial)?
            }
        }
        PrinterConnection::Local { address, .. } => {
            if address.is_unspecified() || address.is_multicast() {
                return Err(PrinterError::Invalid);
            }
            validate_serial(&input.serial)?
        }
        PrinterConnection::Cloud { account_id } => {
            if !account_id.split_once(':').is_some_and(|(region, user)| {
                matches!(region, "global" | "china")
                    && !user.is_empty()
                    && user.len() <= 80
                    && user
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            }) {
                return Err(PrinterError::Invalid);
            }
            validate_serial(&input.serial)?
        }
    };
    // Каждая ветка подключения уже проверена выше; здесь остаётся собрать
    // регистрацию и вернуть секрет, если он передан.
    Ok((
        Registration {
            printer: Printer {
                id,
                name,
                serial,
                model: input.model,
                connection: input.connection,
            },
            secret_ref: None,
            tls_pin,
        },
        secret,
    ))
}

impl std::fmt::Debug for PrinterInput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PrinterInput")
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(text: &str) -> IpAddr {
        text.parse().expect("ip address")
    }

    fn snapshot(stale: bool, state: Option<&str>) -> PrinterSnapshot {
        let row = Registration {
            printer: Printer {
                id: "id".into(),
                name: "P".into(),
                serial: "S".into(),
                model: None,
                connection: PrinterConnection::Local {
                    address: address("192.168.1.20"),
                    protocol: PrinterProtocol::Bambu,
                    port: None,
                },
            },
            secret_ref: None,
            tls_pin: None,
        };
        PrinterSnapshot {
            printer: row.printer.clone(),
            connection: ConnectionState::Connected,
            stale,
            received_at: None,
            telemetry: Telemetry {
                state: state.map(str::to_owned),
                ..Telemetry::default()
            },
            capabilities: initial_capabilities(&row),
        }
    }

    #[test]
    fn printer_is_followed_to_a_new_address_by_serial() {
        let row = Registration {
            printer: snapshot(false, None).printer,
            secret_ref: Some("local-key".into()),
            tls_pin: Some("pin".into()),
        };
        let announced = |serial: &str, ip: &str| pp_domain::printers::DiscoveredPrinter {
            address: address(ip),
            serial: serial.into(),
            model: None,
            name: None,
        };
        // Чужой принтер и прежний адрес ничего не меняют.
        assert!(with_new_address(&row, &[announced("OTHER", "192.168.1.30")]).is_none());
        assert!(with_new_address(&row, &[announced("S", "192.168.1.20")]).is_none());

        let moved = with_new_address(&row, &[announced("S", "192.168.1.21")]).expect("moved");
        assert!(matches!(
            moved.printer.connection,
            PrinterConnection::Local { address: ip, .. } if ip == address("192.168.1.21")
        ));
        // Код доступа и закреплённый сертификат остаются прежними.
        assert_eq!(moved.secret_ref, row.secret_ref);
        assert_eq!(moved.tls_pin, row.tls_pin);
    }

    #[test]
    fn klipper_api_key_can_be_cleared_kept_or_replaced() {
        let old = Some("klipper-old".to_owned());
        assert_eq!(kept_klipper_key(true, old.clone()), None);
        assert_eq!(kept_klipper_key(false, old.clone()), old);

        let klipper = |api_key: Option<&str>| PrinterInput {
            name: "Klipper".into(),
            serial: String::new(),
            model: None,
            connection: PrinterConnection::Local {
                address: address("10.0.0.5"),
                protocol: PrinterProtocol::Klipper,
                port: None,
            },
            access_code: None,
            tls_pin: None,
            api_key: api_key.map(str::to_owned),
            camera_access_code: None,
        };
        // Пустая строка не становится новым секретом: её обрабатывает kept_klipper_key.
        let (_, secret) = registration("id".into(), klipper(Some(""))).expect("registration");
        assert!(secret.is_none());
        let (_, secret) =
            registration("id".into(), klipper(Some("new-key"))).expect("registration");
        assert_eq!(secret.as_deref(), Some("new-key"));
    }

    #[tokio::test]
    async fn concurrent_camera_requests_share_one_fetch() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let slot = FrameSlot::default();
        let calls = AtomicUsize::new(0);
        let fetch = || async {
            calls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(50)).await;
            Ok(vec![0xFF, 0xD8])
        };
        let (first, second) = tokio::join!(
            cached(&slot, FRAME_MAX_AGE, fetch),
            cached(&slot, FRAME_MAX_AGE, fetch)
        );
        assert_eq!(first.expect("frame"), second.expect("frame"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn movement_waits_until_printer_state_is_known() {
        assert!(snapshot_busy(None));
        assert!(snapshot_busy(Some(&snapshot(false, None))));
        assert!(snapshot_busy(Some(&snapshot(true, None))));
        assert!(snapshot_busy(Some(&snapshot(true, Some("IDLE")))));
        assert!(snapshot_busy(Some(&snapshot(false, Some("RUNNING")))));
        assert!(!snapshot_busy(Some(&snapshot(false, Some("IDLE")))));
    }

    #[test]
    fn klipper_serial_is_random_when_missing() {
        let input = PrinterInput {
            name: "Воркшоп".into(),
            serial: String::new(),
            model: None,
            connection: PrinterConnection::Local {
                address: address("192.168.1.30"),
                protocol: PrinterProtocol::Klipper,
                port: None,
            },
            access_code: None,
            tls_pin: None,
            api_key: None,
            camera_access_code: None,
        };
        let (row, secret) = registration("id".into(), input).expect("registration");
        assert!(validate_serial(&row.printer.serial).is_ok());
        assert_ne!(random_serial(), random_serial());
        assert!(secret.is_none());
    }

    /// Очередь занята медленной командой одного принтера.
    #[tokio::test]
    async fn busy_printer_delays_only_its_own_commands() {
        use axum::{Json, Router, routing::any};
        let dir = tempfile::tempdir().expect("dir");
        let pool = pp_store::connect(&dir.path().join("studio.sqlite3"))
            .await
            .expect("connect");
        pp_store::migrate(&pool).await.expect("migrate");
        let service = PrinterService::start(pool, "test".into(), CancellationToken::new())
            .await
            .expect("service");
        let mut ids = Vec::new();
        for name in ["A", "B"] {
            let socket = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind");
            let port = socket.local_addr().expect("address").port();
            let app = Router::new().fallback(any(|| async { Json(serde_json::json!({})) }));
            tokio::spawn(async move { axum::serve(socket, app).await });
            let input = PrinterInput {
                name: name.into(),
                serial: String::new(),
                model: None,
                connection: PrinterConnection::Local {
                    address: address("127.0.0.1"),
                    protocol: PrinterProtocol::Klipper,
                    port: Some(port),
                },
                access_code: None,
                tls_pin: None,
                api_key: None,
                camera_access_code: None,
            };
            let id = service.save(None, input).await.expect("save").id;
            service
                .profiles
                .lock()
                .expect("profiles")
                .insert(id.clone(), klipper::Profile::default());
            ids.push(id);
        }

        let queue = service.queue(&ids[0]);
        let slow = queue.lock().await;
        let limit = Duration::from_secs(3);
        tokio::time::timeout(limit, service.command(&ids[1], PrinterCommand::Pause))
            .await
            .expect("B does not wait for A")
            .expect("accepted");
        let second = service.command(&ids[0], PrinterCommand::Pause);
        tokio::pin!(second);
        assert!(
            tokio::time::timeout(Duration::from_millis(300), &mut second)
                .await
                .is_err(),
            "команды одного принтера идут по одной"
        );
        drop(slow);
        tokio::time::timeout(limit, second)
            .await
            .expect("released")
            .expect("accepted");
        service.shutdown().await;
    }

    #[test]
    fn klipper_does_not_require_tls_pin_or_access_code() {
        let input = PrinterInput {
            name: "Klipper".into(),
            serial: "MYPRINTER".into(),
            model: Some("Voron 2.4".into()),
            connection: PrinterConnection::Local {
                address: address("10.0.0.5"),
                protocol: PrinterProtocol::Klipper,
                port: Some(7125),
            },
            access_code: None,
            tls_pin: None,
            api_key: Some("secret".into()),
            camera_access_code: None,
        };
        let (row, secret) = registration("id".into(), input).expect("registration");
        assert!(row.tls_pin.is_none());
        assert_eq!(secret.as_deref(), Some("secret"));
    }

    #[test]
    fn bambu_still_requires_pin_and_serial() {
        let input = PrinterInput {
            name: "Bambu".into(),
            serial: "01P00A000000001".into(),
            model: Some("P1S".into()),
            connection: PrinterConnection::Local {
                address: address("192.168.1.20"),
                protocol: PrinterProtocol::Bambu,
                port: None,
            },
            access_code: Some("12345678".into()),
            tls_pin: None,
            api_key: None,
            camera_access_code: None,
        };
        assert!(matches!(
            registration("id".into(), input),
            Err(PrinterError::Tls)
        ));

        let input = PrinterInput {
            name: "Bambu".into(),
            serial: "01P00A000000001".into(),
            model: None,
            connection: PrinterConnection::Local {
                address: address("192.168.1.20"),
                protocol: PrinterProtocol::Bambu,
                port: None,
            },
            access_code: None,
            tls_pin: Some("a".repeat(64)),
            api_key: None,
            camera_access_code: None,
        };
        let (row, secret) = registration("id".into(), input).expect("registration");
        assert_eq!(row.tls_pin.as_deref(), Some("a".repeat(64).as_str()));
        assert!(secret.is_none());
    }

    #[test]
    fn unspecified_and_zero_port_are_rejected() {
        for (address_text, port) in [("0.0.0.0", None), ("192.168.1.10", Some(0))] {
            let input = PrinterInput {
                name: "Klipper".into(),
                serial: "K".into(),
                model: None,
                connection: PrinterConnection::Local {
                    address: address(address_text),
                    protocol: PrinterProtocol::Klipper,
                    port,
                },
                access_code: None,
                tls_pin: None,
                api_key: None,
                camera_access_code: None,
            };
            assert!(matches!(
                registration("id".into(), input),
                Err(PrinterError::Invalid)
            ));
        }
    }
}
