//! Транспорт Klipper: HTTP API Moonraker.
//!
//! Moonraker отдаёт состояние одним запросом объектов, поэтому телеметрия
//! собирается опросом раз в несколько секунд. Код доступа не обязателен:
//! если принтер настроен на доверенные клиенты, достаточно IP-адреса.

use std::time::Duration;

use pp_domain::printers::{
    CameraMode, FanState, Heater, LightState, OutputState, PrinterCapabilities, PrinterCommand,
    PrinterConnection, PrinterProtocol, SensorReading, Telemetry, TemperatureLimits,
};
use pp_store::printers::Registration;
use reqwest::{Client, StatusCode, Url};
use serde_json::{Value, json};

use crate::printers::PrinterError;

/// Объекты, которые нужны интерфейсу всегда.
const BASE_OBJECTS: [&str; 9] = [
    "print_stats",
    "display_status",
    "extruder",
    "heater_bed",
    "toolhead",
    "fan",
    "gcode_move",
    "virtual_sdcard",
    "motion_report",
];

/// Верхняя граница кадра веб-камеры.
const SNAPSHOT_MAX_BYTES: usize = 8 * 1024 * 1024;

/// Вентилятор Klipper и способ управления.
#[derive(Debug, Clone)]
pub(crate) struct FanObject {
    /// Полное имя объекта Moonraker.
    pub object: String,
    /// Имя для интерфейса.
    pub name: String,
    /// `fan` управляется M106, `fan_generic` — SET_FAN_SPEED.
    pub controllable: bool,
}

/// Подсветка Klipper: `led`, `neopixel`, `dotstar` или `output_pin`.
#[derive(Debug, Clone)]
pub(crate) struct LightObject {
    /// Полное имя объекта Moonraker.
    pub object: String,
    /// Есть отдельный белый канал.
    pub white: bool,
}

/// Настройки `output_pin` из `configfile`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pin {
    /// Без ШИМ пин умеет только 0 и полное значение.
    pub pwm: bool,
    /// Полное значение для `SET_PIN`.
    pub scale: f64,
}

/// Что удалось узнать о принтере при установлении связи.
#[derive(Debug, Clone, Default)]
pub(crate) struct Profile {
    /// Адрес снимка веб-камеры, если Moonraker его объявил.
    pub camera_snapshot: Option<String>,
    /// Макросы прошивки, которые разрешено запускать.
    pub macros: Vec<String>,
    /// Объект датчика температуры камеры, если он есть в конфигурации.
    pub chamber_object: Option<String>,
    /// Вентиляторы, о которых сообщает прошивка.
    pub fans: Vec<FanObject>,
    /// Подсветка, о которой сообщает прошивка.
    pub lights: Vec<LightObject>,
    /// Прочие `output_pin`: полные имена объектов.
    pub outputs: Vec<String>,
    /// Настройки всех найденных `output_pin`.
    pub pins: std::collections::HashMap<String, Pin>,
    /// Все температурные объекты, которые нужно опрашивать.
    pub sensors: Vec<String>,
    /// Пределы нагрева из `configfile`.
    pub limits: TemperatureLimits,
}

/// Создаёт HTTP-клиент для локальной сети.
///
/// Прокси и переходы по редиректам отключены: запросы должны уходить ровно
/// на зарегистрированный принтер, а не на произвольный адрес из ответа.
pub(crate) fn client() -> Result<Client, PrinterError> {
    Client::builder()
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .build()
        .map_err(|_| PrinterError::Network)
}

fn base(row: &Registration) -> Result<String, PrinterError> {
    match &row.printer.connection {
        PrinterConnection::Local {
            address,
            protocol: PrinterProtocol::Klipper,
            ..
        } => Ok(format!(
            "http://{address}:{}",
            row.printer.connection.port()
        )),
        _ => Err(PrinterError::Unsupported),
    }
}

