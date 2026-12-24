//! Регистрации, телеметрия и команды оборудования.
//!
//! Слой не знает ни про MQTT, ни про HTTP: протокол здесь — это только
//! пометка того, как с принтером разговаривает сервис. Все границы значений
//! команд живут в этом файле, поэтому оболочка и сервис проверяют одно и то же.

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

/// Порт Bambu Lab по локальной сети (MQTT поверх TLS с закреплённым сертификатом).
pub const BAMBU_PORT: u16 = 8883;

/// Стандартный HTTP-порт Moonraker (Klipper).
pub const MOONRAKER_PORT: u16 = 7125;

/// Максимальная скорость печати в процентах от штатной.
pub const SPEED_MAX_PERCENT: u32 = 200;

/// Консервативный предел сопла, если модель неизвестна, °C.
pub const NOZZLE_MAX_CELSIUS: u32 = 300;

/// Консервативный предел стола, если модель неизвестна, °C.
pub const BED_MAX_CELSIUS: u32 = 100;

/// Абсолютный предел сопла, выше которого команда не принимается, °C.
pub const NOZZLE_HARD_MAX_CELSIUS: u32 = 350;

/// Абсолютный предел стола, выше которого команда не принимается, °C.
pub const BED_HARD_MAX_CELSIUS: u32 = 120;

/// Максимальное перемещение по оси за один шаг, мм.
pub const JOG_MAX_MM: i32 = 50;

/// Максимальная мощность вентилятора, %.
pub const FAN_MAX_PERCENT: u32 = 100;

/// Допустимые шаги ручного перемещения, мм.
pub const JOG_STEPS_MM: [u16; 5] = [1, 5, 10, 25, 50];

/// Откуда приложение берёт кадр камеры.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraMode {
    /// Камера недоступна.
    #[default]
    None,
    /// Локальная регистрация: JPEG-поток принтера.
    Local,
    /// Облачная регистрация, но принтер доступен в локальной сети.
    CloudViaLan,
    /// Модель отдаёт видео только по RTSP.
    Rtsp,
}

/// Пределы нагрева для конкретной модели и прошивки.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TemperatureLimits {
    /// Максимальная температура сопла, °C.
    pub nozzle_max: u32,
    /// Максимальная температура стола, °C.
    pub bed_max: u32,
}

impl Default for TemperatureLimits {
    fn default() -> Self {
        Self {
            nozzle_max: NOZZLE_MAX_CELSIUS,
            bed_max: BED_MAX_CELSIUS,
        }
    }
}

/// Вентилятор, о котором сообщает принтер.
///
/// `id` — стабильный идентификатор для команд, `name` — имя объекта прошивки
/// (Klipper). Список строится только из полученных отчётов: отсутствующий
/// вентилятор не придумывается.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FanState {
    /// Идентификатор для команды.
    pub id: String,
    /// Имя объекта в прошивке, если оно есть.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Текущая мощность, %.
    pub percent: Option<u8>,
    /// Можно ли управлять вентилятором вручную.
    pub controllable: bool,
    /// Пин без ШИМ: только включить или выключить.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub switch_only: bool,
}

/// Узел подсветки, о котором сообщает принтер.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightState {
    /// Имя узла, например `chamber_light`.
    pub node: String,
    /// Режим: `on`, `off`, `flashing` и т. п.
    pub mode: String,
    /// Яркость, %; `None`, если принтер умеет только включать и выключать.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
}

/// Прочий `output_pin` Klipper: не вентилятор и не подсветка.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputState {
    /// Полное имя объекта для команды.
    pub id: String,
    /// Имя для интерфейса.
    pub name: String,
    /// Текущее значение, %.
    pub percent: u8,
    /// Есть ШИМ: можно задать промежуточное значение.
    pub pwm: bool,
}

