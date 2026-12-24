//! Транспорт Bambu Lab: телеметрия по MQTT, команды и кадр с камеры.
//!
//! Локальный принтер проверяется закреплённым отпечатком TLS-сертификата,
//! облачный — обычной цепочкой корневых сертификатов. Камера доступна только
//! по локальной сети: облачный аккаунт отдаёт видео через P2P-ретранслятор,
//! который в этом модуле сознательно не реализуется.

use std::{sync::Arc, time::Duration};

use pp_domain::history::BAMBU_CANCEL_ERROR;
use pp_domain::printers::{
    AmsState, AmsTray, AmsUnit, BED_HARD_MAX_CELSIUS, CameraMode, FanState, Heater, LightState,
    NOZZLE_HARD_MAX_CELSIUS, PrintTask, PrinterCapabilities, PrinterCommand, PrinterConnection,
    PrinterProtocol, SensorReading, Telemetry, TemperatureLimits,
};
use pp_store::printers::Registration;
use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, Outgoing, QoS, Transport};
use rustls::{
    ClientConfig, DigitallySignedStruct, Error, RootCertStore, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::WebPkiSupportedAlgorithms,
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::printers::PrinterError;

/// Порт локальной камеры Bambu (JPEG-поток поверх TLS).
pub(crate) const CAMERA_PORT: u16 = 6000;

/// Верхняя граница кадра: защита от подмены длины в заголовке.
const CAMERA_FRAME_MAX_BYTES: usize = 8 * 1024 * 1024;

/// Порт MQTT принтера и облака.
const MQTT_PORT: u16 = 8883;

/// Сколько ждать быструю отправку аварийной остановки через живой канал.
const EMERGENCY_FAST_PATH: Duration = Duration::from_secs(1);

/// Сколько ждать подтверждения команды от брокера.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(8);

/// Проверка TLS по закреплённому SHA-256 отпечатку.
///
/// Сертификаты принтера бывают X.509 v1, которые webpki не принимает, поэтому
/// цепочка не проверяется: подлинность задаёт точный отпечаток сертификата,
/// который пользователь подтверждает (для MQTT — pin, для камеры — отдельное
/// подтверждение). Отпечаток сверяется на каждом соединении. Подпись
/// рукопожатия проверяется открытым ключом этого сертификата
/// ([`verify_signature`]), иначе копию публичного сертификата мог бы
/// предъявить любой узел без закрытого ключа.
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
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_signature(message, certificate, signature)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        // TLS 1.3 запрещает PKCS#1 v1.5 в CertificateVerify (RFC 8446, 4.4.3).
        if matches!(
            signature.scheme,
            SignatureScheme::RSA_PKCS1_SHA256
                | SignatureScheme::RSA_PKCS1_SHA384
                | SignatureScheme::RSA_PKCS1_SHA512
        ) {
            return Err(Error::PeerMisbehaved(
                rustls::PeerMisbehaved::SignedHandshakeWithUnadvertisedSigScheme,
            ));
        }
        verify_signature(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.1
            .supported_schemes()
            .into_iter()
            .filter(|scheme| signature_algorithm(*scheme).is_some())
            .collect()
    }
}

/// Алгоритм ring для схемы подписи TLS; неизвестная схема не принимается.
fn signature_algorithm(
    scheme: SignatureScheme,
) -> Option<&'static dyn ring::signature::VerificationAlgorithm> {
    use ring::signature as sig;
    Some(match scheme {
        // shortcut: ECDSA_NISTP256_SHA256 считается кривой P-256, как в TLS 1.3;
        // сертификат TLS 1.2 на другой кривой не пройдёт проверку.
        SignatureScheme::ECDSA_NISTP256_SHA256 => &sig::ECDSA_P256_SHA256_ASN1,
        SignatureScheme::ECDSA_NISTP384_SHA384 => &sig::ECDSA_P384_SHA384_ASN1,
        SignatureScheme::RSA_PSS_SHA256 => &sig::RSA_PSS_2048_8192_SHA256,
        SignatureScheme::RSA_PSS_SHA384 => &sig::RSA_PSS_2048_8192_SHA384,
        SignatureScheme::RSA_PSS_SHA512 => &sig::RSA_PSS_2048_8192_SHA512,
        SignatureScheme::RSA_PKCS1_SHA256 => &sig::RSA_PKCS1_2048_8192_SHA256,
        SignatureScheme::RSA_PKCS1_SHA384 => &sig::RSA_PKCS1_2048_8192_SHA384,
        SignatureScheme::RSA_PKCS1_SHA512 => &sig::RSA_PKCS1_2048_8192_SHA512,
        SignatureScheme::ED25519 => &sig::ED25519,
        _ => return None,
    })
}

/// Проверяет подпись рукопожатия открытым ключом сертификата.
///
/// Ключ извлекается через `x509-parser`, который, в отличие от webpki,
/// принимает сертификаты X.509 v1.
fn verify_signature(
    message: &[u8],
    certificate: &CertificateDer<'_>,
    signature: &DigitallySignedStruct,
) -> Result<HandshakeSignatureValid, Error> {
    let algorithm = signature_algorithm(signature.scheme).ok_or(Error::PeerIncompatible(
        rustls::PeerIncompatible::NoSignatureSchemesInCommon,
    ))?;
    let (_, parsed) = x509_parser::parse_x509_certificate(certificate.as_ref())
        .map_err(|_| Error::InvalidCertificate(rustls::CertificateError::BadEncoding))?;
    let key = &parsed.tbs_certificate.subject_pki.subject_public_key.data;
    ring::signature::UnparsedPublicKey::new(algorithm, key)
        .verify(message, signature.signature())
        .map(|()| HandshakeSignatureValid::assertion())
        .map_err(|_| Error::InvalidCertificate(rustls::CertificateError::BadSignature))
}

pub(crate) async fn reports(
    row: &Registration,
    secret: String,
    on_report: impl FnMut(&Value) -> bool,
) -> Result<(), PrinterError> {
    reports_at(row, secret, 8883, on_report).await
}

/// Канал отправки команд через уже открытое соединение телеметрии.
///
/// Каждая команда раньше открывала собственное TLS/MQTT-соединение: для
/// облака это секунды на DNS, рукопожатие и CONNECT. Через живой канал
/// команда уходит сразу.
#[derive(Debug, Clone)]
pub(crate) struct Link {
    client: AsyncClient,
    request_topic: String,
}

impl Link {
    /// Отправляет полезную нагрузку в топик запросов принтера.
    pub(crate) async fn send(&self, payload: &Value) -> Result<(), PrinterError> {
        tokio::time::timeout(
            COMMAND_TIMEOUT,
            self.client.publish(
                &self.request_topic,
                QoS::AtMostOnce,
                false,
                payload.to_string(),
            ),
        )
        .await
        .map_err(|_| PrinterError::Timeout)?
        .map_err(|_| PrinterError::Network)
    }
}

/// Телеметрия с каналом для команд: `on_ready` получает [`Link`] после подписки.
pub(crate) async fn reports_linked(
    row: &Registration,
    secret: String,
    on_ready: impl FnMut(Link),
    on_report: impl FnMut(&Value) -> bool,
) -> Result<(), PrinterError> {
    reports_with(row, secret, 8883, on_ready, on_report).await
}

async fn reports_at(
    row: &Registration,
    secret: String,
    port: u16,
    on_report: impl FnMut(&Value) -> bool,
) -> Result<(), PrinterError> {
    reports_with(row, secret, port, |_| {}, on_report).await
}

