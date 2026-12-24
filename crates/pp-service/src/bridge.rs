//! Приём печати из Bambu Studio: виртуальный принтер на этом же компьютере.
//!
//! Bambu Studio подключается к `127.0.0.1` как к обычному принтеру в локальной
//! сети. MQTT и FTPS передаются настоящему принтеру без задержки: файл уходит
//! на принтер в тот же момент, пока его копия пишется на диск. Из копии история
//! берёт план слайсера, время и картинку модели.
//!
//! Код доступа проверяет сам принтер: мост его не хранит и не сообщает. Слушаем
//! только `127.0.0.1`; за принтером остаётся закреплённый сертификат.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use rumqttc::tokio_rustls::{TlsAcceptor, TlsConnector};
use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader,
};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::printer_files::{FTPS_PORT, connect, passive_port};
use crate::printers::{PrinterError, PrinterService};

const MQTT_PORT: u16 = 8883;
const BIND_PORT: u16 = 3000;
const BIND_TLS_PORT: u16 = 3002;
/// Порт, на котором Bambu Studio ждёт объявления принтеров.
const SSDP_PORT: u16 = 2021;
const ANNOUNCE: Duration = Duration::from_secs(10);
const HANDSHAKE: Duration = Duration::from_secs(15);
/// Полный отчёт принтера — десятки килобайт; всё, что больше, — не MQTT Bambu.
const MAX_PACKET: usize = 8 * 1024 * 1024;
const MAX_LINE: u64 = 4096;
/// Копия больше этого не сохраняется, но печать продолжается.
const MAX_COPY: u64 = 1024 * 1024 * 1024;
/// Сколько принятых файлов держать до начала печати.
const KEEP_UPLOADS: usize = 4;
/// Пауза перед новой попыткой открыть приём.
const RETRY: Duration = Duration::from_secs(15);
/// Через столько после команды старта имя файла больше ничего не доказывает.
const START_WINDOW: Duration = Duration::from_secs(30 * 60);
/// Ключ `app_meta`: принтер, для которого включён приём.
const META_PRINTER: &str = "bridge_printer";
const STUDIO_CERTIFICATES: &str = r"C:\Program Files\Bambu Studio\resources\cert\printer.cer";

/// Принятый от Bambu Studio файл задания.
#[derive(Debug, Clone)]
pub(crate) struct Upload {
    printer_id: String,
    /// Имя файла на принтере.
    file: String,
    pub(crate) path: PathBuf,
    /// Название, пластина и время команды старта.
    started: Option<(Option<String>, Option<u32>, Instant)>,
}

impl Upload {
    pub(crate) fn plate(&self) -> Option<u32> {
        self.started.as_ref().and_then(|(_, plate, _)| *plate)
    }
}

/// Очередь принятых файлов: мост кладёт, история забирает.
#[derive(Debug, Clone, Default)]
pub(crate) struct Uploads(Arc<Mutex<Vec<Upload>>>);

impl Uploads {
    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Upload>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn push(&self, upload: Upload) {
        let mut items = self.lock();
        // Тот же файл отправили ещё раз: прежняя копия устарела.
        items.retain(|known| {
            let same = known.printer_id == upload.printer_id && known.file == upload.file;
            if same {
                let _ = std::fs::remove_file(&known.path);
            }
            !same
        });
        items.push(upload);
        while items.len() > KEEP_UPLOADS {
            let _ = std::fs::remove_file(items.remove(0).path);
        }
    }

    /// Отмечает файл, который Bambu Studio велела печатать.
    fn start(&self, printer_id: &str, print: &Value) {
        let text = |key: &str| print.get(key).and_then(Value::as_str);
        let Some(url) = text("url") else { return };
        let name = percent_decode(url.rsplit('/').next().unwrap_or(url));
        let plate = text("param")
            .and_then(|param| param.rsplit_once("plate_"))
            .and_then(|(_, rest)| rest.strip_suffix(".gcode")?.parse().ok());
        if let Some(upload) = self
            .lock()
            .iter_mut()
            .rev()
            .find(|upload| upload.printer_id == printer_id && upload.file == name)
        {
            let task = text("subtask_name").map(str::to_owned);
            upload.started = Some((task, plate, Instant::now()));
        }
    }

    /// Файл печати, о которой сообщил принтер.
    pub(crate) fn find(&self, printer_id: &str, name: Option<&str>) -> Option<Upload> {
        let name = name?;
        self.lock()
            .iter()
            .rev()
            .find(|upload| {
                upload.printer_id == printer_id
                    && upload.started.as_ref().is_some_and(|(task, _, at)| {
                        at.elapsed() < START_WINDOW
                            && (task.as_deref() == Some(name) || stem(&upload.file) == stem(name))
                    })
            })
            .cloned()
    }

    pub(crate) fn forget(&self, path: &Path) {
        self.lock().retain(|upload| upload.path != path);
        let _ = std::fs::remove_file(path);
    }
}

fn stem(name: &str) -> &str {
    let name = name.strip_suffix(".3mf").unwrap_or(name);
    name.strip_suffix(".gcode").unwrap_or(name)
}

