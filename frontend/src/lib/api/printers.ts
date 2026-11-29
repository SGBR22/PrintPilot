/**
 * Контракт модуля принтеров: подключения, телеметрия, команды и компоновка.
 *
 * Типы повторяют DTO ядра. Неизвестные поля не описываются: интерфейс
 * показывает только то, что ядро действительно вернуло.
 */

/** Протокол локального подключения. */
export type PrinterProtocol = 'bambu' | 'klipper';

/** Адрес принтера или ссылка на облачный аккаунт. */
export type PrinterConnection =
  | {
      type: 'local';
      address: string;
      /** Старые регистрации читаются как Bambu LAN. */
      protocol?: PrinterProtocol;
      /** Порт Moonraker; у Bambu порт фиксирован протоколом. */
      port?: number | null;
    }
  | { type: 'cloud'; account_id: string };

export interface Printer {
  id: string;
  name: string;
  serial: string;
  model: string | null;
  connection: PrinterConnection;
}

export interface PrinterInput extends Omit<Printer, 'id'> {
  access_code?: string;
  tls_pin?: string;
  api_key?: string;
}

/** Катушка в системе автоматической подачи материала. */
export interface AmsTray {
  slot: number;
  material: string | null;
  color: string | null;
  remaining_percent: number | null;
  active: boolean;
}

export interface AmsUnit {
  index: number;
  humidity: number | null;
  temperature: number | null;
  trays: AmsTray[];
}

export interface AmsState {
  units: AmsUnit[];
}

export interface Telemetry {
  state: string | null;
  job: string | null;
  progress_percent: number | null;
  remaining_minutes: number | null;
  current_layer: number | null;
  total_layers: number | null;
  nozzle_celsius: number | null;
  nozzle_target_celsius: number | null;
  bed_celsius: number | null;
  bed_target_celsius: number | null;
  chamber_celsius: number | null;
  speed_percent: number | null;
  part_fan_level: number | null;
  auxiliary_fan_level: number | null;
  chamber_fan_level: number | null;
  print_error: number | null;
  hms_codes: number[] | null;
  ams?: AmsState | null;
}

/** Что умеет принтер; заполняется ядром по данным прошивки. */
export interface PrinterCapabilities {
  camera: boolean;
  ams: boolean;
  controls: boolean;
  jog: boolean;
  macros: string[];
}

export interface PrinterSnapshot {
  printer: Printer;
  connection: 'connecting' | 'connected' | 'disconnected' | 'authentication_required';
  stale: boolean;
  received_at: string | null;
  telemetry: Telemetry;
  capabilities: PrinterCapabilities;
}

export type CloudInput =
  | { step: 'login'; account: string; password: string; china: boolean }
  | { step: 'verify'; challenge: string; code: string };

export type CloudDevice = Pick<Printer, 'name' | 'model' | 'serial'>;
export type CloudResult =
  | { status: 'verify'; challenge: string; method: 'totp' | 'email' | 'sms' }
  | { status: 'ready'; account_id: string; devices: CloudDevice[] };

/** Нагреватель команды. */
export type Heater = 'nozzle' | 'bed';

/** Ось ручного перемещения. */
export type Axis = 'x' | 'y' | 'z';

/** Закрытый список команд: свободный G-code снаружи не принимается. */
export type PrinterCommand =
  | { command: 'pause' }
  | { command: 'resume' }
  | { command: 'stop' }
  | { command: 'set_speed'; percent: number }
  | { command: 'set_temperature'; heater: Heater; celsius: number }
  | { command: 'home' }
  | { command: 'jog'; axis: Axis; distance_mm: number }
  | { command: 'set_fan'; percent: number }
  | { command: 'run_macro'; name: string };

/** Тип виджета рабочего места принтера. */
export type PrinterWidgetKind =
  | 'job'
  | 'temperatures'
  | 'ams'
  | 'camera'
  | 'chart'
  | 'controls'
  | 'macros'
  | 'info';

export interface PrinterWidget {
  id: string;
  kind: PrinterWidgetKind;
  column: number;
  row: number;
  width: number;
  height: number;
  hidden: boolean;
}

export interface PrinterWorkspace {
  widgets: PrinterWidget[];
}
