//! Подключение телефона: включение сервера, одноразовый код, доступ устройств.
//!
//! Сервис решает, кому можно войти; сам HTTPS-сервер поднимает `pp-app`.
//! Включать сервер, подтверждать и отзывать телефоны может только окно
//! программы: этих действий нет среди маршрутов телефона.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use chrono::Utc;
use pp_store::devices::{self, Device};
use rand::RngCore as _;
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;
use tokio::sync::{oneshot, watch};
use tokio_util::sync::CancellationToken;

use crate::changes::ChangeFeed;
use crate::printers::{PrinterError, PrinterService};

/// Порт сервера, пока пользователь не выбрал другой.
pub const DEFAULT_PORT: u16 = 47_150;
/// Версия протокола между телефоном и ядром.
pub const PROTOCOL: u32 = 1;

const KEY_ENABLED: &str = "mobile_enabled";
const KEY_PORT: &str = "mobile_port";
const SECRET: &str = "mobile-server";
const CODE_LIFE: Duration = Duration::from_secs(120);
const CONFIRM_WAIT: Duration = Duration::from_secs(110);
/// Сколько неверных кодов терпит одно приглашение.
const MAX_TRIES: u8 = 5;
const NAME_MAX_CHARS: usize = 60;
/// Без похожих друг на друга символов: код вводят и руками.
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
/// Отметка «на связи» не чаще раза в минуту: иначе каждый запрос писал бы в базу.
const SEEN_EVERY: Duration = Duration::from_secs(60);

/// Ошибка подключения телефона.
#[derive(Debug, thiserror::Error)]
pub enum MobileError {
    /// Сервер выключен.
    #[error("Доступ с телефона выключен")]
    Disabled,
    /// Кода нет, он устарел или введён с ошибкой.
    #[error("Код не подошёл или устарел. Покажите на компьютере новый")]
    Code,
    /// Пользователь отклонил телефон или не ответил.
    #[error("Подключение не подтверждено на компьютере")]
    Declined,
    /// Имя устройства пустое.
    #[error("Назовите телефон")]
    Name,
    /// Порт вне допустимых границ.
    #[error("Порт должен быть от 1024 до 65535")]
    Port,
    /// Такого запроса или устройства уже нет.
    #[error("Устройство не найдено")]
    NotFound,
    /// Системное хранилище недоступно.
    #[error(transparent)]
    Vault(#[from] PrinterError),
    /// Сбой базы.
    #[error(transparent)]
    Store(#[from] pp_store::StoreError),
    /// Сертификат сервера не создан или не сохранён.
    #[error("Не удалось подготовить сертификат сервера")]
    Certificate,
}

/// Настройка, по которой `pp-app` поднимает и гасит сервер.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Desired {
    /// Включён ли доступ.
    pub enabled: bool,
    /// Порт HTTPS и поиска в сети.
    pub port: u16,
}

/// Что сейчас с сервером.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerStatus {
    /// Выключен.
    Off,
    /// Принимает подключения.
    Running,
    /// Порт занят другой программой.
    PortBusy,
    /// Не удалось подготовить сертификат или открыть порт.
    Failed,
}

/// Сертификат и ключ сервера.
#[derive(Clone)]
pub struct Identity {
    /// Сертификат (DER).
    pub certificate: Vec<u8>,
    /// Закрытый ключ (PKCS#8).
    pub key: Vec<u8>,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Identity(..)")
    }
}

/// Телефон, который ждёт подтверждения.
#[derive(Debug, Clone, Serialize)]
pub struct PendingView {
    /// Идентификатор запроса.
    pub id: String,
    /// Имя телефона.
    pub name: String,
    /// Откуда пришёл запрос.
    pub address: IpAddr,
}