fn percent_decode(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, tail @ ..] = rest {
        let code = (*first == b'%')
            .then(|| std::str::from_utf8(tail.get(..2)?).ok())
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        bytes.push(code.unwrap_or(*first));
        rest = if code.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Состояние приёма печати для экрана настроек.
#[derive(Debug, Clone, Default, Serialize)]
pub struct BridgeView {
    /// Принтер, для которого включён приём.
    pub printer_id: Option<String>,
    /// Порты открыты, можно подключаться.
    pub listening: bool,
    /// Почему не работает: `ports_busy`, `printer_unavailable`, `certificate`.
    pub error: Option<&'static str>,
    /// Имя принтера в Bambu Studio.
    pub name: Option<String>,
    /// Адрес для ручного добавления.
    pub address: Option<IpAddr>,
    /// Серийный номер виртуального принтера.
    pub serial: Option<String>,
    /// Добавлен ли сертификат в Bambu Studio; `None` — программа не найдена.
    pub trusted: Option<bool>,
    /// Команда, которая добавляет сертификат (PowerShell от администратора).
    pub trust_command: Option<String>,
    /// Файл сертификата.
    pub certificate_path: Option<PathBuf>,
    /// Bambu Studio сейчас подключена.
    pub connected: bool,
    /// Режим разработчика на принтере; `None` — принтер ещё не сообщил.
    pub developer_mode: Option<bool>,
    /// Последний принятый файл.
    pub last_file: Option<String>,
}

#[derive(Debug, Default)]
struct Live {
    view: BridgeView,
    clients: usize,
    stop: Option<CancellationToken>,
}

/// Виртуальный принтер для Bambu Studio.
#[derive(Debug, Clone)]
pub struct BridgeService {
    printers: PrinterService,
    pool: sqlx::SqlitePool,
    dir: PathBuf,
    uploads: Uploads,
    live: Arc<Mutex<Live>>,
    /// Включение и выключение выполняются по одному.
    gate: Arc<tokio::sync::Mutex<()>>,
    stop: CancellationToken,
}

/// Где сейчас принтер и какому сертификату верить.
type Target = (IpAddr, TlsConnector);

/// Узнаёт [`Target`] на каждое соединение: роутер мог выдать принтеру новый адрес.
type Route = Box<
    dyn Fn() -> Pin<Box<dyn Future<Output = Result<Target, PrinterError>> + Send>> + Send + Sync,
>;

fn route(printers: PrinterService, id: String) -> Route {
    Box::new(move || {
        let (printers, id) = (printers.clone(), id.clone());
        Box::pin(async move {
            let (address, _, pin) = printers.lan_access(&id).await?;
            Ok((address, crate::printer_bambu::pinned_connector(&pin)?))
        })
    })
}

/// Всё, что нужно одному соединению.
struct Relay {
    printer_id: String,
    route: Route,
    mqtt_port: u16,
    ftps_port: u16,
    acceptor: TlsAcceptor,
    /// curl в Bambu Studio умеет FTPS только с TLS 1.2, как у принтера.
    ftps_acceptor: TlsAcceptor,
    serial: String,
    alias: String,
    name: String,
    model: String,
    dir: PathBuf,
    uploads: Uploads,
    live: Arc<Mutex<Live>>,
}

impl BridgeService {
    /// Создаёт сервис; приём начинается в [`Self::resume`].
    #[must_use]
    pub fn new(
        printers: PrinterService,
        pool: sqlx::SqlitePool,
        history: &crate::HistoryService,
        dir: PathBuf,
        stop: CancellationToken,
    ) -> Self {
        Self {
            printers,
            pool,
            dir,
            uploads: history.uploads(),
            live: Arc::default(),
            gate: Arc::default(),
            stop,
        }
    }

    fn live(&self) -> std::sync::MutexGuard<'_, Live> {
        lock(&self.live)
    }

    /// Возвращает приём печати, включённый в прошлый раз, и следит за ним до остановки.
    ///
    /// Адрес облачного принтера становится известен не сразу после запуска, а порты
    /// может держать закрывающаяся программа, поэтому неудача повторяется.
    pub async fn resume(&self) {
        // Копии прошлого сеанса ни с чем уже не связать.
        let _ = tokio::fs::remove_dir_all(self.dir.join("incoming")).await;
        match pp_store::meta::get(&self.pool, META_PRINTER).await {
            // Принтер могли удалить, а выключить приём не успели.
            Ok(Some(id))
                if !id.is_empty() && matches!(self.printers.registered(&id).await, Ok(false)) =>
            {
                self.forget(&id).await;
            }
            Ok(Some(id)) if !id.is_empty() => {
                let _gate = self.gate.lock().await;
                self.launch(id).await;
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "bridge settings were not read"),
        }
        loop {
            tokio::select! {
                () = self.stop.cancelled() => return,
                () = tokio::time::sleep(RETRY) => {}
            }
            let _gate = self.gate.lock().await;
            let failed = {
                let live = self.live();
                let retry = live.view.error.is_some_and(|code| code != "certificate");
                retry.then(|| live.view.printer_id.clone()).flatten()
            };
            if let Some(id) = failed {
                self.launch(id).await;
            }
        }
    }

    /// Текущее состояние.
    pub async fn view(&self) -> BridgeView {
        let mut view = self.live().view.clone();
        if let Some(path) = view.certificate_path.clone() {
            let studio = Path::new(STUDIO_CERTIFICATES);
            let installed = tokio::fs::read_to_string(studio).await.ok();
            let ours = tokio::fs::read_to_string(&path).await.ok();
            if let (Some(installed), Some(ours)) = (installed, ours) {
                let flat = |text: &str| text.split_whitespace().collect::<String>();
                let trusted = flat(&installed).contains(&flat(&ours));
                view.trusted = Some(trusted);
                if !trusted {
                    view.trust_command = Some(trust_command(studio, &path));
                }
            }
        }
        view
    }

    /// Включает приём для принтера или выключает (`None`).
    pub async fn select(&self, printer_id: Option<String>) -> Result<BridgeView, PrinterError> {
        let _gate = self.gate.lock().await;
        if let Some(id) = &printer_id {
            self.printers.snapshot(id)?;
        }
        pp_store::meta::put(
            &self.pool,
            META_PRINTER,
            printer_id.as_deref().unwrap_or(""),
        )
        .await?;
        let previous = std::mem::take(&mut *self.live());
        if let Some(stop) = previous.stop {
            stop.cancel();
            // Порты освобождаются, когда завершатся задачи прежнего приёма.
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        if let Some(id) = printer_id {
            self.launch(id).await;
        }
        Ok(self.view().await)
    }

    /// Выключает приём, если он включён для этого, уже удалённого, принтера.
    pub async fn forget(&self, printer_id: &str) {
        let result = match pp_store::meta::get(&self.pool, META_PRINTER).await {
            Ok(Some(id)) if id == printer_id => self.select(None).await.map(drop),
            Ok(_) => Ok(()),
            Err(error) => Err(error.into()),
        };
        if let Err(error) = result {
            tracing::warn!(%error, "bridge of a removed printer was not turned off");
        }
    }

    async fn launch(&self, id: String) {
        self.live().view.printer_id = Some(id.clone());
        let result = self.open(&id).await;
        let mut live = self.live();
        match result {
            Ok(stop) => {
                live.view.listening = true;
                live.view.error = None;
                live.stop = Some(stop);
            }
            Err(code) => {
                if live.view.error != Some(code) {
                    tracing::warn!(code, "print bridge did not start");
                }
                live.view.error = Some(code);
            }
        }
    }

    async fn open(&self, id: &str) -> Result<CancellationToken, &'static str> {
        let unavailable = |error: PrinterError| {
            tracing::debug!(%error, "bridge printer is unavailable");
            "printer_unavailable"
        };
        let snapshot = self.printers.snapshot(id).map_err(unavailable)?;
        let route = route(self.printers.clone(), id.to_owned());
        // Без адреса, кода или отпечатка открывать порты рано.
        route().await.map_err(unavailable)?;
        let printer = snapshot.printer;
        let alias = alias(&printer.serial);
        let identity = self.identity(id, &alias).await.map_err(|error| {
            tracing::warn!(%error, "bridge certificate was not created");
            "certificate"
        })?;
        let relay = Arc::new(Relay {
            printer_id: id.to_owned(),
            route,
            mqtt_port: MQTT_PORT,
            ftps_port: FTPS_PORT,
            acceptor: identity.acceptor(rustls::ALL_VERSIONS)?,
            ftps_acceptor: identity.acceptor(&[&rustls::version::TLS12])?,
            name: format!("PrintPilot · {}", printer.name),
            model: model_code(printer.model.as_deref(), &printer.serial).to_owned(),
            serial: printer.serial,
            alias,
            dir: self.dir.join("incoming"),
            uploads: self.uploads.clone(),
            live: self.live.clone(),
        });
        tokio::fs::create_dir_all(&relay.dir)
            .await
            .map_err(|_| "certificate")?;
        let mut sockets = Vec::new();
        for port in [MQTT_PORT, FTPS_PORT, BIND_PORT, BIND_TLS_PORT] {
            let socket = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
                .await
                .map_err(|_| "ports_busy")?;
            sockets.push(socket);
        }
        let stop = self.stop.child_token();
        {
            let view = &mut self.live().view;
            view.name = Some(relay.name.clone());
            view.serial = Some(relay.alias.clone());
            view.address = Some(IpAddr::V4(Ipv4Addr::LOCALHOST));
            view.certificate_path = Some(self.certificate_path(id));
        }
        let kinds = [Kind::Mqtt, Kind::Ftps, Kind::Bind, Kind::BindTls];
        for (socket, kind) in sockets.into_iter().zip(kinds) {
            tokio::spawn(serve(socket, kind, relay.clone(), stop.clone()));
        }
        tokio::spawn(announce(relay, stop.clone()));
        Ok(stop)
    }

    fn certificate_path(&self, id: &str) -> PathBuf {
        let name = format!("{:x}", Sha256::digest(id.as_bytes()));
        self.dir.join(format!("{}.pem", &name[..16]))
    }

    /// Сертификат виртуального принтера; ключ лежит в системном хранилище.
    ///
    /// Ключ удостоверяющего сертификата нигде не сохраняется: добавленный в
    /// Bambu Studio сертификат нельзя использовать, чтобы выписать ещё один.
    async fn identity(&self, id: &str, alias: &str) -> Result<Identity, PrinterError> {
        let path = self.certificate_path(id);
        let leaf_path = path.with_extension("der");
        let secret = format!("bridge-{id}");
        let stored = (
            tokio::fs::read(&leaf_path).await.ok(),
            self.printers.read_secret(&secret).await?,
        );
        if let (Some(leaf), Some(key)) = stored {
            let key = base64::engine::general_purpose::STANDARD.decode(key).ok();
            if let Some(identity) = key.map(|key| Identity { leaf, key }) {
                if path.exists() && identity.acceptor(rustls::ALL_VERSIONS).is_ok() {
                    return Ok(identity);
                }
            }
        }
        let (authority, identity) = issue(alias).map_err(|_| PrinterError::Tls)?;
        let key = base64::engine::general_purpose::STANDARD.encode(&identity.key);
        let io = |_| PrinterError::Invalid;
        tokio::fs::create_dir_all(&self.dir).await.map_err(io)?;
        self.printers.put_secret(&secret, key).await?;
        tokio::fs::write(&leaf_path, &identity.leaf)
            .await
            .map_err(io)?;
        tokio::fs::write(&path, pem(&authority)).await.map_err(io)?;
        Ok(identity)
    }
}

