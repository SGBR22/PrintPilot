//! Мост целиком: ненастоящая Bambu Studio ↔ мост ↔ ненастоящий принтер.

use std::io::Write as _;

use super::*;

const SERIAL: &str = "01P00A123456789";
const LOCAL: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// Файл задания с планом, временем и картинкой второй пластины.
fn project(filler: usize) -> Vec<u8> {
    let config = r##"<config><plate><metadata key="index" value="2"/>
        <metadata key="prediction" value="5400"/>
        <filament id="1" type="PLA" color="#FF0000" used_m="4" used_g="12.5"/></plate></config>"##;
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x02\0\0\0\x02\0".to_vec();
    png.extend_from_slice(b"rest");
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let filler: Vec<u8> = (0..filler).map(|at| (at * 31 % 251) as u8).collect();
    for (name, body) in [
        ("Metadata/slice_info.config", config.as_bytes()),
        ("Metadata/plate_2.png", &png),
        ("Metadata/plate_2.gcode", &filler),
    ] {
        writer.start_file(name, options).expect("entry");
        writer.write_all(body).expect("body");
    }
    writer.finish().expect("archive").into_inner()
}

/// Принтер: принимает файлы по FTPS и пакеты по MQTT.
struct Printer {
    mqtt: TcpListener,
    ftps: TcpListener,
    acceptor: TlsAcceptor,
    connector: TlsConnector,
}

async fn printer() -> Printer {
    let (_, identity) = issue(SERIAL).expect("printer identity");
    let pin = format!("{:x}", Sha256::digest(&identity.leaf));
    Printer {
        mqtt: TcpListener::bind((LOCAL, 0)).await.expect("mqtt"),
        ftps: TcpListener::bind((LOCAL, 0)).await.expect("ftps"),
        acceptor: identity.acceptor(rustls::ALL_VERSIONS).expect("tls"),
        connector: crate::printer_bambu::pinned_connector(&pin).expect("pin"),
    }
}

/// Адрес принтера, который тест может сменить.
fn fixed(target: Arc<Mutex<Target>>) -> Route {
    Box::new(move || {
        let target = target.lock().expect("target").clone();
        Box::pin(async move { Ok(target) })
    })
}

/// Мост на свободных портах и клиент, который верит только его сертификату.
async fn bridge(printer: &Printer, dir: &Path) -> (Arc<Relay>, [u16; 2], TlsConnector) {
    let target = Arc::new(Mutex::new((LOCAL, printer.connector.clone())));
    bridge_to(target, printer, dir).await
}

async fn bridge_to(
    target: Arc<Mutex<Target>>,
    printer: &Printer,
    dir: &Path,
) -> (Arc<Relay>, [u16; 2], TlsConnector) {
    let alias = alias(SERIAL);
    let (authority, identity) = issue(&alias).expect("identity");
    let mut roots = rustls::RootCertStore::empty();
    roots.add(authority.into()).expect("root");
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let client = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    let relay = Arc::new(Relay {
        printer_id: "p1".into(),
        route: fixed(target),
        mqtt_port: printer.mqtt.local_addr().expect("port").port(),
        ftps_port: printer.ftps.local_addr().expect("port").port(),
        acceptor: identity.acceptor(rustls::ALL_VERSIONS).expect("tls"),
        ftps_acceptor: identity.acceptor(&[&rustls::version::TLS12]).expect("tls"),
        serial: SERIAL.into(),
        alias,
        name: "PrintPilot · P1S".into(),
        model: "C12".into(),
        dir: dir.to_owned(),
        uploads: Uploads::default(),
        live: Arc::default(),
    });
    let mut ports = [0; 2];
    for (port, kind) in ports.iter_mut().zip([Kind::Mqtt, Kind::Ftps]) {
        let socket = TcpListener::bind((LOCAL, 0)).await.expect("bridge");
        *port = socket.local_addr().expect("port").port();
        tokio::spawn(serve(socket, kind, relay.clone(), CancellationToken::new()));
    }
    (relay, ports, TlsConnector::from(Arc::new(client)))
}

type Client = rumqttc::tokio_rustls::client::TlsStream<TcpStream>;