/// Состояние для вкладки «Телефон».
#[derive(Debug, Clone, Serialize)]
pub struct MobileView {
    /// Включён ли доступ.
    pub enabled: bool,
    /// Порт.
    pub port: u16,
    /// Что с сервером.
    pub status: ServerStatus,
    /// Адреса компьютера в домашней сети.
    pub addresses: Vec<IpAddr>,
    /// Отпечаток сертификата; `null`, пока сервер ни разу не включали.
    pub fingerprint: Option<String>,
    /// Подключённые телефоны.
    pub devices: Vec<Device>,
    /// Телефоны, которые ждут подтверждения.
    pub pending: Vec<PendingView>,
}

/// Приглашение для QR-кода.
#[derive(Debug, Clone, Serialize)]
pub struct InviteView {
    /// Код для ввода руками.
    pub code: String,
    /// Содержимое QR-кода.
    pub link: String,
    /// Сколько секунд код действует.
    pub expires_in: u64,
}

/// Ответ телефону после подтверждения.
#[derive(Debug, Clone, Serialize)]
pub struct Grant {
    /// Имя компьютера.
    pub name: String,
    /// Токен телефона; ядро хранит только его хеш.
    pub token: String,
    /// Адреса компьютера.
    pub addresses: Vec<IpAddr>,
}

#[derive(Debug)]
struct Invite {
    code: String,
    issued: Instant,
    tries: u8,
}

#[derive(Debug)]
struct Pending {
    view: PendingView,
    answer: oneshot::Sender<bool>,
}

#[derive(Debug, Default)]
struct Live {
    invite: Option<Invite>,
    pending: HashMap<String, Pending>,
    fingerprint: Option<String>,
    /// Открытые соединения телефона рвутся, когда доступ отозван.
    sessions: HashMap<String, (CancellationToken, Option<Instant>)>,
}

/// Подключение телефонов.
#[derive(Debug, Clone)]
pub struct MobileService {
    pool: SqlitePool,
    printers: PrinterService,
    changes: ChangeFeed,
    dir: PathBuf,
    desired: Arc<watch::Sender<Desired>>,
    status: Arc<watch::Sender<ServerStatus>>,
    live: Arc<Mutex<Live>>,
}