/// Один температурный датчик: факт и цель.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SensorReading {
    /// Стабильный идентификатор серии на графике.
    pub id: String,
    /// Имя датчика из прошивки, если оно есть.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Текущая температура, °C.
    pub actual: Option<f64>,
    /// Целевая температура, °C.
    pub target: Option<f64>,
}

/// Протокол связи с принтером.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrinterProtocol {
    /// Bambu Lab: локальная сеть или облако.
    #[default]
    Bambu,
    /// Klipper через HTTP API Moonraker.
    Klipper,
}

/// Сертификат принтера Bambu Lab: отпечаток для подтверждения и серийный
/// номер из поля CN, если принтер его туда записал.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrinterCertificate {
    pub fingerprint: String,
    #[serde(default)]
    pub serial: Option<String>,
}

/// Принтер Bambu Lab, найденный в локальной сети по SSDP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredPrinter {
    pub address: std::net::IpAddr,
    pub serial: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
}

/// Параметры зарегистрированного принтера без учётных данных.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Printer {
    pub id: String,
    pub name: String,
    pub serial: String,
    pub model: Option<String>,
    pub connection: PrinterConnection,
}

/// Адрес принтера или ссылка на облачный аккаунт.
///
/// Поля `protocol` и `port` появились в 0.2.3: регистрации, сохранённые
/// предыдущими версиями, читаются как Bambu LAN без явного порта.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PrinterConnection {
    /// Принтер в локальной сети: только IP-адрес, без имён и URL.
    Local {
        address: std::net::IpAddr,
        #[serde(default)]
        protocol: PrinterProtocol,
        /// Порт HTTP API для Klipper; у Bambu порт фиксирован протоколом.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        port: Option<u16>,
    },
    /// Облачный аккаунт Bambu Lab.
    Cloud { account_id: String },
}

impl PrinterConnection {
    /// Протокол, по которому обслуживается подключение.
    #[must_use]
    pub fn protocol(&self) -> PrinterProtocol {
        match self {
            Self::Local { protocol, .. } => *protocol,
            Self::Cloud { .. } => PrinterProtocol::Bambu,
        }
    }

    /// IP-адрес локального принтера.
    #[must_use]
    pub fn address(&self) -> Option<std::net::IpAddr> {
        match self {
            Self::Local { address, .. } => Some(*address),
            Self::Cloud { .. } => None,
        }
    }

    /// Порт HTTP API локального принтера с учётом протокола.
    #[must_use]
    pub fn port(&self) -> u16 {
        match self {
            Self::Local { port, protocol, .. } => match protocol {
                PrinterProtocol::Bambu => BAMBU_PORT,
                PrinterProtocol::Klipper => port.unwrap_or(MOONRAKER_PORT),
            },
            Self::Cloud { .. } => BAMBU_PORT,
        }
    }
}

/// Состояние транспортного соединения.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Connecting,
    Connected,
    Disconnected,
    AuthenticationRequired,
}

/// Катушка в системе автоматической подачи материала.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AmsTray {
    /// Номер слота внутри юнита.
    pub slot: u8,
    /// Материал, например `PLA`.
    pub material: Option<String>,
    /// Цвет в формате `#RRGGBB`.
    pub color: Option<String>,
    /// Остаток в процентах; `None`, если принтер его не сообщает.
    pub remaining_percent: Option<u8>,
    /// Выбрана ли катушка для следующей печати.
    pub active: bool,
    /// Метка RFID катушки Bambu; у чужих катушек её нет.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uuid: Option<String>,
}

/// Юнит автоматической подачи материала (AMS).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AmsUnit {
    /// Номер юнита, начиная с нуля.
    pub index: u8,
    /// Влажность внутри юнита, %.
    pub humidity: Option<u8>,
    /// Температура внутри юнита, °C.
    pub temperature: Option<f64>,
    /// Катушки юнита.
    pub trays: Vec<AmsTray>,
}

