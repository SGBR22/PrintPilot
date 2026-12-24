//! Защищённая связь телефона с ядром на компьютере.
//!
//! WebView не умеет закреплять самоподписанный сертификат, поэтому все запросы
//! идут отсюда. Подлинность компьютера задаёт отпечаток из QR-кода: он
//! сверяется на каждом соединении вместе с подписью рукопожатия.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use futures_util::stream::FuturesUnordered;
use futures_util::StreamExt;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{ring, verify_tls13_signature, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{CertificateError, DigitallySignedStruct, Error as TlsError, SignatureScheme};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Версия протокола между телефоном и ядром.
pub const PROTOCOL: u32 = 1;
const API: &str = "/api/v1";
const TOKEN_HEADER: &str = "x-pp-session";
const PROBE: Duration = Duration::from_secs(3);
const DISCOVERY: Duration = Duration::from_millis(1500);
/// Самый долгий ответ ядра — помощник, впервые загружающий модель.
const LONGEST: Duration = Duration::from_secs(370);

/// Ошибка связи; `code` понимает интерфейс.
#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    /// Компьютер не отвечает ни по одному адресу.
    #[error("Компьютер не отвечает")]
    Unreachable,
    /// По адресу отвечает кто-то другой.
    #[error("Сертификат компьютера не совпал")]
    Certificate,
    /// Версии приложения и программы несовместимы.
    #[error("Версии приложения и программы не подходят друг другу")]
    Protocol,
    /// Ядро не приняло запрос на подключение.
    #[error("{message}")]
    Refused { code: String, message: String },
    /// Подключения ещё нет.
    #[error("Телефон не подключён к компьютеру")]
    NotPaired,
    /// QR-код не от PrintPilot.
    #[error("Это не код PrintPilot")]
    BadInvite,
    /// Сбой на самом телефоне.
    #[error("{0}")]
    Device(String),
}

impl LinkError {
    /// Машинный код для интерфейса.
    #[must_use]
    pub fn code(&self) -> &str {
        match self {
            Self::Unreachable => "network",
            Self::Certificate => "certificate",
            Self::Protocol => "protocol",
            Self::Refused { code, .. } => code,
            Self::NotPaired => "not_paired",
            Self::BadInvite => "bad_invite",
            Self::Device(_) => "device",
        }
    }
}

impl Serialize for LinkError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serde_json::json!({ "code": self.code(), "message": self.to_string() })
            .serialize(serializer)
    }
}

/// Приглашение из QR-кода.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invite {
    pub addresses: Vec<IpAddr>,
    pub port: u16,
    pub fingerprint: String,
    pub code: String,
}

impl Invite {
    /// Разбирает `printpilot://pair?v=1&a=…&p=…&f=…&c=…`.
    pub fn parse(text: &str) -> Result<Self, LinkError> {
        let query = text
            .trim()
            .strip_prefix("printpilot://pair?")
            .ok_or(LinkError::BadInvite)?;
        let field = |name: &str| {
            query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find_map(|(key, value)| (key == name).then_some(value))
                .ok_or(LinkError::BadInvite)
        };
        if field("v")? != PROTOCOL.to_string() {
            return Err(LinkError::Protocol);
        }
        let addresses = field("a")?
            .split(',')
            .map(str::parse)
            .collect::<Result<Vec<IpAddr>, _>>()
            .map_err(|_| LinkError::BadInvite)?;
        let port = field("p")?.parse().map_err(|_| LinkError::BadInvite)?;
        let fingerprint = field("f")?.to_owned();
        let code = field("c")?.to_owned();
        if !is_fingerprint(&fingerprint)
            || code.is_empty()
            || !code.bytes().all(|byte| byte.is_ascii_alphanumeric())
        {
            return Err(LinkError::BadInvite);
        }
        Ok(Self {
            addresses,
            port,
            fingerprint,
            code,
        })
    }
}

fn is_fingerprint(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// Подключённый компьютер. Токен хранится отдельно, в защищённом виде.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Host {
    pub name: String,
    pub addresses: Vec<IpAddr>,
    pub port: u16,
    pub fingerprint: String,
}

/// Что ядро говорит о себе до входа.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hello {
    pub app: String,
    pub version: String,
    pub protocol: u32,
}

/// Проверка сертификата по отпечатку. Без отпечатка годится только для того,
/// чтобы показать его пользователю: данных по такому соединению не идёт.
#[derive(Debug)]
struct Pinned(String, WebPkiSupportedAlgorithms);

