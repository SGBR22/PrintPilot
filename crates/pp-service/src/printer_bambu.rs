//! Транспорт Bambu Lab: телеметрия по MQTT, команды и кадр с камеры.
//!
//! Локальный принтер проверяется закреплённым отпечатком TLS-сертификата,
//! облачный — обычной цепочкой корневых сертификатов. Камера доступна только
//! по локальной сети: облачный аккаунт отдаёт видео через P2P-ретранслятор,
//! который в этом модуле сознательно не реализуется.

use std::{sync::Arc, time::Duration};

use pp_domain::printers::{
    AmsState, AmsTray, AmsUnit, Heater, PrinterCapabilities, PrinterCommand, PrinterConnection,
    PrinterProtocol, Telemetry,
};
use pp_store::printers::Registration;
use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, Outgoing, QoS, Transport};
use rustls::{
    ClientConfig, DigitallySignedStruct, Error, RootCertStore, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::printers::PrinterError;

/// Порт локальной камеры Bambu (JPEG-поток поверх TLS).
const CAMERA_PORT: u16 = 6000;

/// Верхняя граница кадра: защита от подмены длины в заголовке.
const CAMERA_FRAME_MAX_BYTES: usize = 8 * 1024 * 1024;

/// Сколько ждать подтверждения команды от брокера.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(8);

#[derive(Debug)]
struct PinnedCertificate(Option<String>, WebPkiSupportedAlgorithms);

impl ServerCertVerifier for PinnedCertificate {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let fingerprint = format!("{:x}", Sha256::digest(certificate.as_ref()));
        if self.0.as_ref().is_none_or(|pin| pin == &fingerprint) {
            return Ok(ServerCertVerified::assertion());
        }
        Err(Error::General(
            "printer certificate fingerprint mismatch".into(),
        ))
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, cert, signature, &self.1)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, signature, &self.1)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.1.supported_schemes()
    }
}

pub(crate) async fn reports(
    row: &Registration,
    secret: String,
    on_report: impl FnMut(&Value) -> bool,
) -> Result<(), PrinterError> {
    reports_at(row, secret, 8883, on_report).await
}