async fn dial(port: u16, connector: &TlsConnector, name: &str) -> Client {
    let socket = TcpStream::connect((LOCAL, port)).await.expect("connect");
    let name = ServerName::try_from(name.to_owned()).expect("name");
    connector.connect(name, socket).await.expect("trusted tls")
}

/// Сервер FTPS принтера; `verdict` — ответ после приёма файла.
async fn ftps_server(printer: &Printer, verdict: &str) -> Vec<u8> {
    let (socket, _) = printer.ftps.accept().await.expect("control");
    let stream = printer.acceptor.accept(socket).await.expect("tls");
    let (read, mut write) = tokio::io::split(stream);
    let mut lines = BufReader::new(read).lines();
    write.write_all(b"220 ready\r\n").await.expect("hello");
    let (mut data, mut received) = (None, Vec::new());
    while let Ok(Some(line)) = lines.next_line().await {
        let answer = match line.as_str() {
            "USER bblp" => "331 password".to_owned(),
            "PASS 12345678" => "230 ok".to_owned(),
            "PASV" => {
                let listener = TcpListener::bind((LOCAL, 0)).await.expect("data");
                let [high, low] = listener.local_addr().expect("port").port().to_be_bytes();
                data = Some(listener);
                format!("227 Entering Passive Mode (10,0,0,9,{high},{low}).")
            }
            "FEAT" => "211-Features\r\n UTF8\r\n211 End".to_owned(),
            "QUIT" => "221 bye".to_owned(),
            line if line.starts_with("STOR ") => {
                write.write_all(b"150 go\r\n").await.expect("150");
                let (socket, _) = data.take().expect("PASV").accept().await.expect("data");
                let mut stream = printer.acceptor.accept(socket).await.expect("data tls");
                stream.read_to_end(&mut received).await.expect("file");
                verdict.to_owned()
            }
            _ => "530 denied".to_owned(),
        };
        write
            .write_all(format!("{answer}\r\n").as_bytes())
            .await
            .expect("answer");
        if line == "QUIT" {
            break;
        }
    }
    received
}

/// Отправляет файл через мост так же, как curl; возвращает последний ответ.
async fn upload(port: u16, tls: &TlsConnector, passive: &str, name: &str, file: &[u8]) -> String {
    let stream = dial(port, tls, &alias(SERIAL)).await;
    let (read, mut write) = tokio::io::split(stream);
    let mut replies = BufReader::new(read);
    let mut ask = async |command: &str| {
        if !command.is_empty() {
            send(&mut write, format!("{command}\r\n").as_bytes())
                .await
                .expect("command");
        }
        let (_, answer) = reply(&mut replies).await.expect("reply");
        String::from_utf8(answer).expect("text")
    };
    assert!(ask("").await.starts_with("220"));
    assert!(ask("USER bblp").await.starts_with("331"));
    // Неверный код отвергает принтер, а не мост.
    assert!(ask("PASS 00000000").await.starts_with("530"));
    assert!(ask("PASS 12345678").await.starts_with("230"));
    assert!(ask("FEAT").await.ends_with("211 End\r\n"));
    assert!(ask("PORT 127,0,0,1,4,1").await.starts_with("502"));
    let answer = ask(passive).await;
    let data = if passive == "EPSV" {
        let port = answer.split('|').nth(3).expect("port");
        port.parse().expect("number")
    } else {
        assert!(answer.contains("(127,0,0,1,"), "{answer}");
        passive_port(&answer).expect("port")
    };
    let socket = TcpStream::connect((LOCAL, data)).await.expect("data");
    assert!(ask(&format!("STOR /{name}")).await.starts_with("150"));
    let host = ServerName::try_from("127.0.0.1").expect("name");
    let mut stream = tls.connect(host, socket).await.expect("data tls");
    stream.write_all(file).await.expect("file");
    stream.shutdown().await.expect("close");
    let verdict = ask("").await;
    assert!(ask("QUIT").await.starts_with("221"));
    verdict
}