impl MobileService {
    /// Создаёт сервис и читает сохранённую настройку.
    pub async fn new(
        pool: SqlitePool,
        printers: PrinterService,
        changes: ChangeFeed,
        dir: PathBuf,
    ) -> Result<Self, MobileError> {
        let enabled = pp_store::meta::get(&pool, KEY_ENABLED).await?.as_deref() == Some("1");
        let port = pp_store::meta::get(&pool, KEY_PORT)
            .await?
            .and_then(|text| text.parse().ok())
            .unwrap_or(DEFAULT_PORT);
        let service = Self {
            pool,
            printers,
            changes,
            dir,
            desired: Arc::new(watch::Sender::new(Desired { enabled, port })),
            status: Arc::new(watch::Sender::new(ServerStatus::Off)),
            live: Arc::default(),
        };
        if let Ok(certificate) = tokio::fs::read(service.certificate_path()).await {
            service.lock().fingerprint = Some(fingerprint(&certificate));
        }
        Ok(service)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Live> {
        self.live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Нужное состояние сервера.
    #[must_use]
    pub fn desired(&self) -> watch::Receiver<Desired> {
        self.desired.subscribe()
    }

    /// Сервер сообщает, что с ним.
    pub fn report(&self, status: ServerStatus) {
        self.status.send_replace(status);
        self.changes.touch("devices");
    }

    /// Что сейчас с сервером.
    #[must_use]
    pub fn status(&self) -> ServerStatus {
        *self.status.borrow()
    }

    /// Состояние для интерфейса.
    pub async fn view(&self) -> Result<MobileView, MobileError> {
        let desired = *self.desired.borrow();
        let devices = devices::list(&self.pool).await?;
        let live = self.lock();
        let mut pending: Vec<_> = live
            .pending
            .values()
            .map(|item| item.view.clone())
            .collect();
        pending.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(MobileView {
            enabled: desired.enabled,
            port: desired.port,
            status: *self.status.borrow(),
            addresses: local_addresses(),
            fingerprint: live.fingerprint.clone(),
            devices,
            pending,
        })
    }

    /// Включает или выключает доступ.
    pub async fn configure(&self, enabled: bool, port: u16) -> Result<(), MobileError> {
        if port < 1024 {
            return Err(MobileError::Port);
        }
        pp_store::meta::put(&self.pool, KEY_PORT, &port.to_string()).await?;
        pp_store::meta::put(&self.pool, KEY_ENABLED, if enabled { "1" } else { "0" }).await?;
        if !enabled {
            let mut live = self.lock();
            live.invite = None;
            live.pending.clear();
            for (_, (session, _)) in live.sessions.drain() {
                session.cancel();
            }
        }
        let wanted = Desired { enabled, port };
        if *self.desired.borrow() != wanted {
            // Интерфейс спрашивает состояние сразу: старое «работает» его обмануло бы.
            self.status.send_replace(ServerStatus::Off);
        }
        self.desired.send_replace(wanted);
        self.changes.touch("devices");
        Ok(())
    }

    /// Новый одноразовый код; прежний перестаёт действовать.
    pub fn invite(&self) -> Result<InviteView, MobileError> {
        let desired = *self.desired.borrow();
        let mut live = self.lock();
        let pin = live.fingerprint.clone().ok_or(MobileError::Disabled)?;
        if !desired.enabled {
            return Err(MobileError::Disabled);
        }
        let code = random_code();
        live.invite = Some(Invite {
            code: code.clone(),
            issued: Instant::now(),
            tries: 0,
        });
        let addresses = local_addresses()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(",");
        Ok(InviteView {
            link: format!(
                "printpilot://pair?v={PROTOCOL}&a={addresses}&p={}&f={pin}&c={code}",
                desired.port
            ),
            code,
            expires_in: CODE_LIFE.as_secs(),
        })
    }

    /// Телефон предъявил код: ждёт, пока его подтвердят на компьютере.
    pub async fn pair(
        &self,
        code: &str,
        name: &str,
        address: IpAddr,
    ) -> Result<Grant, MobileError> {
        let name: String = name
            .chars()
            .filter(|ch| !ch.is_control())
            .take(NAME_MAX_CHARS)
            .collect();
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(MobileError::Name);
        }
        let id = uuid::Uuid::new_v4().to_string();
        let (answer, confirmed) = oneshot::channel();
        {
            let mut live = self.lock();
            if !accept_code(&mut live.invite, code) {
                return Err(MobileError::Code);
            }
            live.pending.insert(
                id.clone(),
                Pending {
                    view: PendingView {
                        id: id.clone(),
                        name: name.clone(),
                        address,
                    },
                    answer,
                },
            );
        }
        self.changes.touch("devices");
        // Телефон мог закрыть приложение: запрос не должен висеть на экране.
        let _cleanup = PendingGuard(self, id.clone());
        let accepted = tokio::time::timeout(CONFIRM_WAIT, confirmed).await;
        if !matches!(accepted, Ok(Ok(true))) {
            return Err(MobileError::Declined);
        }

        let token = random_token();
        let now = now();
        let device = Device {
            id,
            name,
            created_at: now.clone(),
            last_seen_at: now,
        };
        devices::insert(&self.pool, &device, &hash(&token)).await?;
        tracing::info!(device = %device.id, "mobile device paired");
        Ok(Grant {
            name: computer_name(),
            token,
            addresses: local_addresses(),
        })
    }

    /// Ответ пользователя на запрос телефона.
    pub fn answer(&self, id: &str, accept: bool) -> Result<(), MobileError> {
        let pending = self.lock().pending.remove(id);
        self.changes.touch("devices");
        pending
            .ok_or(MobileError::NotFound)?
            .answer
            .send(accept)
            .map_err(|_| MobileError::NotFound)
    }

    /// Проверяет токен; возвращает сигнал, который оборвёт работу при отзыве.
    pub async fn authorize(&self, token: &str) -> Result<Option<CancellationToken>, MobileError> {
        if token.is_empty() || !self.desired.borrow().enabled {
            return Ok(None);
        }
        let Some(device) = devices::by_token(&self.pool, &hash(token)).await? else {
            return Ok(None);
        };
        let (session, stale) = {
            let mut live = self.lock();
            let (session, seen) = live
                .sessions
                .entry(device.id.clone())
                .or_insert_with(|| (CancellationToken::new(), None));
            let stale = seen.is_none_or(|at| at.elapsed() > SEEN_EVERY);
            if stale {
                *seen = Some(Instant::now());
            }
            (session.clone(), stale)
        };
        if stale {
            devices::seen(&self.pool, &device.id, &now()).await?;
        }
        Ok(Some(session))
    }

    /// Отзывает доступ и рвёт открытые соединения телефона.
    pub async fn revoke(&self, id: &str) -> Result<(), MobileError> {
        let removed = devices::remove(&self.pool, id).await?;
        if let Some((session, _)) = self.lock().sessions.remove(id) {
            session.cancel();
        }
        removed.then_some(()).ok_or(MobileError::NotFound)
    }

    fn certificate_path(&self) -> PathBuf {
        self.dir.join("server.der")
    }

    /// Сертификат сервера: создаётся один раз, иначе все телефоны пришлось бы
    /// подключать заново. Ключ лежит в системном хранилище.
    pub async fn identity(&self) -> Result<Identity, MobileError> {
        let path = self.certificate_path();
        let engine = &base64::engine::general_purpose::STANDARD;
        let stored = (
            tokio::fs::read(&path).await.ok(),
            self.printers.read_secret(SECRET).await?,
        );
        let identity = match stored {
            (Some(certificate), Some(key)) => Identity {
                certificate,
                key: engine.decode(key).map_err(|_| MobileError::Certificate)?,
            },
            _ => {
                let identity = issue().map_err(|_| MobileError::Certificate)?;
                self.printers
                    .put_secret(SECRET, engine.encode(&identity.key))
                    .await?;
                tokio::fs::create_dir_all(&self.dir)
                    .await
                    .map_err(|_| MobileError::Certificate)?;
                tokio::fs::write(&path, &identity.certificate)
                    .await
                    .map_err(|_| MobileError::Certificate)?;
                identity
            }
        };
        self.lock().fingerprint = Some(fingerprint(&identity.certificate));
        Ok(identity)
    }
}

/// Убирает запрос, который больше никто не ждёт.
struct PendingGuard<'a>(&'a MobileService, String);

impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        if self.0.lock().pending.remove(&self.1).is_some() {
            self.0.changes.touch("devices");
        }
    }
}

/// Верный код гасится сразу, неверный тратит попытку приглашения.
fn accept_code(invite: &mut Option<Invite>, code: &str) -> bool {
    let Some(current) = invite.as_mut() else {
        return false;
    };
    let fresh = current.issued.elapsed() < CODE_LIFE;
    // Сравниваются хеши: время ответа не подсказывает, сколько букв угадано.
    let matches = hash(&current.code) == hash(&code.trim().to_ascii_uppercase());
    current.tries += 1;
    if !fresh || matches || current.tries >= MAX_TRIES {
        *invite = None;
    }
    fresh && matches
}

fn issue() -> Result<Identity, rcgen::Error> {
    let now = std::time::SystemTime::now();
    let day = Duration::from_secs(86_400);
    let mut params = rcgen::CertificateParams::new(vec!["printpilot.local".to_owned()])?;
    params.not_before = (now - day).into();
    params.not_after = (now + day * 7300).into();
    params
        .distinguished_name
        .push(rcgen::DnType::CommonName, "PrintPilot Studio");
    let key = rcgen::KeyPair::generate()?;
    Ok(Identity {
        certificate: params.self_signed(&key)?.der().to_vec(),
        key: key.serialize_der(),
    })
}

fn fingerprint(certificate: &[u8]) -> String {
    format!("{:x}", Sha256::digest(certificate))
}