/// Узнаёт состав объектов, макросы и камеру.
pub(crate) async fn discover(
    client: &Client,
    row: &Registration,
    api_key: Option<&str>,
) -> Result<Profile, PrinterError> {
    let base = base(row)?;
    let info = get_json(client, &format!("{base}/server/info"), api_key).await?;
    let state = info
        .pointer("/result/klippy_state")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if state == "error" {
        return Err(PrinterError::Unsupported);
    }

    let mut profile = Profile::default();
    let objects = get_json(client, &format!("{base}/printer/objects/list"), api_key).await?;
    if let Some(items) = objects.pointer("/result/objects").and_then(Value::as_array) {
        for item in items {
            let Some(name) = item.as_str() else { continue };
            if let Some(macro_name) = name.strip_prefix("gcode_macro ") {
                // Klipper регистрирует команду макроса заглавными буквами, даже
                // если секция в конфигурации написана строчными:
                // https://github.com/Klipper3d/klipper/blob/master/klippy/extras/gcode_macro.py
                profile.macros.push(macro_name.trim().to_ascii_uppercase());
            } else if let Some(sensor) = name.strip_prefix("temperature_sensor ") {
                let sensor = sensor.trim();
                if sensor.to_ascii_lowercase().contains("chamber")
                    && profile.chamber_object.is_none()
                    && encode_object(name).is_some()
                {
                    profile.chamber_object = Some(name.to_owned());
                }
                if encode_object(name).is_some() {
                    profile.sensors.push(name.to_owned());
                }
            } else if let Some(_host) = name.strip_prefix("temperature_host ") {
                if encode_object(name).is_some() {
                    profile.sensors.push(name.to_owned());
                }
            } else if name == "fan" {
                profile.fans.push(FanObject {
                    object: name.to_owned(),
                    name: "Part cooling".to_owned(),
                    controllable: true,
                });
            } else if let Some(fan) = name.strip_prefix("fan_generic ") {
                if encode_object(name).is_some() {
                    profile.fans.push(FanObject {
                        object: name.to_owned(),
                        name: fan.trim().to_owned(),
                        controllable: true,
                    });
                }
            } else if let Some(fan) = name
                .strip_prefix("heater_fan ")
                .or_else(|| name.strip_prefix("controller_fan "))
                .or_else(|| name.strip_prefix("temperature_fan "))
            {
                // Автоматическими вентиляторами управляет прошивка: ручная
                // команда была бы сразу перезаписана, поэтому только показ.
                if encode_object(name).is_some() {
                    profile.fans.push(FanObject {
                        object: name.to_owned(),
                        name: fan.trim().to_owned(),
                        controllable: false,
                    });
                }
            } else if encode_object(name).is_some() && is_light(name) {
                profile.lights.push(LightObject {
                    object: name.to_owned(),
                    white: false,
                });
            } else if let Some(pin) = name.strip_prefix("output_pin ") {
                if encode_object(name).is_none() {
                    continue;
                }
                if !pin.to_ascii_lowercase().contains("fan") {
                    profile.outputs.push(name.to_owned());
                } else {
                    profile.fans.push(FanObject {
                        object: name.to_owned(),
                        name: pin.trim().to_owned(),
                        controllable: true,
                    });
                }
            } else if name.starts_with("tmc") && encode_object(name).is_some() {
                // Драйверы TMC отдают температуру, если она поддерживается.
                profile.sensors.push(name.to_owned());
            } else if name.starts_with("extruder") && encode_object(name).is_some() {
                profile.sensors.push(name.to_owned());
            }
        }
    }
    profile.macros.sort();
    profile.macros.dedup();
    profile.macros.retain(|macro_name| !macro_name.is_empty());
    profile.sensors.sort();
    profile.sensors.dedup();

    if let Ok(config) = get_json(
        client,
        &format!("{base}/printer/objects/query?configfile"),
        api_key,
    )
    .await
    {
        let max_temp = |path: &str| {
            config
                .pointer(path)
                .and_then(Value::as_f64)
                .filter(|value| value.is_finite() && *value > 0.0)
                .map(|value| value as u32)
        };
        if let Some(nozzle) = max_temp("/result/status/configfile/settings/extruder/max_temp") {
            profile.limits.nozzle_max = nozzle;
        }
        if let Some(bed) = max_temp("/result/status/configfile/settings/heater_bed/max_temp") {
            profile.limits.bed_max = bed;
        }
        if let Some(settings) = config.pointer("/result/status/configfile/settings") {
            read_outputs(&mut profile, settings);
        }
    }

    if let Ok(webcams) = get_json(client, &format!("{base}/server/webcams/list"), api_key).await {
        profile.camera_snapshot = webcams
            .pointer("/result/webcams")
            .and_then(Value::as_array)
            .and_then(|webcams| {
                webcams
                    .iter()
                    .find_map(|webcam| camera_url(webcam.get("snapshot_url")?.as_str()?, row))
            });
    }
    Ok(profile)
}

/// Подсветка по типу объекта; у `output_pin` — по имени.
fn is_light(name: &str) -> bool {
    match name.split_once(' ') {
        Some(("led" | "neopixel" | "dotstar" | "pca9533" | "pca9632", _)) => true,
        Some(("output_pin", pin)) => {
            let pin = pin.to_ascii_lowercase();
            ["light", "led", "lamp"]
                .iter()
                .any(|word| pin.contains(word))
        }
        _ => false,
    }
}

/// Дополняет подсветку и пины настройками из `configfile`.
fn read_outputs(profile: &mut Profile, settings: &Value) {
    // Секции в `settings` записаны строчными буквами.
    let section = |object: &str| settings.get(object.to_lowercase());
    for light in &mut profile.lights {
        light.white = section(&light.object).is_some_and(|config| {
            config.get("white_pin").is_some()
                || config
                    .get("color_order")
                    .is_some_and(|order| order.to_string().contains('W'))
        });
    }
    let objects = profile.fans.iter().map(|fan| &fan.object);
    for object in objects
        .chain(profile.lights.iter().map(|light| &light.object))
        .chain(&profile.outputs)
    {
        if !object.starts_with("output_pin ") {
            continue;
        }
        let config = section(object);
        let pwm = config.and_then(|config| config.get("pwm")?.as_bool());
        let scale = config.and_then(|config| config.get("scale")?.as_f64());
        profile.pins.insert(
            object.clone(),
            Pin {
                pwm: pwm.unwrap_or(false),
                scale: scale.filter(|value| *value > 0.0).unwrap_or(1.0),
            },
        );
    }
}

/// Имя для команды: Klipper берёт последнее слово секции.
fn short_name(object: &str) -> &str {
    object.rsplit(' ').next().unwrap_or(object)
}

/// Значение пина или самый яркий канал ленты, %. Слабое свечение — не ноль.
fn output_level(status: &Value, object: &str) -> u8 {
    let Some(state) = status.get(object) else {
        return 0;
    };
    let value = state.get("value").and_then(Value::as_f64).unwrap_or(0.0);
    let colors = state.get("color_data").and_then(Value::as_array);
    let level = colors
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(Value::as_f64)
        .fold(value, f64::max);
    (level * 100.0).ceil().clamp(0.0, 100.0) as u8
}

/// `SET_PIN` на долю от полного значения.
fn set_pin(object: &str, share: f64, profile: &Profile) -> String {
    let pin = profile.pins.get(object).copied().unwrap_or(Pin {
        pwm: false,
        scale: 1.0,
    });
    let share = if pin.pwm { share } else { share.ceil() };
    format!(
        "SET_PIN PIN={} VALUE={:.2}",
        short_name(object),
        share * pin.scale
    )
}

