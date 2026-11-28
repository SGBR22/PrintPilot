use std::{sync::Arc, time::Duration};

use pp_domain::printers::{PrinterConnection, Telemetry};
use pp_store::printers::Registration;
use rumqttc::{AsyncClient, Event, Incoming, MqttOptions, QoS, Transport};
use rustls::{
    ClientConfig, DigitallySignedStruct, Error, RootCertStore, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{WebPkiSupportedAlgorithms, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::printers::PrinterError;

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
    let provider = rustls::crypto::ring::default_provider();
    let algorithms = provider.signature_verification_algorithms;
    let tls = ClientConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .map_err(|_| PrinterError::Tls)?;
    let (host, username, tls) = match &row.printer.connection {
        PrinterConnection::Local { address } => {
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

    let (client, mut events) = AsyncClient::new(options, 8);
    let report_topic = format!("device/{}/report", row.printer.serial);
    let request_topic = format!("device/{}/request", row.printer.serial);
    let mut heartbeat = tokio::time::interval(Duration::from_secs(25));
    heartbeat.tick().await;
    let mut subscribed = false;
    loop {
        tokio::select! {
            _ = heartbeat.tick(), if subscribed => {
                request_report(&client, &request_topic)?;
            }
            event = events.poll() => {
                match event.map_err(|error| match error {
                    rumqttc::ConnectionError::ConnectionRefused(_) => PrinterError::Authentication,
                    rumqttc::ConnectionError::Tls(_) => PrinterError::Tls,
                    _ => PrinterError::Network,
                })? {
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
    seen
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
    use serde_json::json;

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
}