impl ServerCertVerifier for Pinned {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        if fingerprint(certificate) == self.0 {
            return Ok(ServerCertVerified::assertion());
        }
        Err(TlsError::InvalidCertificate(
            CertificateError::ApplicationVerificationFailure,
        ))
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        // Клиент и сервер говорят только на TLS 1.3.
        Err(TlsError::General("tls 1.2 is not accepted".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        verify_tls13_signature(message, certificate, signature, &self.1)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.1.supported_schemes()
    }
}

fn fingerprint(certificate: &CertificateDer<'_>) -> String {
    format!("{:x}", Sha256::digest(certificate.as_ref()))
}

/// HTTP-клиент, который верит только закреплённому сертификату.
pub fn client(pin: &str) -> Result<reqwest::Client, LinkError> {
    let provider = Arc::new(ring::default_provider());
    let algorithms = provider.signature_verification_algorithms;
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|error| LinkError::Device(error.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Pinned(pin.to_ascii_lowercase(), algorithms)))
        .with_no_client_auth();
    reqwest::Client::builder()
        .use_preconfigured_tls(tls)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(PROBE)
        .tcp_keepalive(Duration::from_secs(20))
        .build()
        .map_err(|error| LinkError::Device(error.to_string()))
}

fn classify(error: &reqwest::Error) -> LinkError {
    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(current) = cause {
        if let Some(TlsError::InvalidCertificate(_)) = current.downcast_ref::<TlsError>() {
            return LinkError::Certificate;
        }
        // `source()` у io::Error перешагивает через вложенную ошибку, а rustls
        // приходит именно так, иногда завёрнутым дважды.
        cause = match current
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref)
        {
            Some(inner) => Some(inner),
            None => current.source(),
        };
    }
    LinkError::Unreachable
}

fn base(address: SocketAddr) -> String {
    format!("https://{address}")
}

async fn hello(client: &reqwest::Client, base: &str) -> Result<Hello, LinkError> {
    let hello: Hello = client
        .get(format!("{base}{API}/hello"))
        .timeout(PROBE)
        .send()
        .await
        .map_err(|error| classify(&error))?
        .json()
        .await
        .map_err(|_| LinkError::Protocol)?;
    if hello.app != "printpilot" || hello.protocol != PROTOCOL {
        return Err(LinkError::Protocol);
    }
    Ok(hello)
}

/// Первый адрес, по которому ответил именно этот компьютер. Все адреса
/// опрашиваются сразу: недоступный не задерживает остальные.
async fn reach(
    client: &reqwest::Client,
    addresses: &[IpAddr],
    port: u16,
) -> Result<(IpAddr, Hello), LinkError> {
    let mut probes: FuturesUnordered<_> = addresses
        .iter()
        .map(|address| async move {
            (
                *address,
                hello(client, &base(SocketAddr::new(*address, port))).await,
            )
        })
        .collect();
    let mut failure = LinkError::Unreachable;
    while let Some((address, result)) = probes.next().await {
        match result {
            Ok(hello) => return Ok((address, hello)),
            Err(LinkError::Unreachable) => {}
            Err(error) => failure = error,
        }
    }
    Err(failure)
}

/// Ищет компьютер в сети по отпечатку: после смены адреса новый QR-код не нужен.
/// Ответ ничего не доказывает — подлинность проверит TLS.
pub async fn discover(pin: &str, port: u16, target: Ipv4Addr) -> Vec<IpAddr> {
    let search = async {
        let socket = tokio::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
            .await
            .ok()?;
        socket.set_broadcast(true).ok()?;
        let question = format!("PRINTPILOT? {pin}");
        socket
            .send_to(question.as_bytes(), (target, port))
            .await
            .ok()?;
        let answer = format!("PRINTPILOT! {pin}");
        let mut buffer = [0_u8; 128];
        loop {
            let (size, from) = socket.recv_from(&mut buffer).await.ok()?;
            if buffer.get(..size) == Some(answer.as_bytes()) {
                return Some(from.ip());
            }
        }
    };
    tokio::time::timeout(DISCOVERY, search)
        .await
        .ok()
        .flatten()
        .into_iter()
        .collect()
}