/// Один опрос состояния.
pub(crate) async fn query(
    client: &Client,
    row: &Registration,
    api_key: Option<&str>,
    profile: &Profile,
) -> Result<Telemetry, PrinterError> {
    let base = base(row)?;
    let mut query = BASE_OBJECTS
        .iter()
        .map(|object| (*object).to_owned())
        .collect::<Vec<_>>();
    for object in profile
        .sensors
        .iter()
        .chain(profile.fans.iter().map(|fan| &fan.object))
        .chain(profile.lights.iter().map(|light| &light.object))
        .chain(&profile.outputs)
    {
        if let Some(encoded) = encode_object(object) {
            if !query.iter().any(|known| known == &encoded) {
                query.push(encoded);
            }
        }
    }
    if let Some(extra) = &profile.chamber_object {
        if let Some(encoded) = encode_object(extra) {
            if !query.iter().any(|known| known == &encoded) {
                query.push(encoded);
            }
        }
    }
    let url = format!("{base}/printer/objects/query?{}", query.join("&"));
    let value = get_json(client, &url, api_key).await?;
    let status = value
        .pointer("/result/status")
        .ok_or(PrinterError::Network)?;
    Ok(parse_status(status, profile))
}

/// Приводит ответ Moonraker к общей телеметрии.
fn parse_status(status: &Value, profile: &Profile) -> Telemetry {
    let number = |pointer: &str| {
        status
            .pointer(pointer)
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite())
    };
    let text = |pointer: &str| {
        status
            .pointer(pointer)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let unsigned = |pointer: &str| {
        status.pointer(pointer).and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_f64().map(|number| number as u64))
        })
    };

    let state = text("/print_stats/state").map(|state| match state.as_str() {
        "standby" => "IDLE".to_owned(),
        "printing" => "RUNNING".to_owned(),
        "paused" => "PAUSE".to_owned(),
        "complete" => "FINISH".to_owned(),
        "cancelled" => "CANCELLED".to_owned(),
        "error" => "FAILED".to_owned(),
        other => other.to_owned(),
    });
    let job = text("/print_stats/filename")
        .map(|file| file.rsplit(['/', '\\']).next().unwrap_or(&file).to_owned());
    let fraction = number("/display_status/progress")
        .or_else(|| number("/virtual_sdcard/progress"))
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);
    let has_progress = number("/display_status/progress").is_some()
        || number("/virtual_sdcard/progress").is_some();
    let active = matches!(state.as_deref(), Some("RUNNING" | "PAUSE"));
    let terminal = matches!(
        state.as_deref(),
        Some("FINISH" | "CANCELLED" | "FAILED" | "IDLE")
    );
    let progress_percent = has_progress
        .then(|| (fraction * 100.0).round() as u8)
        .filter(|_| !terminal || state.as_deref() == Some("FINISH"));
    // Остаток оценивается по прошедшему времени: Moonraker не отдаёт его напрямую.
    let print_duration = number("/print_stats/print_duration").unwrap_or(0.0);
    let remaining_minutes = (active && fraction > 0.01 && print_duration > 1.0)
        .then(|| ((print_duration / fraction - print_duration) / 60.0).round() as u32);

    let mut sensors = Vec::new();
    let nozzle_actual = number("/extruder/temperature");
    let nozzle_target = number("/extruder/target");
    if nozzle_actual.is_some() || nozzle_target.is_some() {
        sensors.push(SensorReading {
            id: "nozzle".to_owned(),
            name: None,
            actual: nozzle_actual,
            target: nozzle_target,
        });
    }
    let bed_actual = number("/heater_bed/temperature");
    let bed_target = number("/heater_bed/target");
    if bed_actual.is_some() || bed_target.is_some() {
        sensors.push(SensorReading {
            id: "bed".to_owned(),
            name: None,
            actual: bed_actual,
            target: bed_target,
        });
    }
    let mut chamber_celsius = None;
    for object in profile.sensors.iter().chain(profile.chamber_object.iter()) {
        if object == "extruder" || object == "heater_bed" {
            continue;
        }
        if sensors.iter().any(|sensor| &sensor.id == object) {
            continue;
        }
        let pointer = format!("/{object}/temperature");
        let actual = number(&pointer);
        let target = number(&format!("/{object}/target"));
        if actual.is_none() && target.is_none() {
            continue;
        }
        if object.starts_with("temperature_sensor ") {
            let name = object.trim_start_matches("temperature_sensor ");
            if name.to_ascii_lowercase().contains("chamber") && chamber_celsius.is_none() {
                chamber_celsius = actual;
            }
        }
        sensors.push(SensorReading {
            id: object.clone(),
            name: Some(sensor_name(object)),
            actual,
            target,
        });
    }

    let mut fans: Vec<FanState> = profile
        .fans
        .iter()
        .map(|fan| FanState {
            id: fan.object.clone(),
            name: Some(fan.name.clone()),
            percent: number(&format!("/{}/speed", fan.object))
                .or_else(|| number(&format!("/{}/value", fan.object)))
                .map(|value| (value * 100.0).round().clamp(0.0, 100.0) as u8),
            controllable: fan.controllable,
            switch_only: profile.pins.get(&fan.object).is_some_and(|pin| !pin.pwm),
        })
        .collect();
    if !fans.iter().any(|fan| fan.id == "fan") {
        if let Some(percent) = number("/fan/speed") {
            fans.push(FanState {
                id: "fan".to_owned(),
                name: Some("Part cooling".to_owned()),
                percent: Some((percent * 100.0).round().clamp(0.0, 100.0) as u8),
                controllable: true,
                switch_only: false,
            });
        }
    }

    Telemetry {
        state,
        job,
        progress_percent,
        remaining_minutes,
        current_layer: unsigned("/print_stats/info/current_layer")
            .and_then(|value| u32::try_from(value).ok()),
        total_layers: unsigned("/print_stats/info/total_layer")
            .and_then(|value| u32::try_from(value).ok()),
        nozzle_celsius: nozzle_actual,
        nozzle_target_celsius: nozzle_target,
        bed_celsius: bed_actual,
        bed_target_celsius: bed_target,
        chamber_celsius,
        speed_percent: number("/gcode_move/speed_factor")
            .map(|value| (value * 100.0).round() as u32),
        part_fan_level: fans
            .iter()
            .find(|fan| fan.id == "fan")
            .and_then(|fan| fan.percent),
        auxiliary_fan_level: None,
        chamber_fan_level: None,
        print_error: None,
        hms_codes: None,
        stage: None,
        prepare_percent: None,
        speed_level: None,
        local_ip: None,
        print_type: None,
        velocity_mm_s: number("/motion_report/live_velocity"),
        wifi_signal_dbm: None,
        fans,
        lights: profile
            .lights
            .iter()
            .map(|light| {
                let level = output_level(status, &light.object);
                let dimmable = profile.pins.get(&light.object).is_none_or(|pin| pin.pwm);
                LightState {
                    node: light.object.clone(),
                    mode: if level > 0 { "on" } else { "off" }.to_owned(),
                    percent: dimmable.then_some(level),
                }
            })
            .collect(),
        outputs: profile
            .outputs
            .iter()
            .map(|object| OutputState {
                id: object.clone(),
                name: short_name(object).to_owned(),
                percent: output_level(status, object),
                pwm: profile.pins.get(object).is_some_and(|pin| pin.pwm),
            })
            .collect(),
        sensors,
        ams: None,
        // Задания Klipper импортируются из истории Moonraker.
        task: Default::default(),
    }
}

