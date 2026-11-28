use serde::{Deserialize, Serialize};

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
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PrinterConnection {
    Local { address: std::net::IpAddr },
    Cloud { account_id: String },
}

/// Состояние транспортного соединения.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionState {
    Connecting,
    Connected,
    Disconnected,
    AuthenticationRequired,
}

/// Последние измерения и параметры текущего задания.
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
}

/// Состояние принтера для интерфейса и потребителей телеметрии.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterSnapshot {
    pub printer: Printer,
    pub connection: ConnectionState,
    pub stale: bool,
    pub received_at: Option<chrono::DateTime<chrono::Utc>>,
    pub telemetry: Telemetry,
}
