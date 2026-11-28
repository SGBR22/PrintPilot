//! Регистрация оборудования и жизненный цикл подключений.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
    time::Duration,
};

use chrono::Utc;
use pp_domain::printers::{
    ConnectionState, Printer, PrinterConnection, PrinterSnapshot, Telemetry,
};
use pp_store::printers::{self as store, Registration};
use serde::Deserialize;
use sqlx::SqlitePool;
use tokio::{
    sync::{Mutex, watch},
    task::JoinHandle,
};
use tokio_util::sync::CancellationToken;

use crate::printer_transport::{fingerprint, merge, reports};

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
    #[error("Не удалось проверить сертификат MQTT")]
    Tls,
    #[error("Не удалось связаться с принтером или Bambu Cloud")]
    Network,
    #[error("Принтер не прислал телеметрию вовремя")]
    Timeout,
    #[error("Системное хранилище учётных данных недоступно")]
    Vault,
    #[error(transparent)]
    Store(#[from] pp_store::StoreError),
}

/// Входные параметры. Access Code используется только для LAN.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrinterInput {
    pub name: String,
    pub serial: String,
    pub model: Option<String>,
    pub connection: PrinterConnection,
    pub access_code: Option<String>,
    pub tls_pin: Option<String>,
}

#[derive(Debug)]
struct Job {
    stop: CancellationToken,
    task: JoinHandle<()>,
}

type Snapshots = BTreeMap<String, PrinterSnapshot>;

/// Владелец регистраций и источника актуальных снимков.
#[derive(Clone, Debug)]
pub struct PrinterService {
    pool: SqlitePool,
    namespace: Arc<str>,
    stop: CancellationToken,
    jobs: Arc<Mutex<HashMap<String, Job>>>,
    snapshots: watch::Sender<Snapshots>,
}

impl PrinterService {
    /// Восстанавливает регистрации текущего профиля.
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

    /// Получает отпечаток сертификата без передачи учётных данных.
    pub async fn certificate(&self, address: std::net::IpAddr) -> Result<String, PrinterError> {
        if address.is_unspecified() || address.is_multicast() {
            return Err(PrinterError::Invalid);
        }
        tokio::time::timeout(Duration::from_secs(6), fingerprint(address))
            .await
            .map_err(|_| PrinterError::Timeout)?
    }