/// Отпечаток сервера по адресу: для подключения без камеры, когда
/// пользователь сверяет его на двух экранах.
pub async fn peek(address: IpAddr, port: u16) -> Result<String, LinkError> {
    #[derive(Debug)]
    struct Recorder(std::sync::Mutex<Option<String>>, WebPkiSupportedAlgorithms);
    impl ServerCertVerifier for Recorder {
        fn verify_server_cert(
            &self,
            certificate: &CertificateDer<'_>,
            _: &[CertificateDer<'_>],
            _: &ServerName<'_>,
            _: &[u8],
            _: UnixTime,
        ) -> Result<ServerCertVerified, TlsError> {
            if let Ok(mut seen) = self.0.lock() {
                *seen = Some(fingerprint(certificate));
            }
            // Соединение намеренно обрывается: нужен только отпечаток.
            Err(TlsError::General("fingerprint recorded".into()))
        }
        fn verify_tls12_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, TlsError> {
            Err(TlsError::General("not used".into()))
        }
        fn verify_tls13_signature(
            &self,
            _: &[u8],
            _: &CertificateDer<'_>,
            _: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, TlsError> {
            Err(TlsError::General("not used".into()))
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.1.supported_schemes()
        }
    }
    let provider = Arc::new(ring::default_provider());
    let recorder = Arc::new(Recorder(
        std::sync::Mutex::new(None),
        provider.signature_verification_algorithms,
    ));
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|error| LinkError::Device(error.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(recorder.clone())
        .with_no_client_auth();
    let probe = reqwest::Client::builder()
        .use_preconfigured_tls(tls)
        .no_proxy()
        .timeout(PROBE)
        .build()
        .map_err(|error| LinkError::Device(error.to_string()))?;
    let _ = probe.get(base(SocketAddr::new(address, port))).send().await;
    let seen = recorder.0.lock().ok().and_then(|seen| seen.clone());
    seen.ok_or(LinkError::Unreachable)
}

/// Ответ ядра.
#[derive(Debug, Clone, Serialize)]
pub struct Reply {
    pub status: u16,
    pub content_type: String,
    #[serde(skip)]
    pub body: Vec<u8>,
}

/// Живая связь с подключённым компьютером.
#[derive(Debug, Clone)]
pub struct Link {
    host: Host,
    token: String,
    client: reqwest::Client,
    address: Arc<tokio::sync::RwLock<Option<IpAddr>>>,
}

impl Link {
    /// Связь с уже сопряжённым компьютером; сеть пока не трогается.
    pub fn new(host: Host, token: String) -> Result<Self, LinkError> {
        Ok(Self {
            client: client(&host.fingerprint)?,
            host,
            token,
            address: Arc::default(),
        })
    }

    /// Подключённый компьютер.
    #[must_use]
    pub fn host(&self) -> &Host {
        &self.host
    }

    /// Находит компьютер заново и возвращает его адрес и версию.
    pub async fn connect(&self) -> Result<(IpAddr, Hello), LinkError> {
        let known = reach(&self.client, &self.host.addresses, self.host.port).await;
        let found = match known {
            Ok(found) => found,
            Err(error) => {
                let moved =
                    discover(&self.host.fingerprint, self.host.port, Ipv4Addr::BROADCAST).await;
                reach(&self.client, &moved, self.host.port)
                    .await
                    .map_err(|_| error)?
            }
        };
        *self.address.write().await = Some(found.0);
        Ok(found)
    }

    async fn current(&self) -> Result<IpAddr, LinkError> {
        if let Some(address) = *self.address.read().await {
            return Ok(address);
        }
        Ok(self.connect().await?.0)
    }

    async fn open(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<(&str, Vec<u8>)>,
        headers: &[(&str, &str)],
        timeout: Option<Duration>,
    ) -> Result<reqwest::Response, LinkError> {
        if !path.starts_with('/') || path.contains("..") {
            return Err(LinkError::Device("недопустимый путь".into()));
        }
        let address = self.current().await?;
        let mut request = self
            .client
            .request(
                method,
                format!(
                    "{}{API}{path}",
                    base(SocketAddr::new(address, self.host.port))
                ),
            )
            .header(TOKEN_HEADER, &self.token);
        if let Some(timeout) = timeout {
            request = request.timeout(timeout);
        }
        if let Some((kind, bytes)) = body {
            request = request.header("content-type", kind).body(bytes);
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        match request.send().await {
            Ok(response) => Ok(response),
            Err(error) => {
                // Следующий запрос найдёт компьютер заново. Этот не повторяется:
                // неизвестно, успело ли ядро выполнить команду принтеру.
                *self.address.write().await = None;
                Err(classify(&error))
            }
        }
    }

    /// Запрос к API ядра.
    pub async fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<(&str, Vec<u8>)>,
    ) -> Result<Reply, LinkError> {
        self.send_with(method, path, body, &[]).await
    }

    /// Запрос с дополнительными заголовками: версией записи или номером новой.
    pub async fn send_with(
        &self,
        method: &str,
        path: &str,
        body: Option<(&str, Vec<u8>)>,
        headers: &[(&str, &str)],
    ) -> Result<Reply, LinkError> {
        let method = method
            .parse()
            .map_err(|_| LinkError::Device("недопустимый метод".into()))?;
        let response = self
            .open(method, path, body, headers, Some(LONGEST))
            .await?;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let body = response
            .bytes()
            .await
            .map_err(|error| classify(&error))?
            .to_vec();
        Ok(Reply {
            status,
            content_type,
            body,
        })
    }

    /// Поток событий ядра: куски текста по мере прихода, пока он не оборвётся.
    pub async fn stream(
        &self,
        path: &str,
        mut on_text: impl FnMut(String) -> bool,
    ) -> Result<(), LinkError> {
        let response = self
            .open(reqwest::Method::GET, path, None, &[], None)
            .await?;
        if !response.status().is_success() {
            return Err(LinkError::Refused {
                code: if response.status().as_u16() == 401 {
                    "unauthorized".into()
                } else {
                    "internal".into()
                },
                message: "Поток недоступен".into(),
            });
        }
        let mut chunks = response.bytes_stream();
        let mut rest: Vec<u8> = Vec::new();
        // Ядро шлёт пульс каждые 15 секунд: дольше — связь потеряна, даже если
        // сокет об этом ещё не знает.
        while let Ok(Some(chunk)) =
            tokio::time::timeout(Duration::from_secs(40), chunks.next()).await
        {
            let Ok(chunk) = chunk else { break };
            rest.extend_from_slice(&chunk);
            let text = take_text(&mut rest);
            if !text.is_empty() && !on_text(text) {
                return Ok(());
            }
        }
        *self.address.write().await = None;
        Err(LinkError::Unreachable)
    }
}

/// Забирает целые символы UTF-8; хвост разрезанного остаётся до следующего куска.
fn take_text(buffer: &mut Vec<u8>) -> String {
    let valid = match std::str::from_utf8(buffer) {
        Ok(_) => buffer.len(),
        Err(error) if error.error_len().is_none() => error.valid_up_to(),
        Err(_) => buffer.len(),
    };
    let ready: Vec<u8> = buffer.drain(..valid).collect();
    String::from_utf8_lossy(&ready).into_owned()
}

/// Сопряжение: ядро отвечает, когда пользователь подтвердит телефон на компьютере.
pub async fn pair(invite: &Invite, device: &str) -> Result<(Host, String), LinkError> {
    #[derive(Deserialize)]
    struct Granted {
        name: String,
        token: String,
        addresses: Vec<IpAddr>,
    }
    #[derive(Deserialize)]
    struct Refusal {
        error: RefusalBody,
    }
    #[derive(Deserialize)]
    struct RefusalBody {
        code: String,
        message: String,
    }
    let client = client(&invite.fingerprint)?;
    let (address, _) = reach(&client, &invite.addresses, invite.port).await?;
    let response = client
        .post(format!(
            "{}{API}/pair",
            base(SocketAddr::new(address, invite.port))
        ))
        .timeout(Duration::from_secs(130))
        .json(&serde_json::json!({ "code": invite.code, "name": device }))
        .send()
        .await
        .map_err(|error| classify(&error))?;
    if !response.status().is_success() {
        let refusal: Refusal = response.json().await.map_err(|_| LinkError::Protocol)?;
        return Err(LinkError::Refused {
            code: refusal.error.code,
            message: refusal.error.message,
        });
    }
    let granted: Granted = response.json().await.map_err(|_| LinkError::Protocol)?;
    let mut addresses = vec![address];
    addresses.extend(
        granted
            .addresses
            .into_iter()
            .filter(|item| *item != address),
    );
    Ok((
        Host {
            name: granted.name,
            addresses,
            port: invite.port,
            fingerprint: invite.fingerprint.clone(),
        },
        granted.token,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(fingerprint: &str) -> String {
        format!("printpilot://pair?v=1&a=192.168.1.5,10.0.0.2&p=47150&f={fingerprint}&c=AB12CD34")
    }

    #[test]
    fn invite_is_parsed() {
        let invite = Invite::parse(&text(&"a".repeat(64))).expect("invite");
        assert_eq!(invite.addresses.len(), 2);
        assert_eq!(invite.port, 47150);
        assert_eq!(invite.code, "AB12CD34");
    }

    #[test]
    fn foreign_and_broken_codes_are_rejected() {
        for bad in [
            "https://example.com",
            "printpilot://pair?v=1",
            &text("short"),
            &text(&"a".repeat(64)).replace("192.168.1.5", "example.com"),
        ] {
            assert!(
                matches!(Invite::parse(bad), Err(LinkError::BadInvite)),
                "{bad}"
            );
        }
        let newer = text(&"a".repeat(64)).replace("v=1", "v=2");
        assert!(matches!(Invite::parse(&newer), Err(LinkError::Protocol)));
    }

    #[test]
    fn split_characters_survive_chunks() {
        let bytes = "Катушка".as_bytes();
        let mut buffer = bytes[..3].to_vec();
        let mut result = take_text(&mut buffer);
        buffer.extend_from_slice(&bytes[3..]);
        result.push_str(&take_text(&mut buffer));
        assert_eq!(result, "Катушка");
    }
}