fn message(topic: &str, qos: u8, payload: &Value) -> Vec<u8> {
    let mut body = (topic.len() as u16).to_be_bytes().to_vec();
    body.extend_from_slice(topic.as_bytes());
    if qos > 0 {
        body.extend_from_slice(&[0, 7]);
    }
    body.extend_from_slice(payload.to_string().as_bytes());
    let mut packet = vec![0x30 | qos << 1];
    let mut length = body.len();
    while length >= 128 {
        packet.push((length % 128) as u8 | 0x80);
        length /= 128;
    }
    packet.push(length as u8);
    packet.extend(body);
    packet
}

#[tokio::test]
async fn file_reaches_the_printer_untouched_and_feeds_the_history() {
    let dir = tempfile::tempdir().expect("dir");
    let printer = printer().await;
    let (relay, [mqtt, ftps], tls) = bridge(&printer, dir.path()).await;
    let file = project(3_000_000);
    let name = "Кубик 2.gcode.3mf";

    let (received, verdict) = tokio::join!(
        ftps_server(&printer, "226 done"),
        upload(ftps, &tls, "PASV", name, &file)
    );
    assert!(verdict.starts_with("226"));
    assert!(received == file, "the printer must get the same bytes");
    // Файл на принтере — ещё не печать.
    assert!(relay.uploads.find("p1", Some("Кубик 2")).is_none());

    let studio = async {
        let mut client = dial(mqtt, &tls, &alias(SERIAL)).await;
        let topic = format!("device/{}/request", alias(SERIAL));
        let connect = [0x10, 3, 1, 2, 3];
        client.write_all(&connect).await.expect("connect");
        let line = json!({"print": {"command": "gcode_line", "param": "M104 S300"}});
        client
            .write_all(&message(&topic, 1, &line))
            .await
            .expect("gcode");
        let mut ack = [0; 4];
        client.read_exact(&mut ack).await.expect("ack");
        assert_eq!(ack, [0x40, 2, 0, 7]);
        let start = json!({"print": {
            "command": "project_file", "param": "Metadata/plate_2.gcode", "subtask_name": "Кубик",
            "url": "ftp:///%D0%9A%D1%83%D0%B1%D0%B8%D0%BA%202.gcode.3mf", "sn": alias(SERIAL),
        }});
        client
            .write_all(&message(&topic, 0, &start))
            .await
            .expect("start");
        packet(&mut client).await.expect("report").expect("packet")
    };
    let machine = async {
        let (socket, _) = printer.mqtt.accept().await.expect("mqtt");
        let mut stream = printer.acceptor.accept(socket).await.expect("tls");
        let connect = packet(&mut stream).await.expect("read").expect("connect");
        assert_eq!(connect, [0x10, 3, 1, 2, 3]);
        // G-code до принтера не дошёл: следующий пакет — уже старт печати.
        let start = packet(&mut stream).await.expect("read").expect("start");
        let (_, _, payload) = publish(&start).expect("publish");
        let value: Value = serde_json::from_slice(payload).expect("json");
        assert_eq!(value["print"]["sn"], SERIAL);
        assert_eq!(value["print"]["command"], "project_file");
        let report =
            json!({"print": {"fun": "3EC18FFF9CFF", "sn": SERIAL, "pad": "x".repeat(20_000)}});
        let topic = format!("device/{SERIAL}/report");
        stream
            .write_all(&message(&topic, 0, &report))
            .await
            .expect("report");
        stream.flush().await.expect("flush");
        stream
    };
    let (report, _stream) = tokio::join!(studio, machine);
    let text = String::from_utf8_lossy(&report);
    assert!(text.contains(&alias(SERIAL)) && !text.contains(SERIAL));
    assert_eq!(lock(&relay.live).view.developer_mode, Some(true));

    relay.watch(&message("t", 0, &json!({"print": {"fun": "3EC1AFFF9CFF"}})));
    assert_eq!(lock(&relay.live).view.developer_mode, Some(false));

    // Принтер называет задание своим именем: файл находится по нему.
    assert!(relay.uploads.find("p2", Some("Кубик")).is_none());
    let found = relay.uploads.find("p1", Some("Кубик")).expect("upload");
    assert_eq!(found.plate(), Some(2));
    let stored = std::fs::File::open(&found.path).expect("copy");
    let details = crate::printer_files::details(stored, found.plate()).expect("details");
    assert_eq!((details.seconds, details.plan[0].grams), (Some(5400), 12.5));
    assert!(details.preview.is_some());
}