async fn reports_at(
    row: &Registration,
    secret: String,
    port: u16,
    mut on_report: impl FnMut(&Value) -> bool,
) -> Result<(), PrinterError> {
    let (options, report_topic, request_topic) = options(row, secret, port)?;
    let (client, mut events) = AsyncClient::new(options, 8);
    let mut heartbeat = tokio::time::interval(Duration::from_secs(25));
    heartbeat.tick().await;
    let mut subscribed = false;
    loop {
        tokio::select! {
            _ = heartbeat.tick(), if subscribed => {
                request_report(&client, &request_topic)?;
            }
            event = events.poll() => {
                match event.map_err(mqtt_error)? {
                    Event::Incoming(Incoming::ConnAck(_)) => {
                        client.try_subscribe(&report_topic, QoS::AtMostOnce)
                            .map_err(|_| PrinterError::Network)?;
                    }
                    Event::Incoming(Incoming::SubAck(ack)) => {
                        if ack.return_codes.contains(&rumqttc::SubscribeReasonCode::Failure) {
                            return Err(PrinterError::Authentication);
                        }
                        subscribed = true;
                        request_report(&client, &request_topic)?;
                    }
                    Event::Incoming(Incoming::Publish(packet)) if packet.topic == report_topic => {
                        if let Ok(value) = serde_json::from_slice::<Value>(&packet.payload) {
                            if let Some(print) = value.get("print").filter(|value| value.is_object()) {
                                if on_report(print) {
                                    return Ok(());
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn mqtt_error(error: rumqttc::ConnectionError) -> PrinterError {
    match error {
        rumqttc::ConnectionError::ConnectionRefused(_) => PrinterError::Authentication,
        rumqttc::ConnectionError::Tls(_) => PrinterError::Tls,
        _ => PrinterError::Network,
    }
}

/// Собирает параметры MQTT для регистрации: адрес, учётные данные и TLS.
fn options(
    row: &Registration,
    secret: String,
    port: u16,
) -> Result<(MqttOptions, String, String), PrinterError> {
    let provider = rustls::crypto::ring::default_provider();
    let algorithms = provider.signature_verification_algorithms;
    let tls = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|_| PrinterError::Tls)?;
    let (host, username, tls) = match &row.printer.connection {
        PrinterConnection::Local { address, .. } => {
            let pin = row.tls_pin.clone().ok_or(PrinterError::Tls)?;
            let tls = tls
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(PinnedCertificate(
                    Some(pin),
                    algorithms,
                )))
                .with_no_client_auth();
            (address.to_string(), "bblp".into(), tls)
        }
        PrinterConnection::Cloud { account_id } => {
            let (region, user) = account_id
                .split_once(':')
                .ok_or(PrinterError::Authentication)?;
            let host = if region == "china" {
                "cn.mqtt.bambulab.com"
            } else {
                "us.mqtt.bambulab.com"
            };
            let tls = tls
                .with_root_certificates(RootCertStore {
                    roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
                })
                .with_no_client_auth();
            (
                host.into(),
                format!("u_{}", user.trim_start_matches("u_")),
                tls,
            )
        }
    };
    let mut options = MqttOptions::new(uuid::Uuid::new_v4().simple().to_string(), host, port);
    options.set_keep_alive(Duration::from_secs(15));
    options.set_transport(Transport::tls_with_config(tls.into()));
    options.set_credentials(username, secret);
    options.set_max_packet_size(512 * 1024, 64 * 1024);
    let report_topic = format!("device/{}/report", row.printer.serial);
    let request_topic = format!("device/{}/request", row.printer.serial);
    Ok((options, report_topic, request_topic))
}

fn request_report(client: &AsyncClient, topic: &str) -> Result<(), PrinterError> {
    client
        .try_publish(
            topic,
            QoS::AtMostOnce,
            false,
            br#"{"pushing":{"sequence_id":"1","command":"pushall"}}"#.as_slice(),
        )
        .map_err(|_| PrinterError::Network)
}

pub(crate) fn merge(telemetry: &mut Telemetry, report: &Value) -> bool {
    let text = |key: &str| {
        report
            .get(key)?
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let uint = |key: &str| {
        let value = report.get(key)?;
        value
            .as_u64()
            .or_else(|| value.as_str()?.parse().ok())
            .and_then(|v| u32::try_from(v).ok())
    };
    let decimal = |key: &str| report.get(key)?.as_f64().filter(|n| n.is_finite());
    let mut seen = false;
    macro_rules! set {
        ($field:ident, $value:expr) => {
            if let Some(value) = $value {
                telemetry.$field = Some(value);
                seen = true;
            }
        };
    }
    let job = text("subtask_name");
    let state = text("gcode_state");
    let idle = state.as_deref() == Some("IDLE");
    if idle || (job.is_some() && job != telemetry.job) {
        telemetry.job = None;
        telemetry.progress_percent = None;
        telemetry.remaining_minutes = None;
        telemetry.current_layer = None;
        telemetry.total_layers = None;
    }
    set!(state, state);
    if !idle {
        set!(job, job);
        set!(
            progress_percent,
            uint("mc_percent").filter(|n| *n <= 100).map(|n| n as u8)
        );
        set!(remaining_minutes, uint("mc_remaining_time"));
        set!(current_layer, uint("layer_num"));
        set!(total_layers, uint("total_layer_num"));
    }
    set!(nozzle_celsius, decimal("nozzle_temper"));
    set!(nozzle_target_celsius, decimal("nozzle_target_temper"));
    set!(bed_celsius, decimal("bed_temper"));
    set!(bed_target_celsius, decimal("bed_target_temper"));
    set!(chamber_celsius, decimal("chamber_temper"));
    set!(speed_percent, uint("spd_mag"));
    set!(
        part_fan_level,
        uint("cooling_fan_speed").and_then(|v| v.try_into().ok())
    );
    set!(
        auxiliary_fan_level,
        uint("big_fan1_speed").and_then(|v| v.try_into().ok())
    );
    set!(
        chamber_fan_level,
        uint("big_fan2_speed").and_then(|v| v.try_into().ok())
    );
    set!(print_error, uint("print_error"));
    set!(
        hms_codes,
        report
            .get("hms")
            .and_then(Value::as_array)
            .and_then(|items| {
                items
                    .iter()
                    .map(|item| item.get("code")?.as_u64()?.try_into().ok())
                    .collect::<Option<Vec<u32>>>()
            })
    );
    if let Some(ams) = ams_state(report) {
        telemetry.ams = Some(ams);
        seen = true;
    }
    seen
}

/// Разбирает блок `ams` из отчёта принтера.
///
/// Пустые слоты и заглушка «AMS отсутствует» не превращаются в фиктивные
/// катушки: без материала и цвета слот пропускается.
fn ams_state(report: &Value) -> Option<AmsState> {
    let ams = report.get("ams")?.as_object()?;
    if ams.get("ams_exists").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let active = ams
        .get("tray_now")
        .and_then(|value| match value {
            Value::String(text) => text.parse::<u32>().ok(),
            Value::Number(number) => number.as_u64().map(|number| number as u32),
            _ => None,
        })
        .filter(|tray| *tray != u32::from(u8::MAX));
    let mut units = Vec::new();
    for (position, unit) in ams.get("ams")?.as_array()?.iter().enumerate() {
        let index = unit
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| id.parse::<u8>().ok())
            .unwrap_or_else(|| u8::try_from(position).unwrap_or(u8::MAX));
        let mut trays = Vec::new();
        if let Some(items) = unit.get("tray").and_then(Value::as_array) {
            for (position, tray) in items.iter().enumerate() {
                let material = tray
                    .get("tray_type")
                    .and_then(Value::as_str)
                    .filter(|value| !value.trim().is_empty());
                let color = tray_color(tray.get("tray_color").and_then(Value::as_str));
                if material.is_none() && color.is_none() {
                    continue;
                }
                let slot = tray
                    .get("id")
                    .and_then(Value::as_str)
                    .and_then(|id| id.parse::<u8>().ok())
                    .unwrap_or_else(|| u8::try_from(position).unwrap_or(u8::MAX));
                let remaining_percent = signed(tray.get("remain"))
                    .filter(|value| (0..=100).contains(value))
                    .map(|value| value as u8);
                trays.push(AmsTray {
                    slot,
                    material: material.map(str::to_owned),
                    color,
                    remaining_percent,
                    active: active == Some(u32::from(index) * 4 + u32::from(slot)),
                });
            }
        }
        if trays.is_empty() {
            continue;
        }
        units.push(AmsUnit {
            index,
            humidity: number(unit.get("humidity")).and_then(|value| u8::try_from(value).ok()),
            temperature: decimal(unit.get("temp")),
            trays,
        });
    }
    (!units.is_empty()).then_some(AmsState { units })
}

/// Приводит числовое поле отчёта к целому: Bambu присылает и строки, и числа.
fn number(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::String(text) => text.trim().parse().ok(),
        Value::Number(number) => number.as_u64(),
        _ => None,
    }
}

/// Приводит поле отчёта к знаковому целому (остаток катушки бывает `-1`).
fn signed(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::String(text) => text.trim().parse().ok(),
        Value::Number(number) => number.as_i64(),
        _ => None,
    }
}

/// Приводит числовое поле отчёта к числу с плавающей точкой.
fn decimal(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::String(text) => text.trim().parse().ok(),
        Value::Number(number) => number.as_f64(),
        _ => None,
    }
    .filter(|value: &f64| value.is_finite())
}

/// Цвет катушки Bambu приходит как `RRGGBBAA`; прозрачность приложению не нужна.
fn tray_color(value: Option<&str>) -> Option<String> {
    let raw = value?.trim();
    if raw.len() < 6 || !raw.as_bytes()[..6].iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let rgb = &raw[..6];
    if rgb.eq_ignore_ascii_case("000000") {
        return None;
    }
    Some(format!("#{}", rgb.to_ascii_uppercase()))
}

/// Отправляет типизированную команду в топик принтера и ждёт подтверждения.
pub(crate) async fn command(
    row: &Registration,
    secret: String,
    command: &PrinterCommand,
) -> Result<(), PrinterError> {
    let payload = payload(command)?;
    let (options, _, request_topic) = options(row, secret, 8883)?;
    let (client, mut events) = AsyncClient::new(options, 8);
    let deadline = tokio::time::Instant::now() + COMMAND_TIMEOUT;
    let mut sent = false;
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => return Err(PrinterError::Timeout),
            event = events.poll() => {
                match event.map_err(mqtt_error)? {
                    Event::Incoming(Incoming::ConnAck(_)) => {
                        client
                            .try_publish(&request_topic, QoS::AtLeastOnce, false, payload.to_string())
                            .map_err(|_| PrinterError::Network)?;
                        sent = true;
                    }
                    Event::Incoming(Incoming::PubAck(_)) if sent => return Ok(()),
                    Event::Outgoing(Outgoing::Disconnect) if sent => return Ok(()),
                    _ => {}
                }
            }
        }
    }
}

/// Готовит MQTT-полезную нагрузку для команды.
fn payload(command: &PrinterCommand) -> Result<Value, PrinterError> {
    command.validate().map_err(|_| PrinterError::Invalid)?;
    let gcode = |param: String| json!({"print": {"sequence_id": "0", "command": "gcode_line", "param": param}});
    Ok(match command {
        PrinterCommand::Pause => json!({"print": {"sequence_id": "0", "command": "pause"}}),
        PrinterCommand::Resume => json!({"print": {"sequence_id": "0", "command": "resume"}}),
        PrinterCommand::Stop => json!({"print": {"sequence_id": "0", "command": "stop"}}),
        PrinterCommand::SetSpeed { percent } => {
            // Прошивка Bambu принимает не проценты, а режим 1–4:
            // Silent, Standard, Sport, Ludicrous.
            let mode = match percent {
                0..=50 => 1,
                51..=100 => 2,
                101..=150 => 3,
                _ => 4,
            };
            json!({"print": {"sequence_id": "0", "command": "print_speed", "param": mode.to_string()}})
        }
        PrinterCommand::SetTemperature { heater, celsius } => gcode(match heater {
            Heater::Nozzle => format!("M104 S{celsius}"),
            Heater::Bed => format!("M140 S{celsius}"),
        }),
        PrinterCommand::Home => gcode("G28".to_owned()),
        PrinterCommand::Jog { axis, distance_mm } => {
            let axis = match axis {
                pp_domain::printers::Axis::X => "X",
                pp_domain::printers::Axis::Y => "Y",
                pp_domain::printers::Axis::Z => "Z",
            };
            gcode(format!("G91\nG1 {axis}{distance_mm} F1200\nG90"))
        }
        PrinterCommand::SetFan { percent } => gcode(format!("M106 P1 S{}", percent * 255 / 100)),
        // Пользовательские макросы есть только у Klipper.
        PrinterCommand::RunMacro { .. } => return Err(PrinterError::Unsupported),
    })
}

/// Забирает один JPEG-кадр с локальной камеры принтера.
///
/// Протокол: TLS на порту 6000, 80-байтный пакет авторизации `bblp` +
/// код доступа, затем 16-байтный заголовок кадра и сам JPEG.
pub(crate) async fn frame(row: &Registration, secret: &str) -> Result<Vec<u8>, PrinterError> {
    frame_at(row, secret, CAMERA_PORT).await
}

async fn frame_at(row: &Registration, secret: &str, port: u16) -> Result<Vec<u8>, PrinterError> {
    let PrinterConnection::Local {
        address,
        protocol: PrinterProtocol::Bambu,
        ..
    } = &row.printer.connection
    else {
        return Err(PrinterError::Unsupported);
    };
    let address = *address;
    let pin = row.tls_pin.clone().ok_or(PrinterError::Tls)?;
    let provider = rustls::crypto::ring::default_provider();
    let algorithms = provider.signature_verification_algorithms;
    let config = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|_| PrinterError::Tls)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedCertificate(Some(pin), algorithms)))
        .with_no_client_auth();
    let connector = rumqttc::tokio_rustls::TlsConnector::from(Arc::new(config));
    let socket = tokio::net::TcpStream::connect((address, port))
        .await
        .map_err(|_| PrinterError::Network)?;
    let mut stream = connector
        .connect(ServerName::IpAddress(address.into()), socket)
        .await
        .map_err(|_| PrinterError::Tls)?;

    let code = secret.as_bytes();
    if code.is_empty() || code.len() > 32 {
        return Err(PrinterError::Authentication);
    }
    let mut auth = [0u8; 80];
    auth[0..4].copy_from_slice(&0x40u32.to_le_bytes());
    auth[4..8].copy_from_slice(&0x3000u32.to_le_bytes());
    auth[16..20].copy_from_slice(b"bblp");
    auth[48..48 + code.len()].copy_from_slice(code);
    stream
        .write_all(&auth)
        .await
        .map_err(|_| PrinterError::Network)?;

    let mut header = [0u8; 16];
    stream
        .read_exact(&mut header)
        .await
        .map_err(|_| PrinterError::Network)?;
    let size = usize::try_from(u32::from_le_bytes([
        header[0], header[1], header[2], header[3],
    ]))
    .map_err(|_| PrinterError::Invalid)?;
    if !(2..=CAMERA_FRAME_MAX_BYTES).contains(&size) {
        return Err(PrinterError::Invalid);
    }
    let mut jpeg = vec![0u8; size];
    stream
        .read_exact(&mut jpeg)
        .await
        .map_err(|_| PrinterError::Network)?;
    if jpeg[0] != 0xFF || jpeg[1] != 0xD8 {
        return Err(PrinterError::Invalid);
    }
    Ok(jpeg)
}