fn lock(live: &Mutex<Live>) -> std::sync::MutexGuard<'_, Live> {
    live.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Сертификат и ключ (PKCS#8), с которыми отвечает виртуальный принтер.
struct Identity {
    leaf: Vec<u8>,
    key: Vec<u8>,
}

impl Identity {
    fn acceptor(
        &self,
        versions: &[&'static rustls::SupportedProtocolVersion],
    ) -> Result<TlsAcceptor, &'static str> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(versions)
            .map_err(|_| "certificate")?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(self.leaf.clone())],
                PrivatePkcs8KeyDer::from(self.key.clone()).into(),
            )
            .map_err(|_| "certificate")?;
        Ok(TlsAcceptor::from(Arc::new(config)))
    }
}

/// Выписывает удостоверяющий сертификат и сертификат на серийный номер.
fn issue(alias: &str) -> Result<(Vec<u8>, Identity), rcgen::Error> {
    use rcgen::{
        BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair,
        KeyUsagePurpose,
    };
    let now = std::time::SystemTime::now();
    let day = Duration::from_secs(86_400);
    let mut root = CertificateParams::new(Vec::new())?;
    root.not_before = (now - day).into();
    root.not_after = (now + day * 3650).into();
    root.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    root.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    root.distinguished_name
        .push(DnType::CommonName, format!("PrintPilot {alias}"));
    let root_key = KeyPair::generate()?;
    let authority = root.self_signed(&root_key)?;

    let names = vec![
        alias.to_owned(),
        "localhost".to_owned(),
        "127.0.0.1".to_owned(),
    ];
    let mut leaf = CertificateParams::new(names)?;
    leaf.not_before = (now - day).into();
    leaf.not_after = (now + day * 3650).into();
    leaf.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    leaf.extended_key_usages = vec![
        ExtendedKeyUsagePurpose::ServerAuth,
        ExtendedKeyUsagePurpose::ClientAuth,
    ];
    leaf.distinguished_name.push(DnType::CommonName, alias);
    let key = KeyPair::generate()?;
    let signed = leaf.signed_by(&key, &authority, &root_key)?;
    let identity = Identity {
        leaf: signed.der().to_vec(),
        key: key.serialize_der(),
    };
    Ok((authority.der().to_vec(), identity))
}