/// Состояние системы автоматической подачи материала.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AmsState {
    /// Юниты AMS.
    pub units: Vec<AmsUnit>,
    /// Слоты (юнит, номер), про которые принтер прямо сказал, что они пусты.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub empty_slots: Vec<(u8, u8)>,
}

/// Сведения о задании для истории печати; наружу не отдаются.
///
/// Это последние присланные принтером значения: прошивка шлёт только
/// изменения, поэтому после конца печати они не стираются.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PrintTask {
    /// Название (`subtask_name`).
    pub name: Option<String>,
    /// Номер задания; у печати по локальной сети его нет.
    pub id: Option<String>,
    /// Файл на принтере (`gcode_file`).
    pub file: Option<String>,
    /// Номер пластины, если прошивка сообщает его отдельно.
    pub plate_index: Option<u32>,
    /// Начало печати по часам принтера.
    pub started_at: Option<chrono::DateTime<chrono::Utc>>,
    /// Раскладка из полного отчёта: филамент проекта → слот AMS.
    pub mapping: Option<Vec<Option<(u8, u8)>>>,
    /// Раскладка из команды старта; действует только для этой печати.
    pub start_mapping: Option<Vec<Option<(u8, u8)>>>,
    /// Печать отменил пользователь.
    pub cancelled: bool,
    /// Состояние печати пришло уже в этом соединении, а не осталось от прошлого.
    pub state_known: bool,
}

impl PrintTask {
    /// Номер пластины: из имени файла `plate_2.gcode` или отдельного поля.
    #[must_use]
    pub fn plate(&self) -> Option<u32> {
        self.file
            .as_deref()
            .and_then(|file| file.rsplit_once("plate_"))
            .and_then(|(_, rest)| rest.strip_suffix(".gcode")?.parse().ok())
            .or(self.plate_index)
            .filter(|plate| *plate > 0)
    }
}

/// Параметры, которые принтер отдаёт в телеметрии.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Telemetry {
    pub state: Option<String>,
    pub job: Option<String>,
    pub progress_percent: Option<u8>,
    pub remaining_minutes: Option<u32>,
    pub current_layer: Option<u32>,
    pub total_layers: Option<u32>,
    pub nozzle_celsius: Option<f64>,
    pub nozzle_target_celsius: Option<f64>,
    pub bed_celsius: Option<f64>,
    pub bed_target_celsius: Option<f64>,
    pub chamber_celsius: Option<f64>,
    pub speed_percent: Option<u32>,
    pub part_fan_level: Option<u8>,
    pub auxiliary_fan_level: Option<u8>,
    pub chamber_fan_level: Option<u8>,
    pub print_error: Option<u32>,
    pub hms_codes: Option<Vec<u32>>,
    /// Стадия прошивки (`stg_cur`), по ней интерфейс объясняет, что происходит.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<u32>,
    /// Прогресс подготовки задания, %.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepare_percent: Option<u8>,
    /// Уровень скорости прошивки (1–4 у Bambu).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed_level: Option<u32>,
    /// Локальный IP принтера, если прошивка его сообщает.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_ip: Option<std::net::IpAddr>,
    /// Происхождение задания: LAN, облако и т. п.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub print_type: Option<String>,
    /// Скорость инструмента, мм/с (Klipper `motion_report`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub velocity_mm_s: Option<f64>,
    /// Уровень сигнала Wi-Fi, dBm (Bambu).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wifi_signal_dbm: Option<i32>,
    /// Вентиляторы, о которых сообщил принтер.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fans: Vec<FanState>,
    /// Узлы подсветки, о которых сообщил принтер.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lights: Vec<LightState>,
    /// Прочие управляемые выходы прошивки.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<OutputState>,
    /// Все температурные датчики: факт и цель.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sensors: Vec<SensorReading>,
    /// AMS присутствует только у части моделей и прошивок.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ams: Option<AmsState>,
    /// Задание для истории печати.
    #[serde(skip)]
    pub task: PrintTask,
}

