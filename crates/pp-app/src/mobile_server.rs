//! HTTPS-сервер для телефона.
//!
//! Живёт отдельно от внутреннего API на `127.0.0.1`: включается пользователем,
//! говорит только на TLS 1.3 и отвечает только домашней сети.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{ConnectInfo, Request, connect_info::Connected};
use axum::middleware::{self, Next};
use axum::serve::IncomingStream;
use axum::serve::Listener;
use pp_service::MobileService;
use pp_service::mobile::{Identity, ServerStatus, is_home};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{Semaphore, mpsc};
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer};
use tokio_rustls::rustls::{ServerConfig, crypto, version};
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

const HANDSHAKE: Duration = Duration::from_secs(10);
/// Сколько рукопожатий идёт одновременно: чужой сканер не займёт всю память.
const MAX_HANDSHAKES: usize = 32;
const RETRY: Duration = Duration::from_secs(10);

/// Держит сервер в том состоянии, которое выбрал пользователь.
pub(crate) async fn run(mobile: MobileService, app: Router, stop: CancellationToken) {
    let app = app.layer(middleware::from_fn(expose_peer));
    let mut desired = mobile.desired();
    loop {
        let wanted = *desired.borrow_and_update();
        let session = stop.child_token();
        if wanted.enabled {
            match open(&mobile, wanted.port, &session).await {
                Ok((listener, discovery)) => {
                    info!(port = wanted.port, "mobile server started");
                    mobile.report(ServerStatus::Running);
                    let service = app.clone().into_make_service_with_connect_info::<Peer>();
                    let finished = session.clone();
                    tokio::spawn(discovery);
                    tokio::spawn(async move {
                        let _ = axum::serve(listener, service)
                            .with_graceful_shutdown(finished.cancelled_owned())
                            .await;
                    });
                }
                Err(status) => mobile.report(status),
            }
        } else {
            mobile.report(ServerStatus::Off);
        }
        let failed = wanted.enabled && mobile.status() != ServerStatus::Running;
        tokio::select! {
            () = stop.cancelled() => return,
            changed = desired.changed() => if changed.is_err() { return },
            // Порт мог освободиться: занявшая его программа закрылась.
            () = tokio::time::sleep(RETRY), if failed => {}
        }
        session.cancel();
    }
}

/// Адрес телефона. `axum` умеет отдавать адрес только для своих слушателей.
#[derive(Debug, Clone, Copy)]
struct Peer(SocketAddr);

impl Connected<IncomingStream<'_, TlsListener>> for Peer {
    fn connect_info(stream: IncomingStream<'_, TlsListener>) -> Self {
        Self(*stream.remote_addr())
    }
}

async fn expose_peer(mut request: Request, next: Next) -> axum::response::Response {
    if let Some(ConnectInfo(Peer(address))) = request.extensions().get().copied() {
        request.extensions_mut().insert(ConnectInfo(address));
    }
    next.run(request).await
}

async fn open(
    mobile: &MobileService,
    port: u16,
    stop: &CancellationToken,
) -> Result<(TlsListener, impl Future<Output = ()> + Send + use<>), ServerStatus> {
    let identity = mobile.identity().await.map_err(|error| {
        warn!(%error, "mobile server certificate is unavailable");
        ServerStatus::Failed
    })?;
    let acceptor = acceptor(&identity).map_err(|error| {
        warn!(%error, "mobile server certificate is not usable");
        ServerStatus::Failed
    })?;
    let any = SocketAddr::from((Ipv4Addr::UNSPECIFIED, port));
    let busy = |error: std::io::Error| {
        warn!(%error, port, "mobile server port is unavailable");
        if error.kind() == std::io::ErrorKind::AddrInUse
            || error.kind() == std::io::ErrorKind::PermissionDenied
        {
            ServerStatus::PortBusy
        } else {
            ServerStatus::Failed
        }
    };
    let tcp = TcpListener::bind(any).await.map_err(busy)?;
    let udp = UdpSocket::bind(any).await.map_err(busy)?;
    let pin = mobile
        .view()
        .await
        .ok()
        .and_then(|view| view.fingerprint)
        .unwrap_or_default();
    let discovery = answer_searches(udp, pin, stop.clone());
    Ok((TlsListener::new(tcp, acceptor, stop.clone()), discovery))
}

fn acceptor(identity: &Identity) -> Result<TlsAcceptor, tokio_rustls::rustls::Error> {
    let mut config =
        ServerConfig::builder_with_provider(Arc::new(crypto::ring::default_provider()))
            .with_protocol_versions(&[&version::TLS13])?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(identity.certificate.clone())],
                PrivatePkcs8KeyDer::from(identity.key.clone()).into(),
            )?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(TlsAcceptor::from(Arc::new(config)))
}

/// Отвечает телефону, который ищет компьютер после смены адреса. Отвечает
/// только на свой отпечаток, поэтому чужие запросы программу не обнаруживают.
async fn answer_searches(socket: UdpSocket, pin: String, stop: CancellationToken) {
    let question = format!("PRINTPILOT? {pin}");
    let answer = format!("PRINTPILOT! {pin}");
    let mut buffer = [0_u8; 128];
    loop {
        let received = tokio::select! {
            () = stop.cancelled() => return,
            received = socket.recv_from(&mut buffer) => received,
        };
        match received {
            Ok((size, from))
                if is_home(from.ip()) && buffer.get(..size) == Some(question.as_bytes()) =>
            {
                let _ = socket.send_to(answer.as_bytes(), from).await;
            }
            Ok(_) => {}
            // Windows сообщает сюда о недоставленном ответе; цикл не должен крутиться вхолостую.
            Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
        }
    }
}

/// Принимает соединения и проводит рукопожатия параллельно: медленный клиент
/// не задерживает остальных.
struct TlsListener {
    ready: mpsc::Receiver<(TlsStream<TcpStream>, SocketAddr)>,
    local: std::io::Result<SocketAddr>,
}

impl TlsListener {
    fn new(tcp: TcpListener, acceptor: TlsAcceptor, stop: CancellationToken) -> Self {
        let local = tcp.local_addr();
        let (sender, ready) = mpsc::channel(MAX_HANDSHAKES);
        let slots = Arc::new(Semaphore::new(MAX_HANDSHAKES));
        tokio::spawn(async move {
            loop {
                let accepted = tokio::select! {
                    () = stop.cancelled() => return,
                    accepted = tcp.accept() => accepted,
                };
                let Ok((stream, peer)) = accepted else {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                };
                if !is_home(peer.ip()) {
                    continue;
                }
                let Ok(slot) = slots.clone().try_acquire_owned() else {
                    continue;
                };
                let (acceptor, sender) = (acceptor.clone(), sender.clone());
                tokio::spawn(async move {
                    let _ = stream.set_nodelay(true);
                    if let Ok(Ok(stream)) =
                        tokio::time::timeout(HANDSHAKE, acceptor.accept(stream)).await
                    {
                        let _ = sender.send((stream, peer)).await;
                    }
                    drop(slot);
                });
            }
        });
        Self { ready, local }
    }
}

impl Listener for TlsListener {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.ready.recv().await {
            Some(connection) => connection,
            // Приём остановлен: сервер завершит сигнал остановки.
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        self.local
            .as_ref()
            .copied()
            .map_err(|error| std::io::Error::from(error.kind()))
    }
}