fn pem(der: &[u8]) -> String {
    let body = base64::engine::general_purpose::STANDARD.encode(der);
    let mut text = String::from("-----BEGIN CERTIFICATE-----\n");
    let mut rest = body.as_str();
    while !rest.is_empty() {
        let (line, tail) = rest.split_at(rest.len().min(64));
        text.push_str(line);
        text.push('\n');
        rest = tail;
    }
    text.push_str("-----END CERTIFICATE-----\n");
    text
}

/// Копия исходного файла и добавление сертификата в конец.
fn trust_command(studio: &Path, ours: &Path) -> String {
    let quote = |path: &Path| format!("'{}'", path.display().to_string().replace('\'', "''"));
    let (studio, ours) = (quote(studio), quote(ours));
    format!(
        "$c = {studio}; if (-not (Test-Path \"$c.bak\")) {{ Copy-Item $c \"$c.bak\" }}; \
         Add-Content $c (\"`n\" + (Get-Content -Raw {ours}))"
    )
}

/// Серийный номер виртуального принтера: та же длина и модель, другой номер.
fn alias(serial: &str) -> String {
    let keep = serial.len().min(5);
    let digest = format!(
        "{:X}",
        Sha256::digest(format!("printpilot:{serial}").as_bytes())
    );
    let tail: String = digest.chars().cycle().take(serial.len() - keep).collect();
    format!("{}{tail}", &serial[..keep])
}

/// Код модели, которым представляется принтер в сети.
fn model_code<'a>(model: Option<&'a str>, serial: &str) -> &'a str {
    let known = model.unwrap_or_default().trim();
    let plain: String = known
        .to_ascii_uppercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    match plain.trim_start_matches("BAMBULAB") {
        "X1CARBON" | "X1C" => "BL-P001",
        "X1" => "BL-P002",
        "X1E" => "C13",
        "P1P" => "C11",
        "P1S" => "C12",
        "P2S" => "N7",
        "A1" => "N2S",
        "A1MINI" => "N1",
        "H2D" => "O1D",
        "H2S" => "O1S",
        // Модель не указана: её выдаёт начало серийного номера.
        "" => match serial.get(..3) {
            Some("00M") => "BL-P001",
            Some("01S") => "C11",
            Some("030") => "N1",
            Some("039") => "N2S",
            _ => "C12",
        },
        _ => known,
    }
}