async fn reports_with(
    row: &Registration,
    secret: String,
    port: u16,
    mut on_ready: impl FnMut(Link),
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
                        on_ready(Link { client: client.clone(), request_topic: request_topic.clone() });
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

pub(crate) fn merge_with_model(
    telemetry: &mut Telemetry,
    report: &Value,
    model: Option<&str>,
) -> bool {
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

    let state = text("gcode_state").map(|state| state.to_ascii_uppercase());
    let job = text("subtask_name");
    let changed_job = job.is_some() && job != telemetry.job;
    let current_state = state.clone().or_else(|| telemetry.state.clone());
    seen |= merge_task(
        &mut telemetry.task,
        report,
        telemetry.state.as_deref(),
        state.as_deref(),
    );
    let idle = current_state.as_deref() == Some("IDLE");
    let terminal = matches!(
        current_state.as_deref(),
        Some("FINISH" | "FAILED" | "CANCELLED")
    );
    if idle || changed_job {
        // Новая или отсутствующая печать: старые значения задания не должны
        // переезжать в следующий отчёт.
        telemetry.job = None;
        telemetry.progress_percent = None;
        telemetry.remaining_minutes = None;
        telemetry.current_layer = None;
        telemetry.total_layers = None;
        telemetry.stage = None;
        telemetry.prepare_percent = None;
    }
    if terminal {
        telemetry.remaining_minutes = None;
        telemetry.stage = None;
        telemetry.prepare_percent = None;
        if current_state.as_deref() != Some("FINISH") {
            telemetry.progress_percent = None;
            telemetry.current_layer = None;
        }
    }
    let blocked = idle || terminal;
    let finished = current_state.as_deref() == Some("FINISH");
    set!(state, state);

    let active = matches!(
        current_state.as_deref(),
        Some("RUNNING" | "PREPARE" | "PAUSE")
    );
    if !blocked || finished {
        set!(
            progress_percent,
            uint("mc_percent")
                .or_else(|| uint("percent"))
                .filter(|n| *n <= 100)
                .map(|n| n as u8)
        );
    }
    if !blocked {
        set!(job, job);
        set!(current_layer, uint("layer_num"));
        set!(total_layers, uint("total_layer_num"));
        set!(stage, uint("stg_cur"));
    }
    if active {
        // `mc_remaining_time` и `remain_time` — минуты. Ноль означает
        // «неизвестно», а не «печать закончится сейчас».
        set!(
            remaining_minutes,
            uint("mc_remaining_time")
                .or_else(|| uint("remain_time"))
                .filter(|minutes| *minutes > 0)
        );
        set!(
            prepare_percent,
            uint("prepare_per")
                .or_else(|| uint("gcode_file_prepare_percent"))
                .filter(|percent| *percent <= 100)
                .map(|percent| percent as u8)
                .filter(|_| current_state.as_deref() == Some("PREPARE"))
        );
    }
    set!(speed_percent, uint("spd_mag"));
    set!(speed_level, uint("spd_lvl"));
    set!(print_type, text("print_type"));
    set!(local_ip, local_ip(report));
    set!(wifi_signal_dbm, wifi_signal(report));

    set!(nozzle_celsius, decimal("nozzle_temper"));
    set!(nozzle_target_celsius, decimal("nozzle_target_temper"));
    set!(bed_celsius, decimal("bed_temper"));
    set!(bed_target_celsius, decimal("bed_target_temper"));
    // P1/A1 присылают `chamber_temper` как заглушку; настоящий датчик есть
    // только у моделей с камерой.
    if model_has_chamber(model) {
        set!(chamber_celsius, decimal("chamber_temper"));
    } else {
        telemetry.chamber_celsius = None;
    }

    if let Some(update) = fan_states(report) {
        // Отчёт бывает частичным (только изменившийся вентилятор): обновляем
        // пришедшие, остальные оставляем.
        let mut fans = std::mem::take(&mut telemetry.fans);
        for fan in update {
            match fans.iter_mut().find(|known| known.id == fan.id) {
                Some(known) => *known = fan,
                None => fans.push(fan),
            }
        }
        if report.get("aux_part_fan").and_then(Value::as_bool) == Some(false) {
            fans.retain(|fan| fan.id != "auxiliary");
        }
        telemetry.part_fan_level = fans
            .iter()
            .find(|fan| fan.id == "part")
            .and_then(|fan| fan.percent);
        telemetry.auxiliary_fan_level = fans
            .iter()
            .find(|fan| fan.id == "auxiliary")
            .and_then(|fan| fan.percent);
        telemetry.chamber_fan_level = fans
            .iter()
            .find(|fan| fan.id == "chamber")
            .and_then(|fan| fan.percent);
        telemetry.fans = fans;
        seen = true;
    }

    if let Some(update) = light_states(report) {
        // Как и вентиляторы: частичный отчёт не стирает остальные узлы.
        for light in update {
            match telemetry
                .lights
                .iter_mut()
                .find(|known| known.node == light.node)
            {
                Some(known) => *known = light,
                None => telemetry.lights.push(light),
            }
        }
        seen = true;
    }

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
    if seen {
        telemetry.sensors = sensors(telemetry);
    }
    seen
}

/// Состояния, в которых задание идёт.
fn is_printing(state: Option<&str>) -> bool {
    matches!(state, Some("PREPARE" | "RUNNING" | "PAUSE"))
}

/// Обновляет сведения о задании для истории печати.
///
/// Раскладка `ams_mapping` приходит один раз, в команде старта, поэтому
/// хранится до конца печати; `mapping` новых прошивок — часть полного отчёта.
fn merge_task(
    task: &mut PrintTask,
    report: &Value,
    before: Option<&str>,
    after: Option<&str>,
) -> bool {
    let known = task.clone();
    let text = |key: &str| {
        let value = report.get(key)?;
        let value = value
            .as_str()
            .map(str::to_owned)
            .or_else(|| Some(value.as_u64()?.to_string()))?;
        (!value.is_empty() && value != "0").then_some(value)
    };
    if after.is_some() && is_printing(before) && !is_printing(after) {
        task.start_mapping = None;
    }
    if is_printing(after) && !is_printing(before) {
        task.cancelled = false;
    }
    task.state_known |= after.is_some() && report.get("gcode_state").is_some();
    if let Some(name) = text("subtask_name") {
        task.name = Some(name);
    }
    // У печати по локальной сети номер — «0»: прежний облачный не её.
    if report.get("task_id").is_some() {
        task.id = text("task_id");
    }
    if let Some(file) = text("gcode_file") {
        task.file = Some(file);
    }
    if report.get("plate_idx").is_some() {
        task.plate_index = text("plate_idx").and_then(|plate| plate.parse().ok());
    }
    if let Some(started) = text("gcode_start_time").and_then(|time| time.parse().ok()) {
        task.started_at = chrono::DateTime::from_timestamp(started, 0);
    }
    let slots = |key: &str, location: fn(u64) -> Option<(u8, u8)>| {
        let items = report.get(key)?.as_array()?;
        (!items.is_empty()).then(|| {
            items
                .iter()
                .map(|item| item.as_u64().and_then(location))
                .collect::<Vec<_>>()
        })
    };
    if let Some(mapping) = slots("mapping", |value| {
        // Юнит в старшем байте; 254 и 255 — внешние катушки.
        let (unit, slot) = (u8::try_from(value >> 8).ok()?, (value & 0xFF) as u8);
        (unit < 254).then_some((unit, slot))
    }) {
        task.mapping = Some(mapping);
    }
    if let Some(mapping) = slots("ams_mapping", |value| match value {
        0..=15 => Some(((value / 4) as u8, (value % 4) as u8)),
        16..=23 => Some(((128 + value - 16) as u8, 0)),
        24..=27 => Some((16, (value - 24) as u8)),
        _ => None,
    }) {
        task.start_mapping = Some(mapping);
    }
    if report.get("print_error").and_then(Value::as_u64) == Some(u64::from(BAMBU_CANCEL_ERROR)) {
        task.cancelled = true;
    }
    *task != known
}

/// Проверочная обёртка без модели: датчик камеры в таких отчётах не ждём.
#[cfg(test)]
pub(crate) fn merge(telemetry: &mut Telemetry, report: &Value) -> bool {
    merge_with_model(telemetry, report, None)
}

/// Модели с настоящим датчиком температуры камеры.
fn model_has_chamber(model: Option<&str>) -> bool {
    model.is_some_and(|model| {
        let model = model.trim().to_ascii_uppercase();
        model.starts_with("X1")
            || model.starts_with("X2")
            || model.starts_with("H2")
            || model.starts_with("P2S")
    })
}

/// Пределы нагрева по модели; неизвестная модель — консервативные значения.
pub(crate) fn model_limits(model: Option<&str>) -> TemperatureLimits {
    let Some(model) = model else {
        return TemperatureLimits::default();
    };
    let model = model.trim().to_ascii_uppercase();
    if model.starts_with("H2") {
        return TemperatureLimits {
            nozzle_max: 350,
            bed_max: 120,
        };
    }
    if model.starts_with("X1") || model.starts_with("X2") {
        return TemperatureLimits {
            nozzle_max: 300,
            bed_max: 120,
        };
    }
    if model.starts_with("A1") && model.contains("MINI") {
        return TemperatureLimits {
            nozzle_max: 300,
            bed_max: 80,
        };
    }
    TemperatureLimits {
        nozzle_max: NOZZLE_HARD_MAX_CELSIUS.min(300),
        bed_max: BED_HARD_MAX_CELSIUS.min(100),
    }
}

/// Bambu присылает скорость вентилятора «шестернёй» 0–15.
fn fan_percent(value: &Value) -> Option<u8> {
    let gear = value
        .as_u64()
        .or_else(|| value.as_str()?.trim().parse().ok())?;
    let gear = gear.min(15);
    Some(((gear as f64 / 15.0) * 100.0).round() as u8)
}

/// Собирает список вентиляторов только из полей, которые пришли в отчёте.
fn fan_states(report: &Value) -> Option<Vec<FanState>> {
    let mut fans = Vec::new();
    let mut push = |field: &str, id: &str, name: Option<&str>, controllable: bool| {
        if let Some(value) = report.get(field) {
            fans.push(FanState {
                id: id.to_owned(),
                name: name.map(str::to_owned),
                percent: fan_percent(value),
                controllable,
                switch_only: false,
            });
        }
    };
    push("cooling_fan_speed", "part", None, true);
    push("big_fan1_speed", "auxiliary", None, true);
    push("big_fan2_speed", "chamber", None, true);
    push("heatbreak_fan_speed", "heatbreak", None, false);
    if fans.is_empty() {
        return None;
    }
    Some(fans)
}

/// Узлы подсветки из отчёта; fallback — бит 7 поля `cfg` (NP-протокол).
fn light_states(report: &Value) -> Option<Vec<LightState>> {
    if let Some(items) = report.get("lights_report").and_then(Value::as_array) {
        let lights: Vec<LightState> = items
            .iter()
            .filter_map(|item| {
                let node = item.get("node")?.as_str()?.trim().to_owned();
                let mode = item.get("mode")?.as_str()?.trim().to_owned();
                (!node.is_empty() && !mode.is_empty()).then_some(LightState {
                    node,
                    mode,
                    percent: None,
                })
            })
            .collect();
        if !lights.is_empty() {
            return Some(lights);
        }
    }
    let cfg = report
        .get("cfg")
        .and_then(Value::as_str)
        .and_then(|value| u64::from_str_radix(value.trim_start_matches("0x"), 16).ok())?;
    Some(vec![LightState {
        node: "chamber_light".to_owned(),
        mode: if (cfg >> 7) & 1 == 1 { "on" } else { "off" }.to_owned(),
        percent: None,
    }])
}

/// Все температурные датчики, о которых известно из отчёта.
fn sensors(telemetry: &Telemetry) -> Vec<SensorReading> {
    let mut sensors = Vec::new();
    if telemetry.nozzle_celsius.is_some() || telemetry.nozzle_target_celsius.is_some() {
        sensors.push(SensorReading {
            id: "nozzle".to_owned(),
            name: None,
            actual: telemetry.nozzle_celsius,
            target: telemetry.nozzle_target_celsius,
        });
    }
    if telemetry.bed_celsius.is_some() || telemetry.bed_target_celsius.is_some() {
        sensors.push(SensorReading {
            id: "bed".to_owned(),
            name: None,
            actual: telemetry.bed_celsius,
            target: telemetry.bed_target_celsius,
        });
    }
    if telemetry.chamber_celsius.is_some() {
        sensors.push(SensorReading {
            id: "chamber".to_owned(),
            name: None,
            actual: telemetry.chamber_celsius,
            target: None,
        });
    }
    if let Some(ams) = &telemetry.ams {
        for unit in &ams.units {
            if unit.temperature.is_some() {
                sensors.push(SensorReading {
                    id: format!("ams.{}", unit.index),
                    name: Some(format!("AMS {}", unit.index + 1)),
                    actual: unit.temperature,
                    target: None,
                });
            }
        }
    }
    sensors
}

/// Уровень Wi-Fi: Bambu присылает `"-55dBm"` или число.
fn wifi_signal(report: &Value) -> Option<i32> {
    match report.get("wifi_signal")? {
        Value::Number(number) => number.as_i64().and_then(|value| i32::try_from(value).ok()),
        Value::String(text) => text.trim().trim_end_matches("dBm").trim().parse().ok(),
        _ => None,
    }
}

/// Локальный IPv4 принтера: `net.info[].ip` — little-endian число.
fn local_ip(report: &Value) -> Option<std::net::IpAddr> {
    let info = report.get("net")?.get("info")?.as_array()?;
    let raw = info.iter().find_map(|entry| number(entry.get("ip")))?;
    let raw = u32::try_from(raw).ok()?;
    // `net.info[].ip` приходит little-endian: байты адреса идут в обратном порядке.
    Some(std::net::IpAddr::V4(std::net::Ipv4Addr::from(
        raw.to_le_bytes(),
    )))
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
    // Бит `юнит * 4 + слот` снят — в слоте нет катушки, даже если принтер
    // ещё помнит её материал.
    let exists = ams
        .get("tray_exist_bits")
        .and_then(Value::as_str)
        .and_then(|bits| u64::from_str_radix(bits.trim_start_matches("0x"), 16).ok());
    let mut empty_slots = Vec::new();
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
                let slot = tray
                    .get("id")
                    .and_then(Value::as_str)
                    .and_then(|id| id.parse::<u8>().ok())
                    .unwrap_or_else(|| u8::try_from(position).unwrap_or(u8::MAX));
                if index < 4
                    && slot < 4
                    && exists.is_some_and(|bits| (bits >> (index * 4 + slot)) & 1 == 0)
                {
                    empty_slots.push((index, slot));
                    continue;
                }
                let material = tray
                    .get("tray_type")
                    .and_then(Value::as_str)
                    .filter(|value| !value.trim().is_empty());
                let color = tray_color(tray.get("tray_color").and_then(Value::as_str));
                if material.is_none() && color.is_none() {
                    continue;
                }
                let remaining_percent = signed(tray.get("remain"))
                    .filter(|value| (0..=100).contains(value))
                    .map(|value| value as u8);
                trays.push(AmsTray {
                    slot,
                    material: material.map(str::to_owned),
                    color,
                    remaining_percent,
                    active: active == Some(u32::from(index) * 4 + u32::from(slot)),
                    // У катушки две метки, `tray_uuid` у них общий.
                    uuid: ["tray_uuid", "tag_uid"]
                        .into_iter()
                        .filter_map(|key| tray.get(key)?.as_str())
                        .find(|id| {
                            id.len() <= 64
                                && id.bytes().all(|byte| byte.is_ascii_hexdigit())
                                && id.bytes().any(|byte| byte != b'0')
                        })
                        .map(str::to_owned),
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
    (!units.is_empty() || !empty_slots.is_empty()).then_some(AmsState { units, empty_slots })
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
    // Полностью прозрачный `00000000` — пустой слот; непрозрачный чёрный
    // (`000000FF`) — настоящий цвет.
    if raw == "00000000" {
        return None;
    }
    let rgb = &raw[..6];
    Some(format!("#{}", rgb.to_ascii_uppercase()))
}

/// Отправляет типизированную команду в топик принтера и ждёт подтверждения.
pub(crate) async fn command(
    row: &Registration,
    secret: String,
    command: &PrinterCommand,
) -> Result<(), PrinterError> {
    let payload = payload(command)?;
    publish(row, secret, MQTT_PORT, payload, None).await
}

/// Отправляет команду через живой канал телеметрии.
pub(crate) async fn command_via(link: &Link, command: &PrinterCommand) -> Result<(), PrinterError> {
    link.send(&payload(command)?).await
}

/// Публикует сообщение в топик запросов принтера и ждёт подтверждения.
///
/// `then` уходит следом без подтверждения, но только после записи в сокет:
/// прошивка может оборвать связь раньше, чем ответит на аварийный кадр.
async fn publish(
    row: &Registration,
    secret: String,
    port: u16,
    payload: Value,
    mut then: Option<Value>,
) -> Result<(), PrinterError> {
    let (options, _, request_topic) = options(row, secret, port)?;
    let (client, mut events) = AsyncClient::new(options, 8);
    let deadline = tokio::time::Instant::now() + COMMAND_TIMEOUT;
    let mut last_queued = false;
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => return Err(PrinterError::Timeout),
            event = events.poll() => {
                match event.map_err(mqtt_error)? {
                    Event::Incoming(Incoming::ConnAck(_)) => {
                        client
                            .try_publish(&request_topic, QoS::AtLeastOnce, false, payload.to_string())
                            .map_err(|_| PrinterError::Network)?;
                    }
                    Event::Incoming(Incoming::PubAck(_)) => {
                        let Some(last) = then.take() else { return Ok(()) };
                        client
                            .try_publish(&request_topic, QoS::AtMostOnce, false, last.to_string())
                            .map_err(|_| PrinterError::Network)?;
                        last_queued = true;
                    }
                    Event::Outgoing(Outgoing::Publish(_)) if last_queued => return Ok(()),
                    _ => {}
                }
            }
        }
    }
}

/// Аварийная остановка: стоп задания, нагрев в 0 и M112.
///
/// Не проходит через общий мьютекс команд и не выключает вентиляторы:
/// при аварии важнее не ждать очереди и не менять охлаждение вслепую.
/// M112 на Bambu — best-effort, физический выключатель надёжнее.
///
/// Ошибка чтения секрета приходит внутрь: живой канал уже авторизован, и
/// недоступное хранилище не должно помешать быстрой отправке.
pub(crate) async fn emergency_stop(
    row: &Registration,
    secret: Result<String, PrinterError>,
    link: Option<&Link>,
) -> Result<(), PrinterError> {
    emergency_stop_at(row, secret, link, MQTT_PORT).await
}

async fn emergency_stop_at(
    row: &Registration,
    secret: Result<String, PrinterError>,
    link: Option<&Link>,
    port: u16,
) -> Result<(), PrinterError> {
    let stop = json!({"print": {"sequence_id": "0", "command": "stop"}});
    let halt = json!({"print": {
        "sequence_id": "0",
        "command": "gcode_line",
        "param": "M104 S0\nM140 S0\nM112\n"
    }});
    // Живой канал — самый быстрый путь, но он лишь ставит кадры в очередь:
    // при незамеченном обрыве связи они не уйдут. Успехом считается только
    // подтверждение по отдельному соединению.
    if let Some(link) = link {
        let _ = tokio::time::timeout(EMERGENCY_FAST_PATH, async {
            link.send(&stop).await?;
            link.send(&halt).await
        })
        .await;
    }
    publish(row, secret?, port, stop, Some(halt)).await
}

/// Запрашивает LAN-код доступа по MQTT (работает и через облако).
pub(crate) async fn access_code(
    row: &Registration,
    secret: String,
) -> Result<String, PrinterError> {
    let (options, report_topic, request_topic) = options(row, secret, 8883)?;
    let (client, mut events) = AsyncClient::new(options, 8);
    let deadline = tokio::time::Instant::now() + COMMAND_TIMEOUT;
    let mut requested = false;
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(deadline) => return Err(PrinterError::Timeout),
            event = events.poll() => {
                match event.map_err(mqtt_error)? {
                    Event::Incoming(Incoming::ConnAck(_)) => {
                        client
                            .try_subscribe(&report_topic, QoS::AtMostOnce)
                            .map_err(|_| PrinterError::Network)?;
                    }
                    Event::Incoming(Incoming::SubAck(ack)) => {
                        if ack.return_codes.contains(&rumqttc::SubscribeReasonCode::Failure) {
                            return Err(PrinterError::Authentication);
                        }
                        client
                            .try_publish(
                                &request_topic,
                                QoS::AtMostOnce,
                                false,
                                json!({"system": {"sequence_id": "1", "command": "get_access_code"}})
                                    .to_string(),
                            )
                            .map_err(|_| PrinterError::Network)?;
                        requested = true;
                    }
                    Event::Incoming(Incoming::Publish(packet)) if requested && packet.topic == report_topic => {
                        let Ok(value) = serde_json::from_slice::<Value>(&packet.payload) else { continue };
                        if let Some(code) = value
                            .get("system")
                            .filter(|system| system.get("command").and_then(Value::as_str) == Some("get_access_code"))
                            .and_then(|system| system.get("access_code"))
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|code| !code.is_empty() && code.len() <= 32)
                        {
                            return Ok(code.to_owned());
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Готовит MQTT-полезную нагрузку для команды.
fn payload(command: &PrinterCommand) -> Result<Value, PrinterError> {
    command.validate().map_err(|_| PrinterError::Invalid)?;
    // Прошивка исполняет gcode_line построчно и ждёт перевода строки в конце:
    // без него последняя строка (например, G90 после перемещения) может не
    // выполниться и оставить принтер в относительных координатах.
    let gcode = |param: String| {
        json!({"print": {"sequence_id": "0", "command": "gcode_line", "param": format!("{param}
")}})
    };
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
        PrinterCommand::HomeAxes { axes } => gcode(pp_domain::printers::home_axes_gcode(axes)),
        // Прошивка Bambu понимает M18 (как и M84) для отключения моторов.
        PrinterCommand::MotorsOff => gcode("M18".to_owned()),
        PrinterCommand::Jog { axis, distance_mm } => {
            let axis = axis.letter();
            gcode(format!("G91\nG1 {axis}{distance_mm} F1200\nG90"))
        }
        PrinterCommand::SetFan { percent } => gcode(format!("M106 P1 S{}", percent * 255 / 100)),
        PrinterCommand::SetFanSpeed { fan, percent } => {
            let index = fan_index(fan)?;
            gcode(format!("M106 P{index} S{}", percent * 255 / 100))
        }
        PrinterCommand::SetLight { node, on, .. } => json!({"system": {
            "sequence_id": "0",
            "command": "ledctrl",
            "led_node": node,
            "led_mode": if *on { "on" } else { "off" },
            "led_on_time": 0,
            "led_off_time": 0,
            "loop_times": 0,
            "interval_time": 0
        }}),
        // Аварийная остановка идёт отдельным путём, без общего мьютекса.
        PrinterCommand::EmergencyStop | PrinterCommand::SetOutput { .. } => {
            return Err(PrinterError::Unsupported);
        }
        // Пользовательские макросы есть только у Klipper.
        PrinterCommand::RunMacro { .. } => return Err(PrinterError::Unsupported),
        // Глобальный номер лотка: юнит × 4 + слот; 255 — выгрузить в AMS.
        PrinterCommand::AmsLoad {
            unit,
            slot,
            celsius,
        } => ams_change(
            u16::from(*unit) * 4 + u16::from(*slot),
            celsius.unwrap_or(AMS_CHANGE_CELSIUS),
        ),
        PrinterCommand::AmsUnload => ams_change(AMS_UNLOAD_TARGET, AMS_CHANGE_CELSIUS),
    })
}

/// Цель `ams_change_filament`, означающая выгрузку материала обратно в AMS.
const AMS_UNLOAD_TARGET: u16 = 255;

/// Температура сопла для смены, если интерфейс не передал свою (PLA/PETG).
/// Для ABS/PA/PC интерфейс передаёт температуру материала лотка.
const AMS_CHANGE_CELSIUS: u16 = 240;

fn ams_change(target: u16, celsius: u16) -> Value {
    json!({"print": {
        "sequence_id": "0",
        "command": "ams_change_filament",
        "target": target,
        "curr_temp": celsius,
        "tar_temp": celsius
    }})
}

/// Номер вентилятора Bambu для M106 по семантическому id.
fn fan_index(fan: &str) -> Result<u8, PrinterError> {
    match fan {
        "part" => Ok(1),
        "auxiliary" => Ok(2),
        "chamber" => Ok(3),
        _ => Err(PrinterError::Unsupported),
    }
}

/// Забирает один JPEG-кадр с камеры локальной регистрации.
pub(crate) async fn frame(row: &Registration, secret: &str) -> Result<Vec<u8>, PrinterError> {
    let PrinterConnection::Local {
        address,
        protocol: PrinterProtocol::Bambu,
        ..
    } = &row.printer.connection
    else {
        return Err(PrinterError::Unsupported);
    };
    let pin = row.tls_pin.clone().ok_or(PrinterError::Tls)?;
    frame_with(*address, secret, &pin, CAMERA_PORT).await
}

#[cfg(test)]
async fn frame_at(row: &Registration, secret: &str, port: u16) -> Result<Vec<u8>, PrinterError> {
    let PrinterConnection::Local { address, .. } = &row.printer.connection else {
        return Err(PrinterError::Unsupported);
    };
    frame_with(
        *address,
        secret,
        row.tls_pin.as_deref().unwrap_or_default(),
        port,
    )
    .await
}

/// TLS, который признаёт только сертификат с закреплённым отпечатком.
pub(crate) fn pinned_connector(
    pin: &str,
) -> Result<rumqttc::tokio_rustls::TlsConnector, PrinterError> {
    let provider = rustls::crypto::ring::default_provider();
    let algorithms = provider.signature_verification_algorithms;
    let config = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|_| PrinterError::Tls)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(PinnedCertificate(
            Some(pin.to_owned()),
            algorithms,
        )))
        .with_no_client_auth();
    Ok(rumqttc::tokio_rustls::TlsConnector::from(Arc::new(config)))
}

/// Забирает кадр с адреса и закреплённым отпечатком сертификата.
pub(crate) async fn frame_with(
    address: std::net::IpAddr,
    secret: &str,
    pin: &str,
    port: u16,
) -> Result<Vec<u8>, PrinterError> {
    let connector = pinned_connector(pin)?;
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
    let camera_mode = camera_mode(row);
    PrinterCapabilities {
        camera: matches!(camera_mode, CameraMode::Local | CameraMode::CloudViaLan),
        camera_mode,
        limits: model_limits(row.printer.model.as_deref()),
        ams: telemetry.ams.is_some(),
        controls: true,
        jog: true,
        macros: Vec::new(),
    }
}

/// Откуда брать кадр: локальная сеть или облако с LAN-доступом.
pub(crate) fn camera_mode(row: &Registration) -> CameraMode {
    let rtsp = row.printer.model.as_deref().is_some_and(is_rtsp_model);
    match &row.printer.connection {
        PrinterConnection::Local { .. } => {
            if rtsp {
                CameraMode::Rtsp
            } else {
                CameraMode::Local
            }
        }
        PrinterConnection::Cloud { .. } => {
            if rtsp {
                CameraMode::Rtsp
            } else {
                CameraMode::CloudViaLan
            }
        }
    }
}

/// X1/X2/H2/P2 отдают видео по RTSP, а не JPEG-потоком порта 6000.
fn is_rtsp_model(model: &str) -> bool {
    let model = model.trim().to_ascii_uppercase();
    model.starts_with("X1")
        || model.starts_with("X2")
        || model.starts_with("H2")
        || model.starts_with("P2")
}

pub(crate) async fn fingerprint(
    address: std::net::IpAddr,
) -> Result<pp_domain::printers::PrinterCertificate, PrinterError> {
    let der = certificate_at(address, 8883).await?;
    Ok(pp_domain::printers::PrinterCertificate {
        fingerprint: format!("{:x}", Sha256::digest(&der)),
        serial: serial_from_certificate(&der),
    })
}

/// Серийный номер из CN сертификата: Bambu Lab выписывает сертификат MQTT на
/// серийный номер устройства. Значение, не похожее на серийный номер, отбрасывается.
fn serial_from_certificate(der: &[u8]) -> Option<String> {
    let (_, parsed) = x509_parser::parse_x509_certificate(der).ok()?;
    let common_name = parsed.subject().iter_common_name().next()?.as_str().ok()?;
    valid_serial(common_name)
}

fn valid_serial(value: &str) -> Option<String> {
    let value = value.trim().to_ascii_uppercase();
    (value.len() >= 8
        && value.len() <= 32
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric()))
    .then_some(value)
}

/// Порт, на который принтеры Bambu Lab шлют SSDP-объявления.
const SSDP_PORT: u16 = 2021;

/// Ищет принтеры Bambu Lab в локальной сети.
///
/// Принтеры периодически рассылают SSDP NOTIFY на порт 2021 и отвечают на
/// M-SEARCH. Сокет слушает порт с SO_REUSEADDR, чтобы не мешать запущенной
/// Bambu Studio, и собирает ответы в течение `window`; с `serial` поиск
/// заканчивается, как только нашёлся этот принтер.
pub(crate) async fn discover_lan(
    window: Duration,
    serial: Option<&str>,
) -> Result<Vec<pp_domain::printers::DiscoveredPrinter>, PrinterError> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .map_err(|_| PrinterError::Network)?;
    socket
        .set_reuse_address(true)
        .map_err(|_| PrinterError::Network)?;
    socket
        .set_broadcast(true)
        .map_err(|_| PrinterError::Network)?;
    socket
        .set_nonblocking(true)
        .map_err(|_| PrinterError::Network)?;
    let bind: std::net::SocketAddr = (std::net::Ipv4Addr::UNSPECIFIED, SSDP_PORT).into();
    socket
        .bind(&bind.into())
        .map_err(|_| PrinterError::Network)?;
    let socket =
        tokio::net::UdpSocket::from_std(socket.into()).map_err(|_| PrinterError::Network)?;

    let search = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1990\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: urn:bambulab-com:device:3dprinter:1\r\n\r\n";
    for target in [
        std::net::SocketAddr::from((std::net::Ipv4Addr::BROADCAST, SSDP_PORT)),
        std::net::SocketAddr::from((std::net::Ipv4Addr::new(239, 255, 255, 250), 1990)),
    ] {
        // Принтеры объявляют себя и без запроса, поэтому сбой отправки не критичен.
        let _ = socket.send_to(search.as_bytes(), target).await;
    }

    let mut found: Vec<pp_domain::printers::DiscoveredPrinter> = Vec::new();
    let deadline = tokio::time::Instant::now() + window;
    let mut buffer = [0_u8; 2048];
    while let Ok(Ok((length, from))) =
        tokio::time::timeout_at(deadline, socket.recv_from(&mut buffer)).await
    {
        let Ok(text) = std::str::from_utf8(&buffer[..length]) else {
            continue;
        };
        if let Some(printer) = parse_ssdp(text, from.ip()) {
            if !found.iter().any(|known| known.serial == printer.serial) {
                let wanted = serial.is_some_and(|serial| printer.serial == serial);
                found.push(printer);
                if wanted {
                    break;
                }
            }
        }
    }
    found.sort_by_key(|printer| printer.address);
    Ok(found)
}

/// Разбирает SSDP-сообщение Bambu Lab; чужие устройства пропускаются.
fn parse_ssdp(
    text: &str,
    from: std::net::IpAddr,
) -> Option<pp_domain::printers::DiscoveredPrinter> {
    let mut headers = std::collections::HashMap::new();
    for line in text.lines().skip(1) {
        if let Some((key, value)) = line.split_once(':') {
            headers.insert(key.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    let bambu = headers.keys().any(|key| key.ends_with(".bambu.com"))
        || headers
            .get("nt")
            .or(headers.get("st"))
            .is_some_and(|value| value.contains("bambulab"));
    if !bambu {
        return None;
    }
    let serial = valid_serial(headers.get("usn")?)?;
    let address = headers
        .get("location")
        .and_then(|value| value.parse().ok())
        .unwrap_or(from);
    let text_header = |key: &str| {
        headers
            .get(key)
            .map(|value| {
                value
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(64)
                    .collect::<String>()
            })
            .filter(|value| !value.is_empty())
    };
    Some(pp_domain::printers::DiscoveredPrinter {
        address,
        serial,
        model: text_header("devmodel.bambu.com"),
        name: text_header("devname.bambu.com"),
    })
}

/// Отпечаток TLS-сертификата камеры (порт 6000) для подтверждения пользователем.
pub(crate) async fn camera_fingerprint(address: std::net::IpAddr) -> Result<String, PrinterError> {
    fingerprint_at(address, CAMERA_PORT).await
}

async fn fingerprint_at(address: std::net::IpAddr, port: u16) -> Result<String, PrinterError> {
    let der = certificate_at(address, port).await?;
    Ok(format!("{:x}", Sha256::digest(&der)))
}

/// DER первого сертификата, который предъявил принтер.
async fn certificate_at(address: std::net::IpAddr, port: u16) -> Result<Vec<u8>, PrinterError> {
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
    let socket = tokio::net::TcpStream::connect((address, port))
        .await
        .map_err(|_| PrinterError::Network)?;
    let stream = connector
        .connect(ServerName::IpAddress(address.into()), socket)
        .await
        .map_err(|error| {
            tracing::warn!(%error, "printer TLS handshake failed");
            PrinterError::Tls
        })?;
    let cert = stream
        .get_ref()
        .1
        .peer_certificates()
        .and_then(|chain| chain.first())
        .ok_or(PrinterError::Tls)?;
    Ok(cert.as_ref().to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pp_domain::printers::Printer;
    use serde_json::json;
    use tokio::time::timeout;

    #[test]
    fn task_details_survive_until_the_print_ends() {
        let mut telemetry = Telemetry::default();
        merge(
            &mut telemetry,
            &json!({"command": "project_file", "subtask_name": "Кубик", "ams_mapping": [2, -1, 16, 255]}),
        );
        merge(
            &mut telemetry,
            &json!({"gcode_state": "RUNNING", "task_id": "0", "gcode_file": "/data/Metadata/plate_2.gcode",
                    "gcode_start_time": "1790000000", "mapping": [258, 65535, 65024]}),
        );
        let task = &telemetry.task;
        assert_eq!(task.name.as_deref(), Some("Кубик"));
        assert_eq!((task.id.as_deref(), task.plate()), (None, Some(2)));
        assert!(task.started_at.is_some());
        assert_eq!(
            task.start_mapping,
            Some(vec![Some((0, 2)), None, Some((128, 0)), None])
        );
        assert_eq!(task.mapping, Some(vec![Some((1, 2)), None, None]));

        // Отмена приходит отдельным отчётом и должна дожить до FAILED.
        merge(&mut telemetry, &json!({"print_error": 50_348_044}));
        merge(&mut telemetry, &json!({"print_error": 0}));
        merge(&mut telemetry, &json!({"gcode_state": "FAILED"}));
        assert!(telemetry.task.cancelled && telemetry.task.start_mapping.is_none());
        merge(&mut telemetry, &json!({"gcode_state": "PREPARE"}));
        assert!(!telemetry.task.cancelled);
    }

    #[test]
    fn serial_is_read_from_certificate_common_name() {
        let key = rcgen::KeyPair::generate().expect("key");
        let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).expect("params");
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "01p00a123456789");
        let cert = params.self_signed(&key).expect("certificate");
        assert_eq!(
            serial_from_certificate(cert.der()),
            Some("01P00A123456789".to_owned())
        );

        let mut other = rcgen::CertificateParams::new(Vec::<String>::new()).expect("params");
        other
            .distinguished_name
            .push(rcgen::DnType::CommonName, "BBL CA / not a serial");
        let other = other.self_signed(&key).expect("certificate");
        assert_eq!(serial_from_certificate(other.der()), None);
    }

    #[test]
    fn ssdp_notify_from_bambu_printer_is_parsed() {
        let text = "NOTIFY * HTTP/1.1\r\nHOST: 239.255.255.250:1990\r\nServer: Buildroot/2018.02-rc3 UPnP/1.0 ssdpd/1.8\r\nLocation: 192.168.0.206\r\nNT: urn:bambulab-com:device:3dprinter:1\r\nUSN: 01P00A123456789\r\nCache-Control: max-age=1800\r\nDevModel.bambu.com: C11\r\nDevName.bambu.com: bambu\r\nDevSignal.bambu.com: -40\r\n\r\n";
        let from: std::net::IpAddr = "192.168.0.10".parse().unwrap();
        let printer = parse_ssdp(text, from).expect("bambu printer");
        assert_eq!(printer.address.to_string(), "192.168.0.206");
        assert_eq!(printer.serial, "01P00A123456789");
        assert_eq!(printer.model.as_deref(), Some("C11"));
        assert_eq!(printer.name.as_deref(), Some("bambu"));
    }

    #[test]
    fn foreign_ssdp_devices_are_ignored() {
        let text = "NOTIFY * HTTP/1.1\r\nNT: upnp:rootdevice\r\nUSN: uuid:1234\r\nLocation: http://192.168.0.1/desc.xml\r\n\r\n";
        assert!(parse_ssdp(text, "192.168.0.1".parse().unwrap()).is_none());
    }

    /// Самоподписанный P-256 сертификат и подпись `message` его ключом.
    fn signed(message: &[u8]) -> (CertificateDer<'static>, Vec<u8>) {
        use ring::{rand::SystemRandom, signature};
        let pair = rcgen::generate_simple_self_signed(vec!["printer".into()]).expect("certificate");
        let rng = SystemRandom::new();
        let key = signature::EcdsaKeyPair::from_pkcs8(
            &signature::ECDSA_P256_SHA256_ASN1_SIGNING,
            &pair.key_pair.serialize_der(),
            &rng,
        )
        .expect("key");
        let sig = key.sign(&rng, message).expect("sign").as_ref().to_vec();
        (pair.cert.der().clone(), sig)
    }

    fn dss(signature: Vec<u8>) -> DigitallySignedStruct {
        use rustls::internal::msgs::codec::{Codec, Reader};
        let mut bytes = SignatureScheme::ECDSA_NISTP256_SHA256.to_array().to_vec();
        bytes.extend_from_slice(&u16::try_from(signature.len()).expect("len").to_be_bytes());
        bytes.extend_from_slice(&signature);
        DigitallySignedStruct::read(&mut Reader::init(&bytes)).expect("dss")
    }

    #[test]
    fn handshake_signature_must_come_from_the_certificate_key() {
        let message = b"tls handshake transcript";
        let (cert, signature) = signed(message);
        assert!(verify_signature(message, &cert, &dss(signature.clone())).is_ok());

        let (other_cert, _) = signed(message);
        assert!(verify_signature(message, &other_cert, &dss(signature.clone())).is_err());

        let mut corrupted = signature;
        let last = corrupted.len() - 1;
        corrupted[last] ^= 0x01;
        assert!(verify_signature(message, &cert, &dss(corrupted)).is_err());
        assert!(verify_signature(b"other transcript", &cert, &dss(signed(message).1)).is_err());
    }

    #[test]
    fn partial_fan_and_light_reports_keep_other_entries() {
        let mut telemetry = Telemetry::default();
        merge(
            &mut telemetry,
            &json!({"cooling_fan_speed": "15", "big_fan1_speed": "0", "big_fan2_speed": "0",
                    "heatbreak_fan_speed": "15",
                    "lights_report": [{"node": "chamber_light", "mode": "on"}, {"node": "work_light", "mode": "off"}]}),
        );
        assert_eq!(telemetry.fans.len(), 4);
        merge(&mut telemetry, &json!({"cooling_fan_speed": "6"}));
        assert_eq!(telemetry.fans.len(), 4, "partial report must not drop fans");
        let part = telemetry
            .fans
            .iter()
            .find(|fan| fan.id == "part")
            .expect("part");
        assert_eq!(part.percent, Some(40));
        merge(
            &mut telemetry,
            &json!({"lights_report": [{"node": "chamber_light", "mode": "off"}]}),
        );
        assert_eq!(
            telemetry.lights.len(),
            2,
            "partial report must not drop lights"
        );
        assert_eq!(telemetry.lights[0].mode, "off");
        merge(
            &mut telemetry,
            &json!({"aux_part_fan": false, "cooling_fan_speed": "6"}),
        );
        assert!(telemetry.fans.iter().all(|fan| fan.id != "auxiliary"));
    }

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
    fn ams_rfid_and_empty_slots_are_read() {
        let zero = "0".repeat(32);
        let report = json!({"ams": {
            "tray_exist_bits": "5",
            "ams": [{"id": "0", "tray": [
                {"id": "0", "tray_type": "PLA", "tray_uuid": "AB12", "tag_uid": "FF01"},
                {"id": "1", "tray_type": "PLA", "tray_uuid": "CD34"},
                {"id": "2", "tray_type": "PETG", "tray_uuid": zero}
            ]}]
        }});
        let ams = ams_state(&report).expect("ams");
        let uuids: Vec<_> = ams.units[0]
            .trays
            .iter()
            .map(|t| t.uuid.as_deref())
            .collect();
        assert_eq!(uuids, [Some("AB12"), None]);
        assert_eq!(ams.empty_slots, [(0, 1)]);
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
    fn black_filament_keeps_its_color() {
        assert_eq!(tray_color(Some("000000FF")).as_deref(), Some("#000000"));
        assert_eq!(tray_color(Some("00000000")), None);
    }

    fn local_row(port_owner: std::net::SocketAddr, pin: String) -> Registration {
        Registration {
            printer: Printer {
                id: "printer".into(),
                name: "Printer".into(),
                serial: "TEST".into(),
                model: None,
                connection: PrinterConnection::Local {
                    address: port_owner.ip(),
                    protocol: PrinterProtocol::Bambu,
                    port: None,
                },
            },
            secret_ref: None,
            tls_pin: Some(pin),
        }
    }

    #[tokio::test]
    async fn queued_emergency_stop_is_not_reported_as_delivered() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let endpoint = listener.local_addr().expect("address");
        drop(listener);
        // Очередь живая, но её никто не отправляет — как при обрыве Wi-Fi.
        let (client, _events) =
            AsyncClient::new(MqttOptions::new("test", "127.0.0.1", endpoint.port()), 8);
        let link = Link {
            client,
            request_topic: "device/TEST/request".into(),
        };
        let result = emergency_stop_at(
            &local_row(endpoint, "a".repeat(64)),
            Ok("testcode".into()),
            Some(&link),
            endpoint.port(),
        )
        .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn emergency_stop_delivers_stop_and_halt() {
        use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};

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
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let endpoint = listener.local_addr().expect("address");
        let broker = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.expect("client");
            let mut stream = acceptor.accept(socket).await.expect("TLS");
            assert_eq!(read_packet(&mut stream).await.0, 0x10);
            stream.write_all(&[0x20, 2, 0, 0]).await.expect("connack");
            let (kind, stop) = read_packet(&mut stream).await;
            assert_eq!(kind, 0x32, "stop asks for an acknowledgement");
            assert!(stop.windows(6).any(|bytes| bytes == b"\"stop\""));
            let id = 2 + "device/TEST/request".len();
            stream
                .write_all(&[0x40, 2, stop[id], stop[id + 1]])
                .await
                .expect("puback");
            let (_, halt) = read_packet(&mut stream).await;
            assert!(halt.windows(4).any(|bytes| bytes == b"M112"));
        });
        emergency_stop_at(
            &local_row(endpoint, pin),
            Ok("testcode".into()),
            None,
            endpoint.port(),
        )
        .await
        .expect("delivered");
        timeout(Duration::from_secs(5), broker)
            .await
            .expect("broker finishes")
            .expect("broker");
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

        let home_z = payload(&PrinterCommand::HomeAxes {
            axes: vec![pp_domain::printers::Axis::Z],
        })
        .expect("home z");
        assert_eq!(home_z["print"]["param"], json!("G28 Z\n"));
        let motors = payload(&PrinterCommand::MotorsOff).expect("motors off");
        assert_eq!(motors["print"]["param"], json!("M18\n"));

        let nozzle = payload(&PrinterCommand::SetTemperature {
            heater: Heater::Nozzle,
            celsius: 210,
        })
        .expect("temperature");
        assert_eq!(nozzle["print"]["param"], json!("M104 S210\n"));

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
        let local = capabilities(&row, &telemetry);
        assert!(local.camera);
        assert_eq!(local.camera_mode, CameraMode::Local);
        assert_eq!(local.limits.nozzle_max, 300);
        assert_eq!(local.limits.bed_max, 100);

        row.printer.connection = PrinterConnection::Cloud {
            account_id: "global:user".into(),
        };
        let cloud = capabilities(&row, &telemetry);
        assert!(cloud.camera, "облачный P1S идёт через LAN-камеру");
        assert_eq!(cloud.camera_mode, CameraMode::CloudViaLan);

        row.printer.model = Some("X1C".into());
        let rtsp = capabilities(&row, &telemetry);
        assert!(!rtsp.camera);
        assert_eq!(rtsp.camera_mode, CameraMode::Rtsp);
        assert_eq!(rtsp.limits.bed_max, 120);
    }

    #[test]
    fn model_limits_follow_documented_specs() {
        assert_eq!(
            model_limits(Some("A1 mini")),
            TemperatureLimits {
                nozzle_max: 300,
                bed_max: 80
            }
        );
        assert_eq!(model_limits(Some("H2D")).nozzle_max, 350);
        assert_eq!(model_limits(None).bed_max, 100);
        assert_eq!(model_limits(Some("Unknown")).nozzle_max, 300);
    }

    #[test]
    fn fans_lights_and_sensors_come_from_report() {
        let mut telemetry = Telemetry::default();
        let report = json!({
            "gcode_state": "RUNNING",
            "mc_percent": 42,
            "mc_remaining_time": 30,
            "stg_cur": 0,
            "cooling_fan_speed": "15",
            "big_fan1_speed": "7",
            "big_fan2_speed": "0",
            "heatbreak_fan_speed": "15",
            "aux_part_fan": true,
            "lights_report": [{"node": "chamber_light", "mode": "on"}],
            "nozzle_temper": 210,
            "nozzle_target_temper": 210,
            "bed_temper": 60,
            "bed_target_temper": 60,
            "chamber_temper": 5,
            "net": {"info": [{"ip": 16885952u32}]}
        });
        assert!(merge_with_model(&mut telemetry, &report, Some("P1S")));
        assert_eq!(telemetry.part_fan_level, Some(100));
        assert_eq!(
            telemetry
                .fans
                .iter()
                .map(|fan| (fan.id.as_str(), fan.percent))
                .collect::<Vec<_>>(),
            vec![
                ("part", Some(100)),
                ("auxiliary", Some(47)),
                ("chamber", Some(0)),
                ("heatbreak", Some(100))
            ]
        );
        assert!(!telemetry.fans[3].controllable, "heatbreak is read-only");
        assert_eq!(telemetry.lights[0].node, "chamber_light");
        assert_eq!(telemetry.lights[0].mode, "on");
        assert_eq!(telemetry.chamber_celsius, None, "P1S has no real sensor");
        assert_eq!(
            telemetry
                .sensors
                .iter()
                .map(|sensor| sensor.id.as_str())
                .collect::<Vec<_>>(),
            vec!["nozzle", "bed"]
        );
        assert_eq!(
            telemetry.local_ip.map(|ip| ip.to_string()).as_deref(),
            Some("192.168.1.1")
        );
    }

    #[test]
    fn real_chamber_sensor_is_shown_for_x1() {
        let mut telemetry = Telemetry::default();
        let report = json!({
            "chamber_temper": 35,
            "nozzle_temper": 200,
            "bed_temper": 60,
            "ams": {"ams": [{"id": "0", "temp": "26.5", "tray": [
                {"id": "0", "tray_type": "PLA", "tray_color": "FFFFFFFF"}
            ]}]}
        });
        assert!(merge_with_model(&mut telemetry, &report, Some("X1C")));
        assert_eq!(telemetry.chamber_celsius, Some(35.0));
        let ids: Vec<_> = telemetry
            .sensors
            .iter()
            .map(|sensor| sensor.id.as_str())
            .collect();
        assert!(ids.contains(&"chamber"));
        assert!(ids.contains(&"ams.0"));
        assert_eq!(telemetry.sensors.len(), 4);
    }

    #[test]
    fn terminal_states_clear_remaining_and_stage() {
        let mut telemetry = Telemetry::default();
        assert!(merge_with_model(
            &mut telemetry,
            &json!({"gcode_state":"RUNNING","mc_percent":42,"mc_remaining_time":30,"stg_cur":3}),
            Some("P1S")
        ));
        assert_eq!(telemetry.remaining_minutes, Some(30));
        assert_eq!(telemetry.stage, Some(3));

        assert!(merge_with_model(
            &mut telemetry,
            &json!({"gcode_state":"FINISH","mc_percent":100,"mc_remaining_time":0}),
            Some("P1S")
        ));
        assert_eq!(telemetry.progress_percent, Some(100));
        assert_eq!(telemetry.remaining_minutes, None);
        assert_eq!(telemetry.stage, None);

        assert!(merge_with_model(
            &mut telemetry,
            &json!({"gcode_state":"FAILED"}),
            Some("P1S")
        ));
        assert_eq!(telemetry.progress_percent, None);
        assert_eq!(telemetry.remaining_minutes, None);
    }

    #[test]
    fn wifi_signal_is_parsed_from_string_and_number() {
        let mut telemetry = Telemetry::default();
        assert!(merge_with_model(
            &mut telemetry,
            &json!({"wifi_signal": "-55dBm"}),
            Some("P1S")
        ));
        assert_eq!(telemetry.wifi_signal_dbm, Some(-55));
        assert!(merge_with_model(
            &mut telemetry,
            &json!({"wifi_signal": -61}),
            Some("P1S")
        ));
        assert_eq!(telemetry.wifi_signal_dbm, Some(-61));
        let _ = merge_with_model(
            &mut telemetry,
            &json!({"wifi_signal": "unknown"}),
            Some("P1S"),
        );
        assert_eq!(
            telemetry.wifi_signal_dbm,
            Some(-61),
            "неизвестное не затирает"
        );
    }

    #[test]
    fn fan_and_light_payloads_are_typed() {
        let fan = payload(&PrinterCommand::SetFanSpeed {
            fan: "part".into(),
            percent: 50,
        })
        .expect("fan");
        assert_eq!(fan["print"]["param"], json!("M106 P1 S127\n"));
        assert!(matches!(
            payload(&PrinterCommand::SetFanSpeed {
                fan: "unknown".into(),
                percent: 50
            }),
            Err(PrinterError::Unsupported)
        ));
        let light = payload(&PrinterCommand::SetLight {
            node: "chamber_light".into(),
            on: true,
            percent: None,
        })
        .expect("light");
        assert_eq!(light["system"]["command"], json!("ledctrl"));
        assert_eq!(light["system"]["led_mode"], json!("on"));
        assert!(matches!(
            payload(&PrinterCommand::EmergencyStop),
            Err(PrinterError::Unsupported)
        ));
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