/// Что умеет конкретный принтер при текущем состоянии прошивки.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PrinterCapabilities {
    /// Доступен кадр с камеры.
    pub camera: bool,
    /// Откуда берётся кадр; `none` — камера недоступна.
    #[serde(default)]
    pub camera_mode: CameraMode,
    /// Пределы нагрева для этой модели.
    #[serde(default)]
    pub limits: TemperatureLimits,
    /// Есть система автоматической подачи материала.
    pub ams: bool,
    /// Поддерживаются команды управления печатью.
    pub controls: bool,
    /// Поддерживается парковка и ручное перемещение стола.
    pub jog: bool,
    /// Макросы, которые разрешено запускать (только известные принтеру).
    /// Поле отдаётся всегда, даже пустым: фронтенд читает его как массив,
    /// и отсутствие поля роняло виджет «Макросы» вместе со всем «Обзором».
    #[serde(default)]
    pub macros: Vec<String>,
}

/// Состояние принтера для интерфейса и потребителей телеметрии.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterSnapshot {
    pub printer: Printer,
    pub connection: ConnectionState,
    pub stale: bool,
    pub received_at: Option<chrono::DateTime<chrono::Utc>>,
    pub telemetry: Telemetry,
    /// Возможности принтера; заполняются сервисом по данным прошивки.
    #[serde(default)]
    pub capabilities: PrinterCapabilities,
}

/// Нагреватель, которым управляет команда.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Heater {
    Nozzle,
    Bed,
}

/// Ось ручного перемещения.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    /// Буква оси в G-code.
    #[must_use]
    pub const fn letter(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
        }
    }
}

/// G-code парковки выбранных осей: `G28 X Y`.
pub fn home_axes_gcode(axes: &[Axis]) -> String {
    let letters: Vec<&str> = axes.iter().map(|axis| axis.letter()).collect();
    format!("G28 {}", letters.join(" "))
}

/// Сколько юнитов AMS может быть подключено к одному принтеру.
pub const AMS_UNITS_MAX: u8 = 4;

/// Границы температуры сопла при смене материала в AMS, °C.
pub const AMS_CHANGE_MIN_CELSIUS: u16 = 180;
/// Верхняя граница: выше не нужно ни одному материалу, который подаёт AMS.
pub const AMS_CHANGE_MAX_CELSIUS: u16 = 300;

/// Сколько слотов в одном юните AMS.
pub const AMS_SLOTS_PER_UNIT: u8 = 4;

/// Типизированная команда принтеру.
///
/// Свободный G-code снаружи не принимается: список команд закрытый, поэтому
/// ошибочная или вредоносная строка не может попасть на оборудование.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum PrinterCommand {
    Pause,
    Resume,
    Stop,
    SetSpeed {
        percent: u32,
    },
    SetTemperature {
        heater: Heater,
        celsius: u32,
    },
    Home,
    /// Парковка выбранных осей (например, только X и Y или только Z).
    HomeAxes {
        axes: Vec<Axis>,
    },
    /// Отключить шаговые моторы: голову и стол можно двигать руками.
    MotorsOff,
    Jog {
        axis: Axis,
        distance_mm: i32,
    },
    /// Несовместимая со старым полем команда вентилятора: управление конкретным
    /// вентилятором по его идентификатору из телеметрии.
    SetFanSpeed {
        fan: String,
        percent: u32,
    },
    /// Старая команда «вентилятор детали»; сохранена для совместимости.
    SetFan {
        percent: u32,
    },
    /// Управление узлом подсветки из отчёта принтера.
    SetLight {
        node: String,
        on: bool,
        /// Яркость, %; без неё подсветка включается полностью.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        percent: Option<u32>,
    },
    /// Прочий выход прошивки из отчёта принтера.
    SetOutput {
        output: String,
        percent: u32,
    },
    /// Аварийная остановка: без ожидания очереди обычных команд.
    EmergencyStop,
    RunMacro {
        name: String,
    },
    /// Подать материал из слота AMS в экструдер.
    AmsLoad {
        /// Номер юнита AMS, с нуля.
        unit: u8,
        /// Номер слота внутри юнита, с нуля.
        slot: u8,
        /// Температура сопла для смены, °C; по умолчанию — универсальная.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        celsius: Option<u16>,
    },
    /// Выгрузить текущий материал из экструдера обратно в AMS.
    AmsUnload,
}