#[tokio::test]
async fn rejected_upload_leaves_no_copy() {
    let dir = tempfile::tempdir().expect("dir");
    let printer = printer().await;
    let (relay, [_, ftps], tls) = bridge(&printer, dir.path()).await;
    let file = project(10);
    let (_, verdict) = tokio::join!(
        ftps_server(&printer, "552 no space"),
        upload(ftps, &tls, "EPSV", "a.gcode.3mf", &file)
    );
    assert!(verdict.starts_with("552"));
    assert!(relay.uploads.lock().is_empty());
    assert_eq!(std::fs::read_dir(dir.path()).expect("dir").count(), 0);
}

#[tokio::test]
async fn studio_learns_what_printer_this_is() {
    let dir = tempfile::tempdir().expect("dir");
    let printer = printer().await;
    let (relay, ..) = bridge(&printer, dir.path()).await;
    let (mut studio, bridge) = tokio::io::duplex(4096);
    let request = br#"{"login":{"command":"detect","sequence_id":"20000"}}"#;
    let mut frame = vec![0xA5, 0xA5];
    frame.extend_from_slice(&(request.len() as u16 + 6).to_le_bytes());
    frame.extend_from_slice(request);
    frame.extend_from_slice(&[0xA7, 0xA7]);
    studio.write_all(&frame).await.expect("request");
    relay.bind(bridge).await.expect("answer");
    let mut answer = Vec::new();
    studio.read_to_end(&mut answer).await.expect("read");
    let length = usize::from(u16::from_le_bytes([answer[2], answer[3]]));
    assert_eq!(length, answer.len());
    let value: Value = serde_json::from_slice(&answer[4..length - 2]).expect("json");
    assert_eq!(value["login"]["id"], alias(SERIAL));
    assert_eq!(value["login"]["model"], "C12");
    assert!(
        relay
            .notify()
            .contains(&format!("USN: {}\r\n", alias(SERIAL)))
    );
}

#[test]
fn alias_keeps_length_and_model() {
    let alias = alias(SERIAL);
    assert_eq!((alias.len(), &alias[..5]), (SERIAL.len(), "01P00"));
    assert_ne!(alias, SERIAL);
    assert_eq!(model_code(Some("P1S"), SERIAL), "C12");
    assert_eq!(model_code(Some("Bambu Lab X1 Carbon"), SERIAL), "BL-P001");
    assert_eq!(model_code(Some("N2S"), SERIAL), "N2S");
    assert_eq!(model_code(None, "039XX"), "N2S");
}

#[test]
fn broken_names_and_packets_are_harmless() {
    assert_eq!(percent_decode("a%20b%zz%"), "a b%zz%");
    let mut text = b"xABCABCx".to_vec();
    replace(&mut text, b"ABC", b"DEF");
    assert_eq!(text, b"xDEFDEFx");
    replace(&mut text, b"DEF", b"LONGER");
    assert_eq!(text, b"xDEFDEFx");
    for packet in [&[0x30][..], &[0x32, 3, 0, 9, 1], &[0x32, 4, 0, 1, 65, 0]] {
        assert!(publish(packet).is_none(), "{packet:?}");
    }
}

#[tokio::test]
async fn next_connection_follows_the_printer_to_a_new_address() {
    let dir = tempfile::tempdir().expect("dir");
    let old = printer().await;
    let mut new = printer().await;
    let moved = IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2));
    let port = old.mqtt.local_addr().expect("port").port();
    new.mqtt = TcpListener::bind((moved, port)).await.expect("address");
    let target = Arc::new(Mutex::new((LOCAL, old.connector.clone())));
    let (_relay, [mqtt, _], tls) = bridge_to(target.clone(), &old, dir.path()).await;

    let hello = [0x10, 3, 1, 2, 3];
    let reach = async |printer: &Printer| {
        let studio = async {
            let mut client = dial(mqtt, &tls, &alias(SERIAL)).await;
            client.write_all(&hello).await.expect("send");
            client
        };
        let machine = async {
            let (socket, _) = printer.mqtt.accept().await.expect("accept");
            let mut stream = printer.acceptor.accept(socket).await.expect("tls");
            packet(&mut stream).await.expect("read").expect("packet")
        };
        let both = async { tokio::join!(studio, machine) };
        let (_client, received) = tokio::time::timeout(HANDSHAKE, both)
            .await
            .expect("bridge reaches the printer");
        assert_eq!(received, hello);
    };
    reach(&old).await;
    *target.lock().expect("target") = (moved, new.connector.clone());
    reach(&new).await;
}