fn hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn random_token() -> String {
    let mut bytes = [0_u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn random_code() -> String {
    let mut bytes = [0_u8; 8];
    rand::rng().fill_bytes(&mut bytes);
    bytes
        .iter()
        .map(|byte| char::from(ALPHABET[usize::from(byte % 32)]))
        .collect()
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn computer_name() -> String {
    ["COMPUTERNAME", "HOSTNAME"]
        .iter()
        .find_map(|name| std::env::var(name).ok())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "PrintPilot Studio".to_owned())
}

/// Адреса компьютера в домашней сети, по одному на сетевую карту.
///
/// Основной маршрут для этого не годится: при включённом VPN он ведёт в туннель,
/// куда телефон не попадёт.
fn local_addresses() -> Vec<IpAddr> {
    let cards = if_addrs::get_if_addrs().unwrap_or_default();
    home_addresses(cards.into_iter().filter_map(|card| match card.addr {
        if_addrs::IfAddr::V4(v4) if card.is_oper_up() => Some((v4.ip, v4.prefixlen)),
        _ => None,
    }))
}

/// Отбирает адреса, до которых дотянется телефон. У туннеля VPN соседей нет:
/// его подсеть состоит из одного-двух адресов (/31, /32).
fn home_addresses(cards: impl Iterator<Item = (Ipv4Addr, u8)>) -> Vec<IpAddr> {
    let mut found: Vec<Ipv4Addr> = cards
        .filter(|(address, prefix)| address.is_private() && *prefix < 31)
        .map(|(address, _)| address)
        .collect();
    // Домашние роутеры раздают 192.168.*: он первый, его и вводят руками.
    found.sort_by_key(|address| (address.octets()[0] != 192, *address));
    found.dedup();
    found.into_iter().map(IpAddr::V4).collect()
}

/// Адрес домашней сети или этого же компьютера: из интернета сервер недоступен,
/// даже если роутер пробросил порт.
#[must_use]
pub fn is_home(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => {
            address.is_private() || address.is_loopback() || address.is_link_local()
        }
        IpAddr::V6(address) => address
            .to_ipv4_mapped()
            .map_or_else(|| address.is_loopback(), |mapped| is_home(mapped.into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invite() -> Option<Invite> {
        Some(Invite {
            code: "ABCD2345".into(),
            issued: Instant::now(),
            tries: 0,
        })
    }

    #[test]
    fn code_works_once_and_ignores_case() {
        let mut current = invite();
        assert!(accept_code(&mut current, " abcd2345 "));
        assert!(!accept_code(&mut current, "ABCD2345"));
    }

    #[test]
    fn guessing_burns_the_invite() {
        let mut current = invite();
        for _ in 0..MAX_TRIES {
            assert!(!accept_code(&mut current, "WRONG"));
        }
        assert!(!accept_code(&mut current, "ABCD2345"));
    }

    #[test]
    fn expired_code_is_rejected() {
        let mut current = invite();
        if let Some(invite) = current.as_mut() {
            let Some(past) = Instant::now().checked_sub(CODE_LIFE) else {
                return;
            };
            invite.issued = past;
        }
        assert!(!accept_code(&mut current, "ABCD2345"));
    }

    #[test]
    fn invite_skips_vpn_tunnels() {
        let cards = [
            ("10.78.216.91", 32),
            ("172.20.0.1", 20),
            ("127.0.0.1", 8),
            ("169.254.7.7", 16),
            ("192.168.0.142", 24),
        ]
        .map(|(address, prefix)| (address.parse().expect("ip"), prefix));
        let expected: [IpAddr; 2] =
            ["192.168.0.142", "172.20.0.1"].map(|address| address.parse().expect("ip"));
        assert_eq!(home_addresses(cards.into_iter()), expected);
    }

    #[test]
    fn only_home_addresses_are_served() {
        for home in [
            "192.168.1.5",
            "10.0.0.2",
            "172.16.4.4",
            "127.0.0.1",
            "::ffff:192.168.1.5",
        ] {
            assert!(is_home(home.parse().expect("ip")), "{home}");
        }
        for foreign in ["8.8.8.8", "172.32.0.1", "2001:db8::1", "::ffff:8.8.8.8"] {
            assert!(!is_home(foreign.parse().expect("ip")), "{foreign}");
        }
    }
}