    /// Проверяет TLS, доступ и наличие распознаваемой телеметрии.
    pub async fn check(&self, input: PrinterInput) -> Result<(), PrinterError> {
        let (row, supplied) = registration(String::new(), input)?;
        let secret = self.secret(&row, supplied).await?;
        let mut telemetry = Telemetry::default();
        tokio::time::timeout(
            Duration::from_secs(10),
            reports(&row, secret, |report| merge(&mut telemetry, report)),
        )
        .await
        .map_err(|_| PrinterError::Timeout)?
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
        if let Some(old) = previous {
            if let (
                PrinterConnection::Local { address },
                PrinterConnection::Local {
                    address: old_address,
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
        let (mut row, supplied) = registration(id.clone(), input)?;
        if rows
            .iter()
            .any(|other| other.printer.id != id && other.printer.serial == row.printer.serial)
        {
            return Err(PrinterError::Duplicate);
        }
        let old_ref = previous.and_then(|other| other.secret_ref.clone());
        let mut new_ref = None;
        match &row.printer.connection {
            PrinterConnection::Local { .. } => {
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
            PrinterConnection::Cloud { .. } => {
                self.secret(&row, None).await?;
            }
        }
        if let Err(error) = store::save(&self.pool, &row).await {
            if let Some(key) = new_ref {
                self.erase_secret(&key).await;
            }
            return Err(error.into());
        }
        stop_job(jobs.remove(&id)).await;
        if let Some(key) = old_ref.filter(|key| Some(key) != row.secret_ref.as_ref()) {
            self.erase_secret(&key).await;
        }
        let printer = row.printer.clone();
        self.launch(&mut jobs, row);
        Ok(printer)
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
        self.snapshots.send_modify(|snapshots| {
            snapshots.remove(id);
        });
        if let Some(key) = row.secret_ref {
            self.erase_secret(&key).await;
        }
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

    /// Останавливает и дожидается сетевых задач.
    pub async fn shutdown(&self) {
        self.stop.cancel();
        for (_, job) in self.jobs.lock().await.drain() {
            stop_job(Some(job)).await;
        }
    }

    fn launch(&self, jobs: &mut HashMap<String, Job>, row: Registration) {
        let id = row.printer.id.clone();
        let mut snapshot = PrinterSnapshot {
            printer: row.printer.clone(),
            connection: ConnectionState::Connecting,
            stale: true,
            received_at: None,
            telemetry: Default::default(),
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
                snapshot.connection = match result {
                    Err(PrinterError::Authentication | PrinterError::Vault) => {
                        ConnectionState::AuthenticationRequired
                    }
                    _ => ConnectionState::Disconnected,
                };
                service.publish(&snapshot);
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

    async fn run(
        &self,
        row: &Registration,
        snapshot: &mut PrinterSnapshot,
        delay: &mut u64,
    ) -> Result<(), PrinterError> {
        let secret = self.secret(row, None).await?;
        snapshot.connection = ConnectionState::Connecting;
        self.publish(snapshot);
        let mut next = snapshot.clone();
        let (last_report, mut reports_received) = watch::channel(tokio::time::Instant::now());
        let connection = reports(row, secret, |report| {
            if merge(&mut next.telemetry, report) {
                next.connection = ConnectionState::Connected;
                next.received_at = Some(Utc::now());
                next.stale = false;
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
        tokio::select! { result = connection => result, result = silence => result }
    }

    fn publish(&self, snapshot: &PrinterSnapshot) {
        self.snapshots.send_modify(|snapshots| {
            snapshots.insert(snapshot.printer.id.clone(), snapshot.clone());
        });
    }

    async fn secret(
        &self,
        row: &Registration,
        supplied: Option<String>,
    ) -> Result<String, PrinterError> {
        if let Some(secret) = supplied {
            return Ok(secret);
        }
        let key = match &row.printer.connection {
            PrinterConnection::Local { .. } => row
                .secret_ref
                .as_ref()
                .ok_or(PrinterError::Authentication)?,
            PrinterConnection::Cloud { account_id } => account_id,
        };
        self.vault(key, |entry| entry.get_password()).await
    }

    pub(crate) async fn put_secret(&self, key: &str, secret: String) -> Result<(), PrinterError> {
        self.vault(key, move |entry| entry.set_password(&secret))
            .await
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

async fn stop_job(job: Option<Job>) {
    if let Some(job) = job {
        job.stop.cancel();
        let _ = job.task.await;
    }
}

fn registration(
    id: String,
    input: PrinterInput,
) -> Result<(Registration, Option<String>), PrinterError> {
    let serial = input.serial.trim().to_ascii_uppercase();
    let name = input.name.trim().to_owned();
    if serial.is_empty()
        || serial.len() > 64
        || !serial.bytes().all(|b| b.is_ascii_alphanumeric())
        || name.is_empty()
        || name.len() > 128
        || input.model.as_ref().is_some_and(|model| model.len() > 80)
    {
        return Err(PrinterError::Invalid);
    }
    let tls_pin = match &input.connection {
        PrinterConnection::Local { address } => {
            if address.is_unspecified() || address.is_multicast() {
                return Err(PrinterError::Invalid);
            }
            let pin = input
                .tls_pin
                .unwrap_or_default()
                .replace(':', "")
                .to_ascii_lowercase();
            if pin.len() != 64 || !pin.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(PrinterError::Tls);
            }
            Some(pin)
        }
        PrinterConnection::Cloud { account_id } => {
            if !account_id.split_once(':').is_some_and(|(region, user)| {
                matches!(region, "global" | "china")
                    && !user.is_empty()
                    && user.len() <= 80
                    && user.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            }) {
                return Err(PrinterError::Invalid);
            }
            None
        }
    };
    let secret = input
        .access_code
        .filter(|value| !value.is_empty() && tls_pin.is_some());
    if secret.as_ref().is_some_and(|v| v.len() > 128) {
        return Err(PrinterError::Invalid);
    }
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