/// Имя датчика для интерфейса: префикс объекта прошивки не нужен.
fn sensor_name(object: &str) -> String {
    object
        .strip_prefix("temperature_sensor ")
        .or_else(|| object.strip_prefix("temperature_host "))
        .unwrap_or(object)
        .trim()
        .to_owned()
}

/// Возможности Klipper-принтера.
#[must_use]
pub(crate) fn capabilities(profile: &Profile) -> PrinterCapabilities {
    let camera = profile.camera_snapshot.is_some();
    PrinterCapabilities {
        camera,
        camera_mode: if camera {
            CameraMode::Local
        } else {
            CameraMode::None
        },
        limits: profile.limits,
        ams: false,
        controls: true,
        jog: true,
        macros: profile.macros.clone(),
    }
}

/// Мгновенная аварийная остановка: Klipper уходит в shutdown.
///
/// M112 через очередь G-code не подходит — он выполнится после текущего
/// движения; Moonraker даёт отдельный endpoint.
pub(crate) async fn emergency_stop(
    client: &Client,
    row: &Registration,
    api_key: Option<&str>,
) -> Result<(), PrinterError> {
    let base = base(row)?;
    let mut request = client.post(format!("{base}/printer/emergency_stop"));
    if let Some(key) = api_key {
        request = request.header("X-Api-Key", key);
    }
    let response = request.send().await.map_err(http_error)?;
    match response.status() {
        status if status.is_success() => Ok(()),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(PrinterError::Authentication),
        _ => Err(PrinterError::Network),
    }
}

/// Отправляет команду через G-code-скрипт Moonraker.
pub(crate) async fn command(
    client: &Client,
    row: &Registration,
    api_key: Option<&str>,
    profile: &Profile,
    command: &PrinterCommand,
) -> Result<(), PrinterError> {
    command.validate().map_err(|_| PrinterError::Invalid)?;
    let script = script_for(command, profile)?;
    let base = base(row)?;
    let mut request = client
        .post(format!("{base}/printer/gcode/script"))
        .json(&json!({ "script": script }));
    if let Some(key) = api_key {
        request = request.header("X-Api-Key", key);
    }
    let response = match request.send().await {
        Ok(response) => response,
        // Moonraker отвечает только после выполнения скрипта: парковка и макросы
        // дольше таймаута. Если сервер на связи, команда принята и ещё идёт.
        Err(error) if error.is_timeout() => {
            get_json(client, &format!("{base}/server/info"), api_key).await?;
            return Ok(());
        }
        Err(error) => return Err(http_error(error)),
    };
    match response.status() {
        status if status.is_success() => Ok(()),
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => Err(PrinterError::Invalid),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(PrinterError::Authentication),
        _ => Err(PrinterError::Network),
    }
}