#[derive(Debug, Clone, Copy)]
enum Kind {
    Mqtt,
    Ftps,
    Bind,
    BindTls,
}

async fn serve(socket: TcpListener, kind: Kind, relay: Arc<Relay>, stop: CancellationToken) {
    let mut sessions = JoinSet::new();
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            Some(_) = sessions.join_next() => {}
            accepted = socket.accept() => {
                let Ok((client, _)) = accepted else {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                let relay = relay.clone();
                sessions.spawn(async move {
                    let result = match kind {
                        Kind::Mqtt => relay.mqtt(client).await,
                        Kind::Ftps => relay.ftps(client).await,
                        Kind::Bind => relay.bind(client).await,
                        Kind::BindTls => match relay.accept(&relay.acceptor, client).await {
                            Ok(client) => relay.bind(client).await,
                            Err(error) => Err(error),
                        },
                    };
                    if let Err(error) = result {
                        tracing::info!(?kind, %error, "bridge session ended");
                    }
                });
            }
        }
    }
}

/// Объявляет принтер программе на этом компьютере; в сеть ничего не уходит.
async fn announce(relay: Arc<Relay>, stop: CancellationToken) {
    let Ok(socket) = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await else {
        return;
    };
    let text = relay.notify();
    let target = SocketAddr::from((Ipv4Addr::LOCALHOST, SSDP_PORT));
    let mut tick = tokio::time::interval(ANNOUNCE);
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            _ = tick.tick() => {
                // Bambu Studio не запущена — слушать некому, это не ошибка.
                let _ = socket.send_to(text.as_bytes(), target).await;
            }
        }
    }
}

impl Relay {
    fn notify(&self) -> String {
        // Перевод строки в имени стал бы отдельным заголовком.
        let name: String = self.name.chars().filter(|c| !c.is_control()).collect();
        format!(
            "NOTIFY * HTTP/1.1\r\nHOST: 239.255.255.250:1990\r\nServer: UPnP/1.0\r\n\
             Location: 127.0.0.1\r\nNT: urn:bambulab-com:device:3dprinter:1\r\nNTS: ssdp:alive\r\n\
             USN: {}\r\nCache-Control: max-age=1800\r\nDevModel.bambu.com: {}\r\n\
             DevName.bambu.com: {name}\r\nDevSignal.bambu.com: -44\r\nDevConnect.bambu.com: lan\r\n\
             DevBind.bambu.com: free\r\nDevseclink.bambu.com: secure\r\nDevInf.bambu.com: eth0\r\n\
             DevVersion.bambu.com: 01.00.00.00\r\nDevCap.bambu.com: 1\r\n\r\n",
            self.alias, self.model
        )
    }

    async fn accept(
        &self,
        acceptor: &TlsAcceptor,
        client: TcpStream,
    ) -> Result<rumqttc::tokio_rustls::server::TlsStream<TcpStream>, PrinterError> {
        let _ = client.set_nodelay(true);
        tokio::time::timeout(HANDSHAKE, acceptor.accept(client))
            .await
            .map_err(|_| PrinterError::Timeout)?
            .map_err(|_| PrinterError::Tls)
    }

    async fn dial(
        &self,
        (address, connector): &Target,
        port: u16,
    ) -> Result<rumqttc::tokio_rustls::client::TlsStream<TcpStream>, PrinterError> {
        secure(*address, connector, connect(*address, port).await?).await
    }