/// Возможности Bambu-принтера по данным последнего отчёта.
#[must_use]
pub(crate) fn capabilities(row: &Registration, telemetry: &Telemetry) -> PrinterCapabilities {
    let local = matches!(&row.printer.connection, PrinterConnection::Local { .. });
    PrinterCapabilities {
        camera: local && camera_likely(row.printer.model.as_deref()),
        ams: telemetry.ams.is_some(),
        controls: true,
        jog: true,
        macros: Vec::new(),
    }
}

/// X1/H2/P2S отдают видео по RTSP, который в 0.2.3 не поддерживается.
fn camera_likely(model: Option<&str>) -> bool {
    model.is_none_or(|model| {
        let model = model.trim().to_ascii_uppercase();
        !(model.starts_with("X1")
            || model.starts_with("X2")
            || model.starts_with("H2")
            || model.starts_with("P2"))
    })
}

pub(crate) async fn fingerprint(address: std::net::IpAddr) -> Result<String, PrinterError> {
    let provider = rustls::crypto::ring::default_provider();
    let algorithms = provider.signature_verification_algorithms;
    // Discovery sends no MQTT credentials. Only a confirmed fingerprint can be used for MQTT.
    let config = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|_| PrinterError::Tls)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedCertificate(None, algorithms)))
        .with_no_client_auth();
    let connector = rumqttc::tokio_rustls::TlsConnector::from(Arc::new(config));
    let socket = tokio::net::TcpStream::connect((address, 8883))
        .await
        .map_err(|_| PrinterError::Network)?;
    let stream = connector
        .connect(ServerName::IpAddress(address.into()), socket)
        .await
        .map_err(|_| PrinterError::Tls)?;
    let cert = stream
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|chain| chain.first())
        .ok_or(PrinterError::Tls)?;
    Ok(format!("{:x}", Sha256::digest(cert.as_ref())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pp_domain::printers::Printer;
    use serde_json::json;
    use tokio::time::timeout;

    #[test]
    fn merges_partial_reports_and_discards_previous_job() {
        let mut telemetry = Telemetry::default();
        assert!(merge(
            &mut telemetry,
            &json!({"subtask_name":"old","mc_percent":85,"nozzle_temper":0})
        ));
        assert!(merge(&mut telemetry, &json!({"layer_num":12})));
        assert_eq!(telemetry.progress_percent, Some(85));
        assert!(merge(
            &mut telemetry,
            &json!({"subtask_name":"new","mc_percent":0})
        ));
        assert_eq!(telemetry.progress_percent, Some(0));
        assert_eq!(telemetry.nozzle_celsius, Some(0.0));
        assert_eq!(telemetry.current_layer, None);
        assert_eq!(telemetry.bed_celsius, None);
        assert!(!merge(
            &mut telemetry,
            &json!({"mc_percent":200,"layer_num":-1})
        ));
    }

    async fn read_packet(stream: &mut (impl tokio::io::AsyncRead + Unpin)) -> (u8, Vec<u8>) {
        use tokio::io::AsyncReadExt;
        let kind = stream.read_u8().await.expect("header");
        let len = stream.read_u8().await.expect("length") as usize;
        assert!(len < 128, "fixture uses single-byte MQTT lengths");
        let mut body = vec![0; len];
        stream.read_exact(&mut body).await.expect("body");
        (kind, body)
    }

    #[tokio::test]
    async fn mqtt_requires_the_pinned_certificate_and_receives_a_print_report() {
        use pp_domain::printers::Printer;
        use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
        use tokio::{io::AsyncWriteExt, net::TcpListener, time::timeout};

        let pair =
            rcgen::generate_simple_self_signed(vec!["localhost".into()]).expect("certificate");
        let cert = pair.cert.der().clone();
        let pin = format!("{:x}", Sha256::digest(cert.as_ref()));
        let server =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .expect("protocol")
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert],
                    PrivatePkcs8KeyDer::from(pair.key_pair.serialize_der()).into(),
                )
                .expect("server certificate");
        let acceptor = rumqttc::tokio_rustls::TlsAcceptor::from(Arc::new(server));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("listener");
        let endpoint = listener.local_addr().expect("address");
        let task = tokio::spawn(async move {
            let (wrong, _) = listener.accept().await.expect("wrong-pin client");
            if let Ok(mut stream) = acceptor.accept(wrong).await {
                let mut bytes = [0];
                assert!(!matches!(
                    tokio::io::AsyncReadExt::read(&mut stream, &mut bytes).await,
                    Ok(1)
                ));
            }

            let (denied, _) = listener.accept().await.expect("denied client");
            let mut stream = acceptor.accept(denied).await.expect("TLS");
            assert_eq!(read_packet(&mut stream).await.0, 0x10);
            stream.write_all(&[0x20, 2, 0, 5]).await.expect("refused");

            let (allowed, _) = listener.accept().await.expect("allowed client");
            let mut stream = acceptor.accept(allowed).await.expect("TLS");
            let (kind, connect) = read_packet(&mut stream).await;
            assert_eq!(kind, 0x10);
            assert!(connect.windows(4).any(|bytes| bytes == b"bblp"));
            assert!(connect.windows(8).any(|bytes| bytes == b"testcode"));
            stream.write_all(&[0x20, 2, 0, 0]).await.expect("connack");
            let (kind, subscribe) = read_packet(&mut stream).await;
            assert_eq!(kind, 0x82);
            assert!(subscribe.ends_with(b"device/TEST/report\x00"));
            stream
                .write_all(&[0x90, 3, subscribe[0], subscribe[1], 0])
                .await
                .expect("suback");
            let (_, request) = read_packet(&mut stream).await;
            assert!(request.windows(7).any(|bytes| bytes == b"pushall"));
            let topic = b"device/TEST/report";
            let payload = br#"{"print":{"mc_percent":0,"nozzle_temper":45}}"#;
            let mut publish = vec![
                0x30,
                (2 + topic.len() + payload.len()) as u8,
                0,
                topic.len() as u8,
            ];
            publish.extend(topic);
            publish.extend(payload);
            stream.write_all(&publish).await.expect("publish");
            let _ = tokio::io::AsyncReadExt::read_u8(&mut stream).await;
        });
        let mut row = Registration {
            printer: Printer {
                id: "printer".into(),
                name: "Printer".into(),
                serial: "TEST".into(),
                model: None,
                connection: PrinterConnection::Local {
                    address: endpoint.ip(),
                    protocol: PrinterProtocol::Bambu,
                    port: None,
                },
            },
            secret_ref: None,
            tls_pin: Some("a".repeat(64)),
        };
        let run = async {
            assert!(matches!(
                reports_at(&row, "testcode".into(), endpoint.port(), |_| false).await,
                Err(PrinterError::Tls)
            ));
            row.tls_pin = Some(pin);
            assert!(matches!(
                reports_at(&row, "wrong".into(), endpoint.port(), |_| false).await,
                Err(PrinterError::Authentication)
            ));
            let mut telemetry = Telemetry::default();
            reports_at(&row, "testcode".into(), endpoint.port(), |report| {
                merge(&mut telemetry, report)
            })
            .await
            .expect("report");
            assert_eq!(telemetry.progress_percent, Some(0));
            assert_eq!(telemetry.nozzle_celsius, Some(45.0));
            task.await.expect("broker fixture");
        };
        timeout(Duration::from_secs(5), run)
            .await
            .expect("MQTT fixture completes");
    }

    #[test]
    fn ams_report_becomes_units_and_trays() {
        let report = json!({
            "ams": {
                "tray_now": "4",
                "ams": [
                    {"id":"0","humidity":"4","temp":"24.1","tray":[
                        {"id":"0","tray_type":"PLA","tray_color":"FF0000FF","remain":-1},
                        {"id":"1","tray_type":"","tray_color":"00000000","remain":0}
                    ]},
                    {"id":"1","humidity":"5","temp":"25.0","tray":[
                        {"id":"0","tray_type":"PETG","tray_color":"00FF00FF","remain":"42"}
                    ]}
                ]
            }
        });
        let mut telemetry = Telemetry::default();
        assert!(merge(&mut telemetry, &report));
        let ams = telemetry.ams.expect("ams state");
        assert_eq!(ams.units.len(), 2);
        assert_eq!(ams.units[0].trays.len(), 1, "empty slot is skipped");
        assert_eq!(ams.units[0].humidity, Some(4));
        assert_eq!(ams.units[0].temperature, Some(24.1));
        assert_eq!(ams.units[0].trays[0].material.as_deref(), Some("PLA"));
        assert_eq!(ams.units[0].trays[0].color.as_deref(), Some("#FF0000"));
        assert_eq!(ams.units[0].trays[0].remaining_percent, None);
        assert!(!ams.units[0].trays[0].active);
        assert_eq!(ams.units[1].trays[0].remaining_percent, Some(42));
        assert!(ams.units[1].trays[0].active, "tray_now=4 is unit 1 slot 0");
    }

    #[test]
    fn missing_ams_is_not_faked() {
        let mut telemetry = Telemetry::default();
        assert!(!merge(&mut telemetry, &json!({"ams":{"ams_exists":false}})));
        assert!(telemetry.ams.is_none());
    }

    #[test]
    fn commands_map_to_printer_payloads() {
        let pause = payload(&PrinterCommand::Pause).expect("pause");
        assert_eq!(pause["print"]["command"], json!("pause"));

        let speed = payload(&PrinterCommand::SetSpeed { percent: 120 }).expect("speed");
        assert_eq!(speed["print"]["param"], json!("3"));

        let jog = payload(&PrinterCommand::Jog {
            axis: pp_domain::printers::Axis::Z,
            distance_mm: -10,
        })
        .expect("jog");
        assert!(
            jog["print"]["param"]
                .as_str()
                .expect("param")
                .contains("G91")
        );

        let nozzle = payload(&PrinterCommand::SetTemperature {
            heater: Heater::Nozzle,
            celsius: 210,
        })
        .expect("temperature");
        assert_eq!(nozzle["print"]["param"], json!("M104 S210"));

        assert!(matches!(
            payload(&PrinterCommand::RunMacro {
                name: "START_PRINT".into()
            }),
            Err(PrinterError::Unsupported)
        ));
        assert!(matches!(
            payload(&PrinterCommand::SetFan { percent: 150 }),
            Err(PrinterError::Invalid)
        ));
    }

    #[test]
    fn capabilities_follow_model_and_connection() {
        let telemetry = Telemetry::default();
        let mut row = Registration {
            printer: Printer {
                id: "printer".into(),
                name: "Printer".into(),
                serial: "TEST".into(),
                model: Some("P1S".into()),
                connection: PrinterConnection::Local {
                    address: "192.168.1.20".parse().expect("ip"),
                    protocol: PrinterProtocol::Bambu,
                    port: None,
                },
            },
            secret_ref: None,
            tls_pin: None,
        };
        assert!(capabilities(&row, &telemetry).camera);
        row.printer.model = Some("X1C".into());
        assert!(!capabilities(&row, &telemetry).camera);
        row.printer.connection = PrinterConnection::Cloud {
            account_id: "global:user".into(),
        };
        assert!(!capabilities(&row, &telemetry).camera);
    }

    #[tokio::test]
    async fn camera_frame_uses_auth_packet_and_reads_jpeg() {
        use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
        use tokio::net::TcpListener;

        let pair =
            rcgen::generate_simple_self_signed(vec!["localhost".into()]).expect("certificate");
        let cert = pair.cert.der().clone();
        let pin = format!("{:x}", Sha256::digest(cert.as_ref()));
        let server =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .expect("protocol")
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert],
                    PrivatePkcs8KeyDer::from(pair.key_pair.serialize_der()).into(),
                )
                .expect("server certificate");
        let acceptor = rumqttc::tokio_rustls::TlsAcceptor::from(Arc::new(server));
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("listener");
        let endpoint = listener.local_addr().expect("address");
        let jpeg = b"\xff\xd8fake-jpeg-body\xff\xd9".to_vec();
        let expected = jpeg.clone();
        let task = tokio::spawn(async move {
            let (raw, _) = listener.accept().await.expect("client");
            let mut stream = acceptor.accept(raw).await.expect("TLS");
            let mut auth = [0u8; 80];
            tokio::io::AsyncReadExt::read_exact(&mut stream, &mut auth)
                .await
                .expect("auth packet");
            assert_eq!(&auth[0..4], &0x40u32.to_le_bytes());
            assert_eq!(&auth[4..8], &0x3000u32.to_le_bytes());
            assert_eq!(&auth[16..20], b"bblp");
            assert_eq!(&auth[48..56], b"testcode");
            let mut frame = Vec::new();
            frame.extend_from_slice(&(expected.len() as u32).to_le_bytes());
            frame.extend_from_slice(&0u32.to_le_bytes());
            frame.extend_from_slice(&1u32.to_le_bytes());
            frame.extend_from_slice(&0u32.to_le_bytes());
            frame.extend_from_slice(&expected);
            tokio::io::AsyncWriteExt::write_all(&mut stream, &frame)
                .await
                .expect("frame");
            let _ = tokio::io::AsyncReadExt::read_u8(&mut stream).await;
        });

        let row = Registration {
            printer: Printer {
                id: "printer".into(),
                name: "Printer".into(),
                serial: "TEST".into(),
                model: Some("P1S".into()),
                connection: PrinterConnection::Local {
                    address: endpoint.ip(),
                    protocol: PrinterProtocol::Bambu,
                    port: None,
                },
            },
            secret_ref: None,
            tls_pin: Some(pin),
        };
        let frame = timeout(
            Duration::from_secs(5),
            frame_at(&row, "testcode", endpoint.port()),
        )
        .await
        .expect("camera does not hang")
        .expect("frame");
        assert_eq!(frame, jpeg);
        task.await.expect("camera fixture");
    }

    #[tokio::test]
    async fn camera_is_unsupported_for_klipper() {
        let row = Registration {
            printer: Printer {
                id: "printer".into(),
                name: "Printer".into(),
                serial: "KLIPPER".into(),
                model: None,
                connection: PrinterConnection::Local {
                    address: "192.168.1.30".parse().expect("ip"),
                    protocol: PrinterProtocol::Klipper,
                    port: None,
                },
            },
            secret_ref: None,
            tls_pin: None,
        };
        assert!(matches!(
            frame(&row, "code").await,
            Err(PrinterError::Unsupported)
        ));
    }
}