/// Собирает G-code для команды. Свободный текст снаружи не принимается.
fn script_for(command: &PrinterCommand, profile: &Profile) -> Result<String, PrinterError> {
    Ok(match command {
        PrinterCommand::Pause => "PAUSE".to_owned(),
        PrinterCommand::Resume => "RESUME".to_owned(),
        PrinterCommand::Stop => "CANCEL_PRINT".to_owned(),
        PrinterCommand::SetSpeed { percent } => format!("M220 S{percent}"),
        PrinterCommand::SetTemperature { heater, celsius } => match heater {
            Heater::Nozzle => format!("M104 S{celsius}"),
            Heater::Bed => format!("M140 S{celsius}"),
        },
        PrinterCommand::Home => "G28".to_owned(),
        PrinterCommand::HomeAxes { axes } => pp_domain::printers::home_axes_gcode(axes),
        PrinterCommand::MotorsOff => "M84".to_owned(),
        PrinterCommand::Jog { axis, distance_mm } => {
            let axis = axis.letter();
            format!("G91\nG1 {axis}{distance_mm} F1200\nG90")
        }
        PrinterCommand::SetFan { percent } => format!("M106 S{}", percent * 255 / 100),
        PrinterCommand::SetFanSpeed { fan, percent } => {
            if fan == "fan" {
                return Ok(format!("M106 S{}", percent * 255 / 100));
            }
            let controllable = profile
                .fans
                .iter()
                .find(|entry| &entry.object == fan && entry.controllable);
            let Some(entry) = controllable else {
                return Err(PrinterError::Unsupported);
            };
            let share = f64::from(*percent) / 100.0;
            if entry.object.starts_with("output_pin ") {
                return Ok(set_pin(&entry.object, share, profile));
            }
            format!(
                "SET_FAN_SPEED FAN={} SPEED={share:.2}",
                short_name(&entry.object)
            )
        }
        PrinterCommand::SetLight { node, on, percent } => {
            let light = profile
                .lights
                .iter()
                .find(|light| &light.object == node)
                .ok_or(PrinterError::Unsupported)?;
            let level = if *on {
                f64::from(percent.unwrap_or(100)) / 100.0
            } else {
                0.0
            };
            if node.starts_with("output_pin ") {
                return Ok(set_pin(node, level, profile));
            }
            let (color, white) = if light.white {
                (0.0, level)
            } else {
                (level, 0.0)
            };
            format!(
                "SET_LED LED={} RED={color} GREEN={color} BLUE={color} WHITE={white}",
                short_name(node)
            )
        }
        PrinterCommand::SetOutput { output, percent } => {
            if !profile.outputs.contains(output) {
                return Err(PrinterError::Unsupported);
            }
            set_pin(output, f64::from(*percent) / 100.0, profile)
        }
        // Аварийная остановка идёт отдельным endpoint.
        // AMS — устройство Bambu; у Klipper своих команд подачи из AMS нет.
        PrinterCommand::EmergencyStop
        | PrinterCommand::AmsLoad { .. }
        | PrinterCommand::AmsUnload => {
            return Err(PrinterError::Unsupported);
        }
        PrinterCommand::RunMacro { name } => {
            if !profile.macros.iter().any(|macro_name| macro_name == name) {
                return Err(PrinterError::Unsupported);
            }
            name.clone()
        }
    })
}

/// Забирает снимок веб-камеры; адрес обязан указывать на тот же принтер.
pub(crate) async fn snapshot(
    client: &Client,
    row: &Registration,
    api_key: Option<&str>,
    url: &str,
) -> Result<Vec<u8>, PrinterError> {
    if !same_host(url, row) {
        return Err(PrinterError::Invalid);
    }
    let mut request = client.get(url);
    if let Some(key) = api_key {
        request = request.header("X-Api-Key", key);
    }
    let response = request.send().await.map_err(http_error)?;
    if !response.status().is_success() {
        return Err(match response.status() {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => PrinterError::Authentication,
            _ => PrinterError::Network,
        });
    }
    let bytes = response.bytes().await.map_err(http_error)?;
    let jpeg = bytes.starts_with(&[0xFF, 0xD8]);
    let png = bytes.starts_with(&[0x89, b'P', b'N', b'G']);
    if bytes.len() < 8 || bytes.len() > SNAPSHOT_MAX_BYTES || !(jpeg || png) {
        return Err(PrinterError::Invalid);
    }
    Ok(bytes.to_vec())
}

/// Кодирует имя объекта Moonraker для query-строки.
///
/// Имена берутся из ответа самого принтера, но всё равно проверяются:
/// в запрос не должно попасть ничего, кроме безопасных символов.
fn encode_object(name: &str) -> Option<String> {
    let safe = !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b' ' | b':')
        });
    safe.then(|| name.replace(' ', "%20"))
}

/// Страница истории Moonraker, сначала новые задания.
pub(crate) async fn history(
    client: &Client,
    row: &Registration,
    api_key: Option<&str>,
    start: usize,
    limit: usize,
) -> Result<Vec<Value>, PrinterError> {
    let url = format!(
        "{}/server/history/list?limit={limit}&start={start}&order=desc",
        base(row)?
    );
    let mut page = get_json(client, &url, api_key).await?;
    match page.pointer_mut("/result/jobs").map(Value::take) {
        Some(Value::Array(jobs)) => Ok(jobs),
        _ => Err(PrinterError::Invalid),
    }
}