impl PrinterCommand {
    /// Проверяет границы значений команды.
    ///
    /// # Errors
    ///
    /// Возвращает [`DomainError::InvalidPrinter`], если значение вне диапазона
    /// или имя макроса содержит недопустимые символы.
    pub fn validate(&self) -> Result<(), DomainError> {
        match self {
            Self::SetSpeed { percent } if !(1..=SPEED_MAX_PERCENT).contains(percent) => {
                Err(invalid(
                    "command.percent",
                    format!("скорость: допустимо 1–{SPEED_MAX_PERCENT} %"),
                ))
            }
            Self::SetTemperature { heater, celsius } => {
                let max = match heater {
                    Heater::Nozzle => NOZZLE_HARD_MAX_CELSIUS,
                    Heater::Bed => BED_HARD_MAX_CELSIUS,
                };
                if *celsius > max {
                    return Err(invalid(
                        "command.celsius",
                        format!("температура: допустимо не выше {max} °C"),
                    ));
                }
                Ok(())
            }
            Self::Jog { distance_mm, .. }
                if distance_mm.unsigned_abs() > JOG_MAX_MM.unsigned_abs() =>
            {
                Err(invalid(
                    "command.distance_mm",
                    format!("перемещение: допустимо не больше {JOG_MAX_MM} мм"),
                ))
            }
            Self::Jog { distance_mm, .. } if *distance_mm == 0 => Err(invalid(
                "command.distance_mm",
                "перемещение не может быть нулевым".to_owned(),
            )),
            Self::SetFan { percent } if *percent > FAN_MAX_PERCENT => Err(invalid(
                "command.percent",
                format!("вентилятор: допустимо 0–{FAN_MAX_PERCENT} %"),
            )),
            Self::SetFanSpeed { fan, percent } => {
                validate_identifier("command.fan", fan)?;
                if *percent > FAN_MAX_PERCENT {
                    return Err(invalid(
                        "command.percent",
                        format!("вентилятор: допустимо 0–{FAN_MAX_PERCENT} %"),
                    ));
                }
                Ok(())
            }
            Self::HomeAxes { axes } => {
                let mut seen = Vec::with_capacity(axes.len());
                for axis in axes {
                    if seen.contains(axis) {
                        return Err(invalid(
                            "command.axes",
                            "оси не должны повторяться".to_owned(),
                        ));
                    }
                    seen.push(*axis);
                }
                if seen.is_empty() {
                    return Err(invalid("command.axes", "нужна хотя бы одна ось".to_owned()));
                }
                Ok(())
            }
            Self::SetLight { node, percent, .. } => {
                validate_identifier("command.node", node)?;
                if percent.is_some_and(|percent| !(1..=100).contains(&percent)) {
                    return Err(invalid(
                        "command.percent",
                        "яркость: допустимо 1–100 %".to_owned(),
                    ));
                }
                Ok(())
            }
            Self::SetOutput { output, percent } => {
                validate_identifier("command.output", output)?;
                if *percent > 100 {
                    return Err(invalid(
                        "command.percent",
                        "выход: допустимо 0–100 %".to_owned(),
                    ));
                }
                Ok(())
            }
            Self::RunMacro { name } => validate_macro(name),
            Self::AmsLoad {
                celsius: Some(celsius),
                ..
            } if !(AMS_CHANGE_MIN_CELSIUS..=AMS_CHANGE_MAX_CELSIUS).contains(celsius) => {
                Err(invalid(
                    "command.celsius",
                    format!(
                        "AMS: температура смены {AMS_CHANGE_MIN_CELSIUS}–{AMS_CHANGE_MAX_CELSIUS} °C"
                    ),
                ))
            }
            Self::AmsLoad { unit, slot, .. }
                if *unit >= AMS_UNITS_MAX || *slot >= AMS_SLOTS_PER_UNIT =>
            {
                Err(invalid(
                    "command.slot",
                    format!(
                        "AMS: допустимо юниты 0–{} и слоты 0–{}",
                        AMS_UNITS_MAX - 1,
                        AMS_SLOTS_PER_UNIT - 1
                    ),
                ))
            }
            _ => Ok(()),
        }
    }