    /// Ответ на «что ты за принтер» при ручном добавлении по адресу.
    async fn bind(
        &self,
        mut client: impl AsyncRead + AsyncWrite + Unpin,
    ) -> Result<(), PrinterError> {
        let mut head = [0; 4];
        let work = async {
            client.read_exact(&mut head).await?;
            let length = usize::from(u16::from_le_bytes([head[2], head[3]]));
            if head[..2] != [0xA5, 0xA5] || !(6..=4096).contains(&length) {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            let mut body = vec![0; length - 4];
            client.read_exact(&mut body).await?;
            let answer = json!({"login": {
                "bind": "free", "command": "detect", "connect": "lan", "dev_cap": 1,
                "id": self.alias, "model": self.model, "name": self.name,
                "sequence_id": 3021, "version": "01.00.00.00",
            }})
            .to_string();
            let total = u16::try_from(answer.len() + 6).unwrap_or(u16::MAX);
            let mut frame = vec![0xA5, 0xA5];
            frame.extend_from_slice(&total.to_le_bytes());
            frame.extend_from_slice(answer.as_bytes());
            frame.extend_from_slice(&[0xA7, 0xA7]);
            client.write_all(&frame).await?;
            client.shutdown().await
        };
        tokio::time::timeout(HANDSHAKE, work)
            .await
            .map_err(|_| PrinterError::Timeout)?
            .map_err(|_: std::io::Error| PrinterError::Network)
    }

    /// MQTT: пакеты идут как есть, меняется только серийный номер.
    async fn mqtt(&self, client: TcpStream) -> Result<(), PrinterError> {
        let client = self.accept(&self.acceptor, client).await?;
        let printer = self.dial(&(self.route)().await?, self.mqtt_port).await?;
        let _online = Online::new(&self.live);
        let (client_read, client_write) = tokio::io::split(client);
        let (printer_read, mut printer_write) = tokio::io::split(printer);
        let client_write = tokio::sync::Mutex::new(client_write);
        let (mut client_read, mut printer_read) =
            (BufReader::new(client_read), BufReader::new(printer_read));
        let up = async {
            while let Some(mut packet) = packet(&mut client_read).await? {
                replace(&mut packet, self.alias.as_bytes(), self.serial.as_bytes());
                if let Some(answer) = self.inspect(&packet) {
                    client_write.lock().await.write_all(&answer).await?;
                    continue;
                }
                printer_write.write_all(&packet).await?;
                printer_write.flush().await?;
            }
            Ok::<(), std::io::Error>(())
        };
        let down = async {
            while let Some(mut packet) = packet(&mut printer_read).await? {
                self.watch(&packet);
                replace(&mut packet, self.serial.as_bytes(), self.alias.as_bytes());
                let mut write = client_write.lock().await;
                write.write_all(&packet).await?;
                write.flush().await?;
            }
            Ok::<(), std::io::Error>(())
        };
        // Закрылась любая сторона — закрываем обе, как при прямом соединении.
        tokio::select! { result = up => result, result = down => result }
            .map_err(|_| PrinterError::Network)
    }

    /// Смотрит команду Bambu Studio. `Some` — команда не передаётся принтеру,
    /// а клиенту уходит этот ответ.
    fn inspect(&self, packet: &[u8]) -> Option<Vec<u8>> {
        let (qos, id, payload) = publish(packet)?;
        let value: Value = serde_json::from_slice(payload).ok()?;
        let print = value.get("print")?;
        match print.get("command")?.as_str()? {
            "project_file" => {
                self.uploads.start(&self.printer_id, print);
                None
            }
            // Свободный G-code через PrintPilot не проходит ни от кого.
            "gcode_line" => Some(match (qos, id) {
                (1, Some([high, low])) => vec![0x40, 2, high, low],
                (2, Some([high, low])) => vec![0x50, 2, high, low],
                _ => Vec::new(),
            }),
            _ => None,
        }
    }

    /// Режим разработчика принтер сообщает битом поля `fun`.
    fn watch(&self, packet: &[u8]) {
        if !packet.windows(5).any(|part| part == b"\"fun\"") {
            return;
        }
        let fun = publish(packet)
            .and_then(|(_, _, payload)| serde_json::from_slice::<Value>(payload).ok())
            .and_then(|value| u64::from_str_radix(value.pointer("/print/fun")?.as_str()?, 16).ok());
        if let Some(fun) = fun {
            lock(&self.live).view.developer_mode = Some(fun & 0x2000_0000 == 0);
        }
    }

    /// FTPS: команды и файлы передаются принтеру, файл попутно копируется.
    async fn ftps(&self, client: TcpStream) -> Result<(), PrinterError> {
        let network = |_| PrinterError::Network;
        let client = self.accept(&self.ftps_acceptor, client).await?;
        // Канал данных идёт туда же, куда управляющий, даже если адрес сменится.
        let target = (self.route)().await?;
        let printer = self.dial(&target, self.ftps_port).await?;
        let (client_read, mut client_write) = tokio::io::split(client);
        let (printer_read, mut printer_write) = tokio::io::split(printer);
        let mut commands = BufReader::new(client_read);
        let mut replies = BufReader::new(printer_read);
        let mut data: Option<(TcpListener, TcpStream)> = None;
        relay_reply(&mut replies, &mut client_write).await?;
        while let Some(command) = line(&mut commands).await? {
            let text = String::from_utf8_lossy(&command).into_owned();
            let (verb, argument) = text
                .trim_end()
                .split_once(' ')
                .unwrap_or((text.trim_end(), ""));
            let verb = verb.to_ascii_uppercase();
            match verb.as_str() {
                "PASV" | "EPSV" => {
                    printer_write
                        .write_all(b"PASV\r\n")
                        .await
                        .map_err(network)?;
                    printer_write.flush().await.map_err(network)?;
                    let (code, answer) = reply(&mut replies).await?;
                    let Some(port) = (code == 227)
                        .then(|| passive_port(&String::from_utf8_lossy(&answer)))
                        .flatten()
                    else {
                        send(&mut client_write, &answer).await?;
                        continue;
                    };
                    let upstream = connect(target.0, port).await?;
                    let local = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
                        .await
                        .map_err(network)?;
                    let port = local.local_addr().map_err(network)?.port();
                    data = Some((local, upstream));
                    let [high, low] = port.to_be_bytes();
                    let answer = if verb == "PASV" {
                        format!("227 Entering Passive Mode (127,0,0,1,{high},{low}).\r\n")
                    } else {
                        format!("229 Entering Extended Passive Mode (|||{port}|)\r\n")
                    };
                    send(&mut client_write, answer.as_bytes()).await?;
                }
                // Активный режим заставил бы принтер соединяться с нами.
                "PORT" | "EPRT" => {
                    send(&mut client_write, b"502 Use passive mode.\r\n").await?;
                }
                "STOR" | "APPE" | "RETR" | "LIST" | "NLST" | "MLSD" => {
                    let Some((local, upstream)) = data.take() else {
                        send(&mut client_write, b"425 Use PASV first.\r\n").await?;
                        continue;
                    };
                    printer_write.write_all(&command).await.map_err(network)?;
                    printer_write.flush().await.map_err(network)?;
                    let code = relay_reply(&mut replies, &mut client_write).await?;
                    if !matches!(code, 125 | 150) {
                        continue;
                    }
                    let download = async {
                        let (socket, _) = tokio::time::timeout(HANDSHAKE, local.accept())
                            .await
                            .map_err(|_| PrinterError::Timeout)?
                            .map_err(network)?;
                        self.accept(&self.ftps_acceptor, socket).await
                    };
                    let (mut studio, mut upstream) =
                        tokio::try_join!(download, secure(target.0, &target.1, upstream))?;
                    let copy = if verb == "STOR" {
                        let mut copy = Copy::create(&self.dir).await;
                        let clean = pump(&mut studio, &mut upstream, copy.as_mut()).await?;
                        if clean {
                            finish(&mut upstream).await;
                        }
                        copy
                    } else if verb == "APPE" {
                        pump(&mut studio, &mut upstream, None).await?;
                        finish(&mut upstream).await;
                        None
                    } else {
                        // Прошивка рвёт канал без close_notify: файл при этом цел.
                        pump(&mut upstream, &mut studio, None).await?;
                        finish(&mut studio).await;
                        None
                    };
                    drop((studio, upstream));
                    // Копию фиксируем до ответа: сразу за ним придёт команда старта.
                    let (code, answer) = reply(&mut replies).await?;
                    if let Some(copy) = copy {
                        let file = argument.rsplit('/').next().unwrap_or(argument).trim();
                        self.keep(copy, file, (200..300).contains(&code)).await;
                    }
                    send(&mut client_write, &answer).await?;
                }
                _ => {
                    printer_write.write_all(&command).await.map_err(network)?;
                    printer_write.flush().await.map_err(network)?;
                    relay_reply(&mut replies, &mut client_write).await?;
                    if verb == "QUIT" {
                        break;
                    }
                }
            }
        }
        let _ = client_write.shutdown().await;
        Ok(())
    }

    async fn keep(&self, copy: Copy, file: &str, accepted: bool) {
        let path = copy.path.clone();
        if !(copy.finish().await && accepted && file.ends_with(".3mf")) {
            let _ = tokio::fs::remove_file(path).await;
            return;
        }
        lock(&self.live).view.last_file = Some(file.to_owned());
        self.uploads.push(Upload {
            printer_id: self.printer_id.clone(),
            file: file.to_owned(),
            path,
            started: None,
        });
    }
}

/// TLS к принтеру поверх открытого соединения.
async fn secure(
    address: IpAddr,
    connector: &TlsConnector,
    socket: TcpStream,
) -> Result<rumqttc::tokio_rustls::client::TlsStream<TcpStream>, PrinterError> {
    let _ = socket.set_nodelay(true);
    let server = ServerName::IpAddress(address.into());
    tokio::time::timeout(HANDSHAKE, connector.connect(server, socket))
        .await
        .map_err(|_| PrinterError::Timeout)?
        .map_err(|_| PrinterError::Tls)
}

/// Считает открытые соединения Bambu Studio.
struct Online(Arc<Mutex<Live>>);

impl Online {
    fn new(live: &Arc<Mutex<Live>>) -> Self {
        let mut state = lock(live);
        state.clients += 1;
        state.view.connected = true;
        Self(live.clone())
    }
}

impl Drop for Online {
    fn drop(&mut self) {
        let mut state = lock(&self.0);
        state.clients = state.clients.saturating_sub(1);
        state.view.connected = state.clients > 0;
    }
}

/// Копия файла на диске. Ошибка записи печать не останавливает.
struct Copy {
    path: PathBuf,
    file: Option<tokio::fs::File>,
    size: u64,
}

impl Copy {
    async fn create(dir: &Path) -> Option<Self> {
        // Имя с принтера в путь не попадает.
        let path = dir.join(format!("{}.3mf", uuid::Uuid::new_v4()));
        match tokio::fs::File::create(&path).await {
            Ok(file) => Some(Self {
                path,
                file: Some(file),
                size: 0,
            }),
            Err(error) => {
                tracing::warn!(%error, "print copy was not created");
                None
            }
        }
    }

