//! План слайсера из файла задания на карте принтера Bambu (FTPS, порт 990).
//!
//! Только чтение. Соединяемся лишь с адресом зарегистрированного принтера и
//! лишь с закреплённым сертификатом; адрес из ответа `PASV` не используется.

use std::io::{Cursor, Read, Seek};
use std::net::IpAddr;
use std::time::Duration;

use pp_domain::history::{PlanFilament, SliceDetails};
use rumqttc::tokio_rustls::TlsConnector;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use crate::printers::PrinterError;

/// Порт FTPS на принтерах Bambu.
pub(crate) const FTPS_PORT: u16 = 990;
/// Файл задания бывает большим, но не бесконечным.
const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;
/// Предел распакованного `slice_info.config`: файл пришёл извне.
const MAX_CONFIG_BYTES: u64 = 4 * 1024 * 1024;
/// Предел картинки модели.
pub(crate) const MAX_PREVIEW_BYTES: usize = 4 * 1024 * 1024;
/// Предел на все ответы сервера за сеанс.
const MAX_REPLY_BYTES: u64 = 64 * 1024;
/// Время на всё: карта принтера читается медленно.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Где искать файл задания: прошивка кладёт его в кэш или в корень карты.
fn candidates(name: Option<&str>, file: Option<&str>) -> Vec<String> {
    let mut names = Vec::new();
    // `/data/Metadata/plate_1.gcode` — файл внутри 3mf, а не имя на карте.
    let base = file.and_then(|file| file.rsplit('/').next());
    if let Some(base) = base.filter(|base| base.ends_with(".3mf")) {
        names.push(base.to_owned());
    }
    if let Some(name) = name {
        // Запрещённые в именах символы прошивка пишет их шестнадцатеричным кодом.
        let safe: String = name
            .chars()
            .map(|c| match c {
                '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => format!("{:02x}", c as u32),
                _ => c.to_string(),
            })
            .collect();
        if safe.ends_with(".3mf") {
            names.push(safe);
        } else {
            names.push(format!("{safe}.gcode.3mf"));
            names.push(format!("{safe}.3mf"));
        }
    }
    let mut paths = Vec::new();
    for name in names {
        // Перевод строки в имени стал бы отдельной командой FTP.
        if name.chars().any(char::is_control) {
            continue;
        }
        for dir in ["/cache/", "/"] {
            let path = format!("{dir}{name}");
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    paths
}

/// Скачивает файл задания и читает из него план, время и картинку пластины.
///
/// `Ok(None)` — файла нет или по нему нельзя понять, какая пластина печатается.
pub(crate) async fn slicer_plan(
    address: IpAddr,
    port: u16,
    code: &str,
    connector: &TlsConnector,
    name: Option<&str>,
    file: Option<&str>,
    plate: Option<u32>,
) -> Result<Option<SliceDetails>, PrinterError> {
    let paths = candidates(name, file);
    if paths.is_empty() {
        return Ok(None);
    }
    let bytes = tokio::time::timeout(
        DOWNLOAD_TIMEOUT,
        download(address, port, code, connector, &paths),
    )
    .await
    .map_err(|_| PrinterError::Timeout)??;
    let Some(bytes) = bytes else { return Ok(None) };
    // Распаковка и разбор — работа процессора, не сети.
    tokio::task::spawn_blocking(move || details(Cursor::new(bytes), plate))
        .await
        .map_err(|_| PrinterError::Invalid)
}

pub(crate) async fn connect(address: IpAddr, port: u16) -> Result<TcpStream, PrinterError> {
    tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((address, port)))
        .await
        .map_err(|_| PrinterError::Timeout)?
        .map_err(|_| PrinterError::Network)
}

async fn download(
    address: IpAddr,
    port: u16,
    code: &str,
    connector: &TlsConnector,
    paths: &[String],
) -> Result<Option<Vec<u8>>, PrinterError> {
    if code.is_empty() || code.chars().any(char::is_control) {
        return Err(PrinterError::Authentication);
    }
    let server = ServerName::IpAddress(address.into());
    let socket = connect(address, port).await?;
    let stream = connector
        .connect(server.clone(), socket)
        .await
        .map_err(|_| PrinterError::Tls)?;
    let (read, mut write) = tokio::io::split(stream);
    let mut replies = BufReader::new(read.take(MAX_REPLY_BYTES));

    macro_rules! command {
        ($($arg:tt)*) => {{
            let line = format!("{}\r\n", format_args!($($arg)*));
            write.write_all(line.as_bytes()).await.map_err(|_| PrinterError::Network)?;
            write.flush().await.map_err(|_| PrinterError::Network)?;
            reply(&mut replies).await?
        }};
    }
    if reply(&mut replies).await?.0 != 220 {
        return Err(PrinterError::Network);
    }
    if command!("USER bblp").0 != 230 && command!("PASS {code}").0 != 230 {
        return Err(PrinterError::Authentication);
    }
    for setup in ["PBSZ 0", "PROT P", "TYPE I"] {
        if command!("{setup}").0 != 200 {
            return Err(PrinterError::Unsupported);
        }
    }
    for path in paths {
        let (status, text) = command!("PASV");
        let data_port = (status == 227)
            .then(|| passive_port(&text))
            .flatten()
            .ok_or(PrinterError::Unsupported)?;
        let socket = connect(address, data_port).await?;
        let (status, _) = command!("RETR {path}");
        if !matches!(status, 125 | 150) {
            // Такого файла нет: пробуем следующее имя.
            continue;
        }
        // Сервер начинает TLS на канале данных только после ответа на RETR.
        let mut data = connector
            .connect(server, socket)
            .await
            .map_err(|_| PrinterError::Tls)?;
        let mut bytes = Vec::new();
        let mut chunk = vec![0; 64 * 1024];
        loop {
            match data.read(&mut chunk).await {
                Ok(0) => break,
                Ok(count) => bytes.extend_from_slice(&chunk[..count]),
                // Прошивка рвёт канал без close_notify; целостность проверит ZIP.
                Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(_) => return Err(PrinterError::Network),
            }
            if bytes.len() as u64 > MAX_FILE_BYTES {
                return Err(PrinterError::Invalid);
            }
        }
        let _ = write.write_all(b"QUIT\r\n").await;
        return Ok(Some(bytes));
    }
    Ok(None)
}

/// Ответ сервера: код и текст последней строки (многострочный — до «код пробел»).
async fn reply<R: tokio::io::AsyncBufRead + Unpin>(
    replies: &mut R,
) -> Result<(u16, String), PrinterError> {
    loop {
        let mut line = String::new();
        let count = replies
            .read_line(&mut line)
            .await
            .map_err(|_| PrinterError::Network)?;
        if count == 0 {
            return Err(PrinterError::Network);
        }
        let code = line.get(..3).and_then(|code| code.parse().ok());
        if let (Some(code), Some(" ")) = (code, line.get(3..4)) {
            return Ok((code, line));
        }
    }
}

pub(crate) fn passive_port(text: &str) -> Option<u16> {
    let inside = text.split_once('(')?.1.split_once(')')?.0;
    let parts = inside
        .split(',')
        .map(|part| part.trim().parse::<u8>().ok())
        .collect::<Option<Vec<_>>>()?;
    let [_, _, _, _, high, low] = parts[..] else {
        return None;
    };
    Some(u16::from_be_bytes([high, low])).filter(|port| *port >= 1024)
}

/// План, время и картинка пластины из файла задания.
pub(crate) fn details(file: impl Read + Seek, plate: Option<u32>) -> Option<SliceDetails> {
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let (found, seconds, plan) = parse_slice_info(&slice_info(&mut archive)?, plate)?;
    let preview = plate_png(&mut archive, found.or(plate).unwrap_or(1));
    Some(SliceDetails {
        plan,
        seconds,
        preview,
    })
}

/// Все пластины нарезанного файла; у ненарезанного список пуст.
pub(crate) fn plates(file: impl Read + Seek) -> Option<Vec<Plate>> {
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let mut plates = slice_info(&mut archive)
        .and_then(|config| parse_plates(&config))
        .unwrap_or_default();
    plates.retain(|(.., filaments)| !filaments.is_empty());
    Some(plates)
}

/// Картинка пластины из файла задания.
pub(crate) fn plate_preview(file: impl Read + Seek, plate: u32) -> Option<Vec<u8>> {
    plate_png(&mut zip::ZipArchive::new(file).ok()?, plate)
}

fn plate_png<R: Read + Seek>(archive: &mut zip::ZipArchive<R>, plate: u32) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    archive
        .by_name(&format!("Metadata/plate_{plate}.png"))
        .ok()?
        .take(MAX_PREVIEW_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    is_preview(&bytes).then_some(bytes)
}

fn slice_info<R: Read + Seek>(archive: &mut zip::ZipArchive<R>) -> Option<String> {
    let mut text = String::new();
    archive
        .by_name("Metadata/slice_info.config")
        .ok()?
        .take(MAX_CONFIG_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

/// PNG разумного размера: файл пришёл извне, а показывать его будет интерфейс.
pub(crate) fn is_preview(bytes: &[u8]) -> bool {
    let side = |at: usize| {
        let part = bytes.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_be_bytes(part))
    };
    bytes.len() <= MAX_PREVIEW_BYTES
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        && [side(16), side(20)]
            .iter()
            .all(|side| side.is_some_and(|side| (1..=4096).contains(&side)))
}

/// Пластина: номер, время печати в секундах, филаменты.
pub(crate) type Plate = (Option<u32>, Option<i64>, Vec<PlanFilament>);

/// Нужная пластина. Если пластин несколько, а номер неизвестен,
/// ответа нет: чужой расход хуже отсутствующего.
fn parse_slice_info(config: &str, plate: Option<u32>) -> Option<Plate> {
    let mut plates = parse_plates(config)?;
    let found = match plate {
        Some(plate) if plates.len() > 1 => {
            plates.into_iter().find(|(index, ..)| *index == Some(plate))
        }
        _ if plates.len() == 1 => plates.pop(),
        _ => None,
    };
    found.filter(|(.., filaments)| !filaments.is_empty())
}

fn parse_plates(config: &str) -> Option<Vec<Plate>> {
    use quick_xml::events::{BytesStart, Event};

    let attribute = |tag: &BytesStart<'_>, name: &str| -> Option<String> {
        let value = tag.try_get_attribute(name).ok()??;
        Some(value.unescape_value().ok()?.trim().to_owned())
    };
    let mut reader = quick_xml::Reader::from_str(config);
    let mut plates: Vec<Plate> = Vec::new();
    loop {
        match reader.read_event().ok()? {
            Event::Start(tag) if tag.name().as_ref() == b"plate" => {
                plates.push((None, None, Vec::new()));
            }
            Event::Start(tag) | Event::Empty(tag) => {
                let Some((index, seconds, filaments)) = plates.last_mut() else {
                    continue;
                };
                match tag.name().as_ref() {
                    b"metadata" => {
                        let value = attribute(&tag, "value");
                        match attribute(&tag, "key").as_deref() {
                            Some("index") => *index = value.and_then(|value| value.parse().ok()),
                            Some("prediction") => {
                                *seconds = value
                                    .and_then(|value| value.parse().ok())
                                    .filter(|seconds| *seconds > 0);
                            }
                            _ => {}
                        }
                    }
                    b"filament" => {
                        let number = |name: &str| {
                            attribute(&tag, name)?
                                .parse::<f64>()
                                .ok()
                                .filter(|value| value.is_finite() && *value >= 0.0)
                        };
                        let text = |name: &str| attribute(&tag, name).filter(|v| !v.is_empty());
                        filaments.push(PlanFilament {
                            id: attribute(&tag, "id")?.parse().ok()?,
                            material: text("type"),
                            // Bambu Studio иногда дописывает прозрачность: #RRGGBBAA.
                            color_hex: text("color")
                                .and_then(|color| color.get(..7).map(str::to_lowercase)),
                            grams: number("used_g")?,
                            meters: number("used_m").unwrap_or(0.0),
                        });
                    }
                    _ => {}
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Some(plates)
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::sync::Arc;

    use sha2::{Digest, Sha256};
    use tokio::net::TcpListener;

    use super::*;

    const CONFIG: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<config>
  <header><header_item key="X-BBL-Client-Type" value="slicer"/></header>
  <plate>
    <metadata key="index" value="1"/>
    <metadata key="prediction" value="4210"/>
    <metadata key="weight" value="10.50"/>
    <object identify_id="1" name="a &amp; b" skipped="false" />
    <filament id="1" tray_info_idx="GFA00" type="PLA" color="#FFFFFF" used_m="3.51" used_g="10.50" />
  </plate>
  <plate>
    <metadata key="index" value="2"/>
    <filament id="2" type="PETG" color="#FF0000FF" used_m="1.00" used_g="3.00" />
    <filament id="4" type="PLA" color="#00FF00" used_m="0.50" used_g="1.25" />
  </plate>
</config>"##;

    #[test]
    fn slice_info_gives_filaments_of_the_printed_plate() {
        let (_, seconds, second) = parse_slice_info(CONFIG, Some(2)).expect("plate 2");
        assert_eq!(seconds, None);
        let (_, seconds, _) = parse_slice_info(CONFIG, Some(1)).expect("plate 1");
        assert_eq!(seconds, Some(4210));
        assert_eq!(second.len(), 2);
        assert_eq!((second[1].id, second[1].grams), (4, 1.25));
        assert_eq!(second[0].material.as_deref(), Some("PETG"));
        assert_eq!(second[0].color_hex.as_deref(), Some("#ff0000"));
        // Пластин две, номер неизвестен или чужой — не угадываем.
        assert!(parse_slice_info(CONFIG, None).is_none());
        assert!(parse_slice_info(CONFIG, Some(7)).is_none());
        // Единственная пластина подходит и без номера.
        let single = r#"<config><plate><filament id="1" used_g="2" used_m="1"/></plate></config>"#;
        assert_eq!(
            parse_slice_info(single, None).map(|(.., f)| f.len()),
            Some(1)
        );
        for broken in [
            "",
            "<config>",
            "<plate><filament id=\"x\" used_g=\"1\"/></plate>",
        ] {
            assert!(parse_slice_info(broken, None).is_none(), "{broken}");
        }
    }

    #[test]
    fn job_name_cannot_smuggle_ftp_commands() {
        assert!(candidates(Some("a\r\nDELE /b"), None).is_empty());
        assert_eq!(
            candidates(Some("a/b: c"), Some("/data/Metadata/plate_1.gcode"))[0],
            "/cache/a2fb3a c.gcode.3mf"
        );
        assert_eq!(candidates(None, Some("cube.3mf"))[1], "/cube.3mf");
        assert!(candidates(None, None).is_empty());
    }

    /// Архив с одним файлом, как его отдаёт Bambu Studio.
    fn archive() -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        writer
            .start_file(
                "Metadata/slice_info.config",
                zip::write::SimpleFileOptions::default(),
            )
            .expect("entry");
        writer.write_all(CONFIG.as_bytes()).expect("config");
        writer.finish().expect("archive").into_inner()
    }

    #[tokio::test]
    async fn plan_is_downloaded_over_pinned_ftps() {
        use rumqttc::tokio_rustls::TlsAcceptor;
        use rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};

        let pair = rcgen::generate_simple_self_signed(vec!["printer".into()]).expect("cert");
        let cert = pair.cert.der().clone();
        let pin = format!("{:x}", Sha256::digest(cert.as_ref()));
        let config =
            ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .expect("protocol")
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert],
                    PrivatePkcs8KeyDer::from(pair.key_pair.serialize_der()).into(),
                )
                .expect("server");
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let control = TcpListener::bind("127.0.0.1:0").await.expect("control");
        let endpoint = control.local_addr().expect("address");

        let server = tokio::spawn(async move {
            // Первый клиент не признаёт сертификат и обрывает рукопожатие.
            let (socket, _) = control.accept().await.expect("wrong pin");
            assert!(match acceptor.accept(socket).await {
                Ok(mut stream) => !matches!(stream.read(&mut [0]).await, Ok(1)),
                Err(_) => true,
            });
            let (socket, _) = control.accept().await.expect("client");
            let stream = acceptor.accept(socket).await.expect("tls");
            let (read, mut write) = tokio::io::split(stream);
            let mut lines = BufReader::new(read).lines();
            write
                .write_all(b"220-hello\r\n220 ready\r\n")
                .await
                .expect("hello");
            let mut data = None;
            while let Ok(Some(line)) = lines.next_line().await {
                let answer = match line.as_str() {
                    "USER bblp" => "331 password".to_owned(),
                    "PASS testcode" => "230 ok".to_owned(),
                    "PBSZ 0" | "PROT P" | "TYPE I" => "200 ok".to_owned(),
                    "PASV" => {
                        let listener = TcpListener::bind("127.0.0.1:0").await.expect("data");
                        let [high, low] =
                            listener.local_addr().expect("address").port().to_be_bytes();
                        data = Some(listener);
                        // Чужой адрес в ответе клиент обязан пропустить мимо ушей.
                        format!("227 Entering Passive Mode (10,9,8,7,{high},{low}).")
                    }
                    "RETR /Cube.gcode.3mf" => {
                        write.write_all(b"150 opening\r\n").await.expect("150");
                        let (socket, _) = data.take().expect("PASV").accept().await.expect("data");
                        let mut stream = acceptor.accept(socket).await.expect("data tls");
                        stream.write_all(&archive()).await.expect("file");
                        stream.flush().await.expect("flush");
                        // Обрыв без close_notify, как у прошивки.
                        drop(stream);
                        "226 done".to_owned()
                    }
                    _ => "550 no such file".to_owned(),
                };
                let _ = write.write_all(format!("{answer}\r\n").as_bytes()).await;
            }
        });

        let fetch = |connector: TlsConnector| async move {
            slicer_plan(
                endpoint.ip(),
                endpoint.port(),
                "testcode",
                &connector,
                Some("Cube"),
                None,
                Some(1),
            )
            .await
        };
        let wrong = crate::printer_bambu::pinned_connector(&"a".repeat(64)).expect("tls");
        assert!(matches!(fetch(wrong).await, Err(PrinterError::Tls)));
        let right = crate::printer_bambu::pinned_connector(&pin).expect("tls");
        let plan = fetch(right).await.expect("download").expect("plan");
        assert_eq!(
            (plan.plan.len(), plan.plan[0].grams, plan.seconds),
            (1, 10.5, Some(4210))
        );
        server.await.expect("server");
    }
}