    /// Проверяет температуру по пределам конкретной модели.
    ///
    /// # Errors
    ///
    /// Возвращает [`DomainError::InvalidPrinter`], если запрошено выше
    /// документированного предела модели или прошивки.
    pub fn validate_limits(&self, limits: TemperatureLimits) -> Result<(), DomainError> {
        let Self::SetTemperature { heater, celsius } = self else {
            return Ok(());
        };
        let max = match heater {
            Heater::Nozzle => limits.nozzle_max,
            Heater::Bed => limits.bed_max,
        };
        if *celsius > max {
            return Err(invalid(
                "command.celsius",
                format!("температура: для этой модели допустимо не выше {max} °C"),
            ));
        }
        Ok(())
    }

    /// Требует ли команда простоя оборудования.
    ///
    /// Парковка и ручное перемещение во время печати запрещены: это сломало бы
    /// задание и могло бы повредить модель.
    #[must_use]
    pub fn needs_idle(&self) -> bool {
        matches!(
            self,
            Self::Home
                | Self::HomeAxes { .. }
                | Self::MotorsOff
                | Self::Jog { .. }
                | Self::RunMacro { .. }
                | Self::AmsLoad { .. }
                | Self::AmsUnload
        )
    }

    /// Аварийная команда: не должна ждать очереди обычных команд.
    #[must_use]
    pub fn is_emergency(&self) -> bool {
        matches!(self, Self::EmergencyStop)
    }

    /// Стабильный машинный код для журнала и ответов API.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Stop => "stop",
            Self::SetSpeed { .. } => "set_speed",
            Self::SetTemperature { .. } => "set_temperature",
            Self::Home => "home",
            Self::HomeAxes { .. } => "home_axes",
            Self::MotorsOff => "motors_off",
            Self::Jog { .. } => "jog",
            Self::SetFan { .. } => "set_fan",
            Self::SetFanSpeed { .. } => "set_fan_speed",
            Self::SetLight { .. } => "set_light",
            Self::SetOutput { .. } => "set_output",
            Self::EmergencyStop => "emergency_stop",
            Self::RunMacro { .. } => "run_macro",
            Self::AmsLoad { .. } => "ams_load",
            Self::AmsUnload => "ams_unload",
        }
    }
}

/// Проверяет идентификатор вентилятора или узла подсветки.
///
/// Значение приходит из прошивки, но всё равно ограничивается безопасным
/// набором символов: в MQTT и G-code не должно попасть ничего лишнего.
fn validate_identifier(field: &'static str, value: &str) -> Result<(), DomainError> {
    let trimmed = value.trim();
    let valid = !trimmed.is_empty()
        && trimmed.len() <= 64
        && trimmed.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b':' | b' ')
        });
    if valid {
        Ok(())
    } else {
        Err(invalid(
            field,
            "допустимы латинские буквы, цифры, пробел и символы _ - . :".to_owned(),
        ))
    }
}

fn validate_macro(name: &str) -> Result<(), DomainError> {
    let valid = !name.is_empty()
        && name.len() <= 48
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    if valid {
        Ok(())
    } else {
        Err(invalid(
            "command.name",
            "макрос: допустимы заглавные латинские буквы, цифры и подчёркивание".to_owned(),
        ))
    }
}