    async fn write(&mut self, chunk: &[u8]) {
        self.size += chunk.len() as u64;
        let Some(file) = &mut self.file else { return };
        if self.size > MAX_COPY || file.write_all(chunk).await.is_err() {
            tracing::warn!("print copy was dropped: too big or the disk is full");
            self.file = None;
        }
    }

    async fn finish(self) -> bool {
        match self.file {
            Some(mut file) => file.flush().await.is_ok(),
            None => false,
        }
    }
}

/// Перекачивает данные; `false` — отправитель оборвал канал без завершения TLS.
async fn pump(
    from: &mut (impl AsyncRead + Unpin),
    to: &mut (impl AsyncWrite + Unpin),
    mut copy: Option<&mut Copy>,
) -> Result<bool, PrinterError> {
    let mut chunk = vec![0; 64 * 1024];
    loop {
        let count = match from.read(&mut chunk).await {
            Ok(0) => break,
            Ok(count) => count,
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                to.flush().await.map_err(|_| PrinterError::Network)?;
                return Ok(false);
            }
            Err(_) => return Err(PrinterError::Network),
        };
        to.write_all(&chunk[..count])
            .await
            .map_err(|_| PrinterError::Network)?;
        if let Some(copy) = copy.as_deref_mut() {
            copy.write(&chunk[..count]).await;
        }
    }
    to.flush().await.map_err(|_| PrinterError::Network)?;
    Ok(true)
}