/// Картинка модели (PNG) из каталога заданий.
pub(crate) async fn thumbnail(
    client: &Client,
    row: &Registration,
    api_key: Option<&str>,
    path: &str,
) -> Result<Vec<u8>, PrinterError> {
    let mut url = reqwest::Url::parse(&base(row)?).map_err(|_| PrinterError::Invalid)?;
    url.path_segments_mut()
        .map_err(|()| PrinterError::Invalid)?
        .extend(["server", "files", "gcodes"])
        .extend(path.split('/'));
    let mut request = client.get(url);
    if let Some(key) = api_key {
        request = request.header("X-Api-Key", key);
    }
    let mut response = request.send().await.map_err(http_error)?;
    if !response.status().is_success() {
        return Err(PrinterError::Network);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(http_error)? {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > crate::printer_files::MAX_PREVIEW_BYTES {
            return Err(PrinterError::Invalid);
        }
    }
    Ok(bytes)
}

async fn get_json(
    client: &Client,
    url: &str,
    api_key: Option<&str>,
) -> Result<Value, PrinterError> {
    let mut request = client.get(url);
    if let Some(key) = api_key {
        request = request.header("X-Api-Key", key);
    }
    let response = request.send().await.map_err(http_error)?;
    if !response.status().is_success() {
        return Err(match response.status() {
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => PrinterError::Authentication,
            _ => PrinterError::Network,
        });
    }
    response.json::<Value>().await.map_err(http_error)
}

fn http_error(error: reqwest::Error) -> PrinterError {
    if error.is_timeout() {
        PrinterError::Timeout
    } else {
        PrinterError::Network
    }
}

/// Полный адрес снимка камеры, если он ведёт на сам принтер.
///
/// Moonraker разрешает и путь относительно хоста (`/webcam/?action=snapshot`):
/// его раздаёт веб-сервер принтера на порту 80, а не порт API.
/// <https://github.com/Arksine/moonraker/blob/master/docs/external_api/webcams.md>
fn camera_url(url: &str, row: &Registration) -> Option<String> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let address = row.printer.connection.address()?;
    let mut root = Url::parse("http://localhost/").ok()?;
    root.set_ip_host(address).ok()?;
    let full = root.join(url).ok()?.to_string();
    same_host(&full, row).then_some(full)
}