/// Мост с одним принтером в базе; приём для него был включён в прошлый раз.
async fn service(dir: &Path) -> (BridgeService, sqlx::SqlitePool) {
    let pool = pp_store::connect(&dir.join("studio.sqlite3"))
        .await
        .expect("connect");
    pp_store::migrate(&pool).await.expect("migrate");
    // Klipper не требует хранилища ключей, а мосту он недоступен.
    let registration = json!({
        "id": "p1", "name": "P", "serial": "S1", "model": null,
        "connection": {"type": "local", "address": "127.0.0.1", "protocol": "klipper", "port": 1}
    });
    sqlx::query("INSERT INTO printers (id, serial, registration) VALUES ('p1', 'S1', ?1)")
        .bind(registration.to_string())
        .execute(&pool)
        .await
        .expect("printer");
    pp_store::meta::put(&pool, META_PRINTER, "p1")
        .await
        .expect("meta");
    let stop = CancellationToken::new();
    let printers = PrinterService::start(pool.clone(), "test".into(), stop.clone())
        .await
        .expect("printers");
    let history = crate::HistoryService::new(pool.clone());
    let bridge = BridgeService::new(printers, pool.clone(), &history, dir.join("bridge"), stop);
    (bridge, pool)
}

async fn chosen(pool: &sqlx::SqlitePool) -> Option<String> {
    pp_store::meta::get(pool, META_PRINTER).await.expect("meta")
}

/// Запускает мост, как при старте программы, и ждёт первой попытки.
async fn started(bridge: &BridgeService) -> tokio::task::JoinHandle<()> {
    let task = tokio::spawn({
        let bridge = bridge.clone();
        async move { bridge.resume().await }
    });
    tokio::time::sleep(Duration::from_millis(800)).await;
    task
}

#[tokio::test]
async fn removed_printer_turns_the_bridge_off_and_frees_the_port() {
    let dir = tempfile::tempdir().expect("dir");
    let (bridge, pool) = service(dir.path()).await;
    let (relay, ..) = self::bridge(&printer().await, dir.path()).await;
    let socket = TcpListener::bind((LOCAL, 0)).await.expect("port");
    let port = socket.local_addr().expect("address");
    let stop = CancellationToken::new();
    tokio::spawn(serve(socket, Kind::Mqtt, relay, stop.clone()));
    bridge.live().stop = Some(stop);

    bridge.forget("other").await;
    assert_eq!(chosen(&pool).await.as_deref(), Some("p1"));
    bridge.forget("p1").await;
    assert_eq!(chosen(&pool).await.as_deref(), Some(""));
    TcpListener::bind(port).await.expect("port is free");
}

#[tokio::test]
async fn bridge_does_not_start_for_a_printer_missing_from_the_database() {
    let dir = tempfile::tempdir().expect("dir");
    let (bridge, pool) = service(dir.path()).await;
    sqlx::query("DELETE FROM printers")
        .execute(&pool)
        .await
        .expect("delete");
    let task = started(&bridge).await;
    assert_eq!(chosen(&pool).await.as_deref(), Some(""));
    assert_eq!(bridge.view().await.printer_id, None);
    bridge.stop.cancel();
    task.await.expect("stopped");
}

#[tokio::test]
async fn unavailable_printer_keeps_the_bridge_on() {
    let dir = tempfile::tempdir().expect("dir");
    let (bridge, pool) = service(dir.path()).await;
    let task = started(&bridge).await;
    let view = bridge.view().await;
    assert_eq!(view.printer_id.as_deref(), Some("p1"));
    assert_eq!(view.error, Some("printer_unavailable"));
    assert_eq!(chosen(&pool).await.as_deref(), Some("p1"));
    bridge.stop.cancel();
    task.await.expect("stopped");
}