/// Завершает передачу и ждёт, пока получатель закроет канал.
///
/// Закрыть сокет сразу нельзя: если в нём остались непрочитанные байты TLS,
/// система отвечает сбросом и получатель теряет конец файла.
async fn finish(to: &mut (impl AsyncRead + AsyncWrite + Unpin)) {
    let _ = tokio::time::timeout(HANDSHAKE, async {
        to.shutdown().await?;
        tokio::io::copy(to, &mut tokio::io::sink()).await
    })
    .await;
}

async fn send(to: &mut (impl AsyncWrite + Unpin), bytes: &[u8]) -> Result<(), PrinterError> {
    to.write_all(bytes)
        .await
        .map_err(|_| PrinterError::Network)?;
    to.flush().await.map_err(|_| PrinterError::Network)
}

/// Строка управляющего канала; `None` — соединение закрыто.
async fn line(from: &mut (impl AsyncBufRead + Unpin)) -> Result<Option<Vec<u8>>, PrinterError> {
    let mut bytes = Vec::new();
    match from.take(MAX_LINE).read_until(b'\n', &mut bytes).await {
        Ok(0) => Ok(None),
        Ok(_) if bytes.ends_with(b"\n") => Ok(Some(bytes)),
        _ => Err(PrinterError::Network),
    }
}

/// Ответ принтера целиком, вместе с промежуточными строками.
async fn reply(from: &mut (impl AsyncBufRead + Unpin)) -> Result<(u16, Vec<u8>), PrinterError> {
    let mut answer = Vec::new();
    while answer.len() < 64 * 1024 {
        let Some(bytes) = line(from).await? else {
            break;
        };
        let code = std::str::from_utf8(bytes.get(..3).unwrap_or_default())
            .ok()
            .and_then(|code| code.parse().ok());
        let last = bytes.get(3) != Some(&b'-');
        answer.extend_from_slice(&bytes);
        if let (Some(code), true) = (code, last) {
            return Ok((code, answer));
        }
    }
    Err(PrinterError::Network)
}

async fn relay_reply(
    from: &mut (impl AsyncBufRead + Unpin),
    to: &mut (impl AsyncWrite + Unpin),
) -> Result<u16, PrinterError> {
    let (code, answer) = reply(from).await?;
    send(to, &answer).await?;
    Ok(code)
}

/// Пакет MQTT целиком: так серийный номер не разрежет граница чтения.
async fn packet(from: &mut (impl AsyncRead + Unpin)) -> std::io::Result<Option<Vec<u8>>> {
    let mut first = [0];
    if from.read(&mut first).await? == 0 {
        return Ok(None);
    }
    let mut packet = first.to_vec();
    let mut length = 0;
    for shift in [0, 7, 14, 21] {
        let byte = from.read_u8().await?;
        packet.push(byte);
        length |= usize::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            if length > MAX_PACKET {
                break;
            }
            let start = packet.len();
            packet.resize(start + length, 0);
            from.read_exact(&mut packet[start..]).await?;
            return Ok(Some(packet));
        }
    }
    Err(std::io::ErrorKind::InvalidData.into())
}

/// QoS, номер и содержимое пакета PUBLISH.
type Message<'a> = (u8, Option<[u8; 2]>, &'a [u8]);

fn publish(packet: &[u8]) -> Option<Message<'_>> {
    let kind = *packet.first()?;
    if kind >> 4 != 3 {
        return None;
    }
    let header = 2 + packet
        .get(1..5)?
        .iter()
        .take_while(|b| **b & 0x80 != 0)
        .count();
    let body = packet.get(header..)?;
    let topic = 2 + usize::from(u16::from_be_bytes([*body.first()?, *body.get(1)?]));
    let rest = body.get(topic..)?;
    match kind >> 1 & 3 {
        0 => Some((0, None, rest)),
        qos => Some((qos, Some([*rest.first()?, *rest.get(1)?]), &rest[2..])),
    }
}

/// Замена на строку той же длины: размеры пакета не меняются.
fn replace(bytes: &mut [u8], from: &[u8], to: &[u8]) {
    if from.is_empty() || from.len() != to.len() {
        return;
    }
    let mut at = 0;
    while at + from.len() <= bytes.len() {
        if bytes[at..].starts_with(from) {
            bytes[at..at + to.len()].copy_from_slice(to);
            at += from.len();
        } else {
            at += 1;
        }
    }
}

#[cfg(test)]
#[path = "bridge_tests.rs"]
mod tests;