/// Совпадает ли хост URL с адресом зарегистрированного принтера.
///
/// Проверка не даёт использовать ответ Moonraker как редирект на чужой
/// адрес: камера и снимки разрешены только с самого принтера.
fn same_host(url: &str, row: &Registration) -> bool {
    let PrinterConnection::Local { address, .. } = &row.printer.connection else {
        return false;
    };
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() {
        return false;
    }
    match url.host_str() {
        Some(host) => host == address.to_string(),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pp_domain::printers::Axis;
    use serde_json::json;

    fn registration(protocol: PrinterProtocol) -> Registration {
        Registration {
            printer: pp_domain::printers::Printer {
                id: "printer".into(),
                name: "Printer".into(),
                serial: "KLIPPER192168130".into(),
                model: Some("Klipper".into()),
                connection: PrinterConnection::Local {
                    address: "192.168.1.30".parse().expect("ip"),
                    protocol,
                    port: Some(7125),
                },
            },
            secret_ref: None,
            tls_pin: None,
        }
    }

    #[test]
    fn moonraker_status_maps_to_shared_telemetry() {
        let status = json!({
            "print_stats": {
                "state": "printing",
                "filename": "cache/widget/widget.gcode",
                "print_duration": 600.0,
                "info": {"current_layer": 12, "total_layer": 40}
            },
            "display_status": {"progress": 0.25},
            "extruder": {"temperature": 215.4, "target": 215.0},
            "heater_bed": {"temperature": 60.2, "target": 60.0},
            "fan": {"speed": 0.5},
            "gcode_move": {"speed_factor": 1.2},
            "motion_report": {"live_velocity": 120.5},
            "temperature_sensor chamber": {"temperature": 31.5}
        });
        let profile = Profile {
            chamber_object: Some("temperature_sensor chamber".into()),
            ..Profile::default()
        };
        let telemetry = parse_status(&status, &profile);
        assert_eq!(telemetry.state.as_deref(), Some("RUNNING"));
        assert_eq!(telemetry.velocity_mm_s, Some(120.5));
        assert_eq!(telemetry.wifi_signal_dbm, None);
        assert_eq!(telemetry.job.as_deref(), Some("widget.gcode"));
        assert_eq!(telemetry.progress_percent, Some(25));
        assert_eq!(telemetry.remaining_minutes, Some(30));
        assert_eq!(telemetry.current_layer, Some(12));
        assert_eq!(telemetry.total_layers, Some(40));
        assert_eq!(telemetry.nozzle_celsius, Some(215.4));
        assert_eq!(telemetry.nozzle_target_celsius, Some(215.0));
        assert_eq!(telemetry.bed_celsius, Some(60.2));
        assert_eq!(telemetry.chamber_celsius, Some(31.5));
        assert_eq!(telemetry.speed_percent, Some(120));
        assert_eq!(telemetry.part_fan_level, Some(50));
    }

    #[test]
    fn idle_printer_reports_no_fake_progress() {
        let status = json!({"print_stats": {"state": "standby"}});
        let telemetry = parse_status(&status, &Profile::default());
        assert_eq!(telemetry.state.as_deref(), Some("IDLE"));
        assert_eq!(telemetry.progress_percent, None);
        assert_eq!(telemetry.remaining_minutes, None);
        assert_eq!(telemetry.job, None);
    }

    #[test]
    fn scripts_cover_commands_and_reject_unknown_macros() {
        let profile = Profile {
            macros: vec!["PRINT_START".into()],
            ..Profile::default()
        };
        assert_eq!(
            script_for(&PrinterCommand::Pause, &profile).expect("pause"),
            "PAUSE"
        );
        assert_eq!(
            script_for(&PrinterCommand::SetSpeed { percent: 120 }, &profile).expect("speed"),
            "M220 S120"
        );
        assert_eq!(
            script_for(
                &PrinterCommand::SetTemperature {
                    heater: Heater::Bed,
                    celsius: 60
                },
                &profile
            )
            .expect("bed"),
            "M140 S60"
        );
        assert_eq!(
            script_for(
                &PrinterCommand::Jog {
                    axis: Axis::Z,
                    distance_mm: 5
                },
                &profile
            )
            .expect("jog"),
            "G91\nG1 Z5 F1200\nG90"
        );
        assert_eq!(
            script_for(
                &PrinterCommand::HomeAxes {
                    axes: vec![Axis::X, Axis::Y]
                },
                &profile
            )
            .expect("home xy"),
            "G28 X Y"
        );
        assert_eq!(
            script_for(&PrinterCommand::MotorsOff, &profile).expect("motors off"),
            "M84"
        );
        assert_eq!(
            script_for(
                &PrinterCommand::RunMacro {
                    name: "PRINT_START".into()
                },
                &profile
            )
            .expect("macro"),
            "PRINT_START"
        );
        assert!(matches!(
            script_for(
                &PrinterCommand::RunMacro {
                    name: "UNKNOWN".into()
                },
                &profile
            ),
            Err(PrinterError::Unsupported)
        ));
    }

    #[test]
    fn snapshot_host_must_match_printer_address() {
        let row = registration(PrinterProtocol::Klipper);
        assert!(same_host("http://192.168.1.30:8080/?action=snapshot", &row));
        assert!(!same_host("http://192.168.1.31:8080/snapshot", &row));
        assert!(!same_host("http://user@192.168.1.30/snapshot", &row));
        assert!(!same_host("rtsp://192.168.1.30/stream", &row));
        assert!(!same_host("not a url", &row));
    }

    #[test]
    fn relative_camera_url_points_to_the_printer() {
        let row = registration(PrinterProtocol::Klipper);
        assert_eq!(
            camera_url("/webcam/?action=snapshot", &row).as_deref(),
            Some("http://192.168.1.30/webcam/?action=snapshot")
        );
        assert_eq!(
            camera_url("http://192.168.1.30:8080/?action=snapshot", &row).as_deref(),
            Some("http://192.168.1.30:8080/?action=snapshot")
        );
        assert_eq!(camera_url("", &row), None);
        assert_eq!(camera_url("//192.168.1.31/snapshot", &row), None);
    }

    async fn moonraker(router: axum::Router) -> Registration {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let endpoint = listener.local_addr().expect("address");
        tokio::spawn(async move { axum::serve(listener, router).await });
        let mut row = registration(PrinterProtocol::Klipper);
        row.printer.connection = PrinterConnection::Local {
            address: endpoint.ip(),
            protocol: PrinterProtocol::Klipper,
            port: Some(endpoint.port()),
        };
        row
    }

    #[tokio::test]
    async fn lowercase_macros_are_listed_by_their_command_name() {
        use axum::{Json, routing::get};
        let router = axum::Router::new()
            .route("/server/info", get(|| async { Json(json!({})) }))
            .route(
                "/printer/objects/list",
                get(|| async { Json(json!({"result": {"objects": ["gcode_macro print_start"]}})) }),
            );
        let row = moonraker(router).await;
        let profile = discover(&client().expect("client"), &row, None)
            .await
            .expect("profile");
        assert_eq!(profile.macros, ["PRINT_START"]);
    }

    #[tokio::test]
    async fn long_script_is_accepted_only_while_moonraker_responds() {
        use axum::{
            Json,
            routing::{get, post},
        };
        let slow = || {
            post(|| async {
                tokio::time::sleep(Duration::from_secs(30)).await;
            })
        };
        let client = Client::builder()
            .timeout(Duration::from_millis(300))
            .no_proxy()
            .build()
            .expect("client");
        let profile = Profile::default();

        let alive = axum::Router::new()
            .route("/printer/gcode/script", slow())
            .route("/server/info", get(|| async { Json(json!({})) }));
        let row = moonraker(alive).await;
        command(&client, &row, None, &profile, &PrinterCommand::Home)
            .await
            .expect("still running");

        let silent = axum::Router::new()
            .route("/printer/gcode/script", slow())
            .route("/server/info", get(std::future::pending::<()>));
        let row = moonraker(silent).await;
        assert!(matches!(
            command(&client, &row, None, &profile, &PrinterCommand::Home).await,
            Err(PrinterError::Timeout)
        ));
    }

    #[test]
    fn chamber_object_names_are_encoded_safely() {
        assert_eq!(
            encode_object("temperature_sensor chamber").as_deref(),
            Some("temperature_sensor%20chamber")
        );
        assert!(encode_object("temperature_sensor_case1").is_some());
        assert!(encode_object("bad&object").is_none());
        assert!(encode_object("bad?object").is_none());
        assert!(encode_object("").is_none());
    }

    #[test]
    fn non_klipper_registration_is_unsupported() {
        assert!(matches!(
            base(&registration(PrinterProtocol::Bambu)),
            Err(PrinterError::Unsupported)
        ));
    }

    #[test]
    fn leds_and_output_pins_are_found_and_controlled() {
        let mut profile = Profile {
            fans: vec![FanObject {
                object: "output_pin fan0".into(),
                name: "fan0".into(),
                controllable: true,
            }],
            lights: ["led LED0", "neopixel strip", "output_pin caselight"]
                .map(|object| LightObject {
                    object: object.into(),
                    white: false,
                })
                .into(),
            outputs: vec!["output_pin beeper".into(), "output_pin relay".into()],
            ..Profile::default()
        };
        assert!(profile.lights.iter().all(|light| is_light(&light.object)));
        assert!(!is_light("output_pin beeper"));
        read_outputs(
            &mut profile,
            &json!({
                "led led0": {"white_pin": "PA1"},
                "neopixel strip": {"color_order": ["GRB"]},
                "output_pin fan0": {"pwm": true, "scale": 255.0},
                "output_pin caselight": {"pwm": false},
                "output_pin beeper": {"pwm": true}
            }),
        );
        let telemetry = parse_status(
            &json!({
                "led LED0": {"color_data": [[0.0, 0.0, 0.0, 0.588]]},
                "neopixel strip": {"color_data": [[0.0, 0.0, 0.0, 0.0]]},
                "output_pin fan0": {"value": 0.4},
                "output_pin caselight": {"value": 1.0},
                "output_pin relay": {"value": 1.0}
            }),
            &profile,
        );
        let modes: Vec<&str> = telemetry.lights.iter().map(|l| l.mode.as_str()).collect();
        assert_eq!(modes, ["on", "off", "on"]);
        assert_eq!(telemetry.fans[0].percent, Some(40));
        assert!(!telemetry.fans[0].switch_only);
        let levels: Vec<_> = telemetry.lights.iter().map(|l| l.percent).collect();
        assert_eq!(levels, [Some(59), Some(0), None]);
        let outputs: Vec<_> = telemetry
            .outputs
            .iter()
            .map(|o| (o.name.as_str(), o.percent, o.pwm))
            .collect();
        assert_eq!(outputs, [("beeper", 0, true), ("relay", 100, false)]);

        let light = |node: &str, on| {
            let node = node.to_owned();
            script_for(
                &PrinterCommand::SetLight {
                    node,
                    on,
                    percent: None,
                },
                &profile,
            )
            .expect("script")
        };
        assert_eq!(
            light("led LED0", true),
            "SET_LED LED=LED0 RED=0 GREEN=0 BLUE=0 WHITE=1"
        );
        assert_eq!(
            light("neopixel strip", true),
            "SET_LED LED=strip RED=1 GREEN=1 BLUE=1 WHITE=0"
        );
        assert_eq!(
            light("output_pin caselight", false),
            "SET_PIN PIN=caselight VALUE=0.00"
        );
        let fan = PrinterCommand::SetFanSpeed {
            fan: "output_pin fan0".into(),
            percent: 50,
        };
        assert_eq!(
            script_for(&fan, &profile).expect("fan"),
            "SET_PIN PIN=fan0 VALUE=127.50"
        );
        let dimmed = PrinterCommand::SetLight {
            node: "led LED0".into(),
            on: true,
            percent: Some(35),
        };
        assert_eq!(
            script_for(&dimmed, &profile).expect("dimmed"),
            "SET_LED LED=LED0 RED=0 GREEN=0 BLUE=0 WHITE=0.35"
        );
        let output = |output: &str, percent| {
            let output = output.to_owned();
            script_for(&PrinterCommand::SetOutput { output, percent }, &profile)
        };
        assert_eq!(
            output("output_pin beeper", 40).expect("pwm"),
            "SET_PIN PIN=beeper VALUE=0.40"
        );
        assert_eq!(
            output("output_pin relay", 40).expect("switch"),
            "SET_PIN PIN=relay VALUE=1.00"
        );
        assert!(matches!(
            output("output_pin fan0", 40),
            Err(PrinterError::Unsupported)
        ));
    }

    #[test]
    fn fans_distinguish_manual_and_automatic_objects() {
        let status = json!({
            "print_stats": {"state": "printing"},
            "fan": {"speed": 0.4},
            "fan_generic aux fan": {"speed": 0.75},
            "heater_fan hotend": {"speed": 1.0},
            "extruder": {"temperature": 220, "target": 220},
            "heater_bed": {"temperature": 60, "target": 60}
        });
        let profile = Profile {
            fans: vec![
                FanObject {
                    object: "fan".into(),
                    name: "Part cooling".into(),
                    controllable: true,
                },
                FanObject {
                    object: "fan_generic aux fan".into(),
                    name: "aux fan".into(),
                    controllable: true,
                },
                FanObject {
                    object: "heater_fan hotend".into(),
                    name: "hotend".into(),
                    controllable: false,
                },
            ],
            ..Profile::default()
        };
        let telemetry = parse_status(&status, &profile);
        assert_eq!(telemetry.fans.len(), 3);
        assert_eq!(
            telemetry.fans[0].percent,
            Some(40),
            "part fan is controlled"
        );
        assert_eq!(telemetry.fans[1].percent, Some(75));
        assert!(!telemetry.fans[2].controllable);
        assert_eq!(telemetry.part_fan_level, Some(40));

        assert_eq!(
            script_for(
                &PrinterCommand::SetFanSpeed {
                    fan: "fan".into(),
                    percent: 50
                },
                &profile
            )
            .expect("part fan"),
            "M106 S127"
        );
        assert_eq!(
            script_for(
                &PrinterCommand::SetFanSpeed {
                    fan: "fan_generic aux fan".into(),
                    percent: 30
                },
                &profile
            )
            .expect("generic fan"),
            "SET_FAN_SPEED FAN=fan SPEED=0.30"
        );
        assert!(matches!(
            script_for(
                &PrinterCommand::SetFanSpeed {
                    fan: "heater_fan hotend".into(),
                    percent: 30
                },
                &profile
            ),
            Err(PrinterError::Unsupported)
        ));
        assert!(matches!(
            script_for(
                &PrinterCommand::SetLight {
                    node: "chamber_light".into(),
                    on: true,
                    percent: None,
                },
                &profile
            ),
            Err(PrinterError::Unsupported)
        ));
    }

    #[test]
    fn capabilities_use_config_limits_and_local_camera() {
        let profile = Profile {
            camera_snapshot: Some("http://192.168.1.30/snapshot".into()),
            limits: TemperatureLimits {
                nozzle_max: 280,
                bed_max: 110,
            },
            ..Profile::default()
        };
        let capabilities = capabilities(&profile);
        assert!(capabilities.camera);
        assert_eq!(capabilities.camera_mode, CameraMode::Local);
        assert_eq!(capabilities.limits.nozzle_max, 280);
        assert_eq!(capabilities.limits.bed_max, 110);
    }
}