pub(crate) fn invalid(field: &'static str, reason: String) -> DomainError {
    DomainError::InvalidPrinter { field, reason }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_always_serialize_macros() {
        let json = serde_json::to_value(PrinterCapabilities::default()).expect("serialize");
        assert_eq!(json["macros"], serde_json::json!([]));
    }

    #[test]
    fn legacy_local_registration_reads_as_bambu() {
        let raw = r#"{"type":"local","address":"192.168.1.20"}"#;
        let connection: PrinterConnection = serde_json::from_str(raw).expect("registration");
        assert_eq!(connection.protocol(), PrinterProtocol::Bambu);
        assert_eq!(connection.port(), BAMBU_PORT);
    }

    #[test]
    fn klipper_registration_keeps_port_and_protocol() {
        let raw = r#"{"type":"local","address":"192.168.1.30","protocol":"klipper","port":7125}"#;
        let connection: PrinterConnection = serde_json::from_str(raw).expect("registration");
        assert_eq!(connection.protocol(), PrinterProtocol::Klipper);
        assert_eq!(
            connection.address().map(|address| address.to_string()),
            Some("192.168.1.30".into())
        );
        assert_eq!(connection.port(), MOONRAKER_PORT);
    }

    #[test]
    fn commands_reject_out_of_range_values() {
        assert!(PrinterCommand::SetSpeed { percent: 0 }.validate().is_err());
        assert!(PrinterCommand::SetSpeed { percent: 200 }.validate().is_ok());
        assert!(
            PrinterCommand::SetTemperature {
                heater: Heater::Nozzle,
                celsius: 351
            }
            .validate()
            .is_err()
        );
        let above_default = PrinterCommand::SetTemperature {
            heater: Heater::Nozzle,
            celsius: 301,
        };
        assert!(
            above_default.validate().is_ok(),
            "hard protocol bound is 350"
        );
        assert!(
            above_default
                .validate_limits(TemperatureLimits::default())
                .is_err(),
            "default model limit is 300"
        );
        assert!(
            PrinterCommand::SetTemperature {
                heater: Heater::Bed,
                celsius: 121
            }
            .validate()
            .is_err()
        );
        assert!(
            PrinterCommand::SetTemperature {
                heater: Heater::Bed,
                celsius: 120
            }
            .validate()
            .is_ok()
        );
        assert!(
            PrinterCommand::Jog {
                axis: Axis::Z,
                distance_mm: 51
            }
            .validate()
            .is_err()
        );
        assert!(
            PrinterCommand::Jog {
                axis: Axis::Z,
                distance_mm: 0
            }
            .validate()
            .is_err()
        );
        assert!(PrinterCommand::SetFan { percent: 101 }.validate().is_err());
    }

    #[test]
    fn fan_and_light_targets_are_validated() {
        assert!(
            PrinterCommand::SetFanSpeed {
                fan: "part".into(),
                percent: 50
            }
            .validate()
            .is_ok()
        );
        assert!(
            PrinterCommand::SetFanSpeed {
                fan: "fan_generic aux fan".into(),
                percent: 100
            }
            .validate()
            .is_ok()
        );
        for fan in ["", "  ", "fan;drop", "fan\nM112", "x".repeat(65).as_str()] {
            assert!(
                PrinterCommand::SetFanSpeed {
                    fan: fan.into(),
                    percent: 10
                }
                .validate()
                .is_err(),
                "fan {fan:?} must be rejected"
            );
        }
        assert!(
            PrinterCommand::SetFanSpeed {
                fan: "part".into(),
                percent: 101
            }
            .validate()
            .is_err()
        );
        assert!(
            PrinterCommand::SetLight {
                node: "chamber_light".into(),
                on: true,
                percent: None,
            }
            .validate()
            .is_ok()
        );
        assert!(
            PrinterCommand::SetLight {
                node: "bad/node".into(),
                on: true,
                percent: None,
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn emergency_stop_is_always_allowed_and_not_idle_gated() {
        let command = PrinterCommand::EmergencyStop;
        assert!(command.validate().is_ok());
        assert!(command.is_emergency());
        assert!(!command.needs_idle());
        assert_eq!(command.code(), "emergency_stop");
    }

    #[test]
    fn ams_commands_check_slot_bounds_and_need_idle() {
        let load = PrinterCommand::AmsLoad {
            unit: 0,
            slot: 3,
            celsius: None,
        };
        assert!(
            PrinterCommand::AmsLoad {
                unit: 0,
                slot: 0,
                celsius: Some(260)
            }
            .validate()
            .is_ok()
        );
        assert!(
            PrinterCommand::AmsLoad {
                unit: 0,
                slot: 0,
                celsius: Some(400)
            }
            .validate()
            .is_err()
        );
        assert!(
            PrinterCommand::AmsLoad {
                unit: 0,
                slot: 0,
                celsius: Some(20)
            }
            .validate()
            .is_err()
        );
        assert!(load.validate().is_ok());
        assert!(load.needs_idle());
        assert!(PrinterCommand::AmsUnload.needs_idle());
        assert!(
            PrinterCommand::AmsLoad {
                unit: 0,
                slot: 4,
                celsius: None
            }
            .validate()
            .is_err()
        );
        assert!(
            PrinterCommand::AmsLoad {
                unit: 4,
                slot: 0,
                celsius: None
            }
            .validate()
            .is_err()
        );
        let json = serde_json::to_value(&load).expect("json");
        assert_eq!(json["command"], "ams_load");
    }

    #[test]
    fn macros_are_restricted_to_safe_names() {
        assert!(
            PrinterCommand::RunMacro {
                name: "PRINT_START".into()
            }
            .validate()
            .is_ok()
        );
        for name in ["", "print_start", "G1 X10", "M104 S200; M140 S60", "A/B"] {
            assert!(
                PrinterCommand::RunMacro { name: name.into() }
                    .validate()
                    .is_err(),
                "macro {name:?} must be rejected"
            );
        }
    }

    #[test]
    fn new_motion_commands_parse_from_api_json() {
        let home: PrinterCommand =
            serde_json::from_str(r#"{"command":"home_axes","axes":["x","y"]}"#).expect("home_axes");
        assert_eq!(
            home,
            PrinterCommand::HomeAxes {
                axes: vec![Axis::X, Axis::Y]
            }
        );
        assert_eq!(home.code(), "home_axes");
        assert!(home.validate().is_ok());
        assert!(
            PrinterCommand::HomeAxes { axes: vec![] }
                .validate()
                .is_err()
        );
        assert!(
            PrinterCommand::HomeAxes {
                axes: vec![Axis::Z, Axis::Z]
            }
            .validate()
            .is_err()
        );
        let off: PrinterCommand =
            serde_json::from_str(r#"{"command":"motors_off"}"#).expect("motors_off");
        assert_eq!(off, PrinterCommand::MotorsOff);
        assert!(off.validate().is_ok());
        assert_eq!(Axis::Z.letter(), "Z");
    }

    #[test]
    fn command_codes_are_stable() {
        assert_eq!(PrinterCommand::Pause.code(), "pause");
        assert_eq!(
            PrinterCommand::SetTemperature {
                heater: Heater::Bed,
                celsius: 60
            }
            .code(),
            "set_temperature"
        );
        assert!(PrinterCommand::Home.needs_idle());
        assert!(
            PrinterCommand::HomeAxes {
                axes: vec![Axis::Z]
            }
            .needs_idle()
        );
        assert!(PrinterCommand::MotorsOff.needs_idle());
        assert!(!PrinterCommand::Pause.needs_idle());
    }
}
