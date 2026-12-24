/**
 * Контракт модуля принтеров: подключения, телеметрия, команды и компоновка.
 *
 * Типы повторяют DTO ядра. Неизвестные поля не описываются: интерфейс
 * показывает только то, что ядро действительно вернуло.
 */

import type { MaterialType, Spool, SpoolInput } from './types';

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
  camera_access_code?: string;
}

/** Откуда берётся кадр камеры. */
export type CameraMode = 'none' | 'local' | 'cloud_via_lan' | 'rtsp';

/** Пределы нагрева для конкретной модели. */
export interface TemperatureLimits {
  nozzle_max: number;
  bed_max: number;
}

/** Вентилятор, о котором сообщает принтер. */
export interface FanState {
  id: string;
  name?: string | null;
  percent: number | null;
  controllable: boolean;
  /** Пин без ШИМ: только вкл/выкл. */
  switch_only?: boolean;
}

/** Узел подсветки из отчёта принтера. */
export interface LightState {
  node: string;
  mode: string;
  /** Яркость, %; нет — только вкл/выкл. */
  percent?: number | null;
}

/** Прочий выход Klipper (`output_pin`). */
export interface OutputState {
  id: string;
  name: string;
  percent: number;
  pwm: boolean;
}

/** Температурный датчик: факт и цель. */
export interface SensorReading {
  id: string;
  name?: string | null;
  actual: number | null;
  target: number | null;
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
  stage?: number | null;
  prepare_percent?: number | null;
  speed_level?: number | null;
  local_ip?: string | null;
  print_type?: string | null;
  velocity_mm_s?: number | null;
  wifi_signal_dbm?: number | null;
  fans?: FanState[];
  lights?: LightState[];
  outputs?: OutputState[];
  sensors?: SensorReading[];
  ams?: AmsState | null;
}

/** Что умеет принтер; заполняется ядром по данным прошивки. */
export interface PrinterCapabilities {
  camera: boolean;
  camera_mode: CameraMode;
  limits: TemperatureLimits;
  ams: boolean;
  controls: boolean;
  jog: boolean;
  macros: string[];
}

/** Сертификат принтера: отпечаток и серийный номер из CN, если есть. */
export interface PrinterCertificate {
  fingerprint: string;
  serial: string | null;
}

/** Принтер Bambu Lab, найденный в локальной сети. */
export interface DiscoveredPrinter {
  address: string;
  serial: string;
  model: string | null;
  name: string | null;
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
  | { command: 'home_axes'; axes: Axis[] }
  | { command: 'motors_off' }
  | { command: 'jog'; axis: Axis; distance_mm: number }
  | { command: 'set_fan'; percent: number }
  | { command: 'set_fan_speed'; fan: string; percent: number }
  | { command: 'set_light'; node: string; on: boolean; percent?: number }
  | { command: 'set_output'; output: string; percent: number }
  | { command: 'emergency_stop' }
  | { command: 'run_macro'; name: string }
  | { command: 'ams_load'; unit: number; slot: number; celsius?: number }
  | { command: 'ams_unload' };

/** Тип виджета рабочего места принтера. */
export type PrinterWidgetKind =
  | 'job'
  | 'temperatures'
  | 'ams'
  | 'camera'
  | 'chart'
  | 'controls'
  | 'fans'
  | 'lights'
  | 'presets'
  | 'macros'
  | 'info';

export interface PrinterWidgetSettings {
  jog_step?: number;
  series?: string[];
}

export interface PrinterWidget {
  id: string;
  kind: PrinterWidgetKind;
  column: number;
  row: number;
  width: number;
  height: number;
  hidden: boolean;
  settings?: PrinterWidgetSettings;
}

export interface PrinterWorkspace {
  version?: number;
  widgets: PrinterWidget[];
}

/** Статус трея AMS относительно склада катушек. */
export type AmsTrayImportStatus = 'empty' | 'linked' | 'new' | 'matches_existing';

/** Действие пользователя по трею при подтверждении импорта. */
export type AmsImportAction = 'create_new' | 'link_existing' | 'skip';

/** Катушка склада, совпадающая с треем по материалу и цвету. */
export interface AmsLinkCandidate {
  spool_id: string;
  manufacturer: string;
  name: string;
  material: MaterialType;
  color_hex: string;
  remaining_weight_g: number;
  nominal_weight_g: number;
}

/** Предложение импорта по одному трею AMS. */
export interface AmsTrayImport {
  ams_unit: number;
  slot: number;
  /** Материал как сообщил принтер; null — трей пуст. */
  material_raw: string | null;
  material: MaterialType;
  /** Нормализованный цвет; null, если принтер его не сообщил. */
  color_hex: string | null;
  /** Остаток в процентах; null, если принтер его не сообщает. */
  remaining_percent: number | null;
  active: boolean;
  status: AmsTrayImportStatus;
  /** Привязанная катушка, если слот уже связан со складом. */
  linked_spool_id: string | null;
  /** Совпадающие катушки склада: предлагается привязка вместо дубликата. */
  candidates: AmsLinkCandidate[];
  /** Предзаполненный черновик новой катушки. */
  draft: SpoolInput | null;
}

/** План импорта из AMS для экрана подтверждения. */
export interface AmsImportView {
  printer_id: string;
  trays: AmsTrayImport[];
  /** Сколько остатков привязанных катушек обновилось из телеметрии. */
  refreshed_weights: number;
  /** Все свободные катушки склада. */
  others: AmsLinkCandidate[];
  /** Слоты с новой катушкой, ждущие ответа. */
  changes: AmsSlotChange[];
}

/** Новая катушка в слоте, про которую ещё не ответили. */
export interface AmsSlotChange {
  printer_id: string;
  ams_unit: number;
  slot: number;
  material: string | null;
  color_hex: string | null;
  remaining_percent: number | null;
  previous: AmsLinkCandidate | null;
}

/** Привязка слота AMS к катушке склада. */
export interface AmsSpoolLink {
  printer_id: string;
  ams_unit: number;
  slot: number;
  spool_id: string;
  linked_at: string;
  updated_at: string;
}

/** Итог подтверждённого импорта. */
export interface AmsImportResultView {
  created: Spool[];
  linked: AmsSpoolLink[];
  skipped: number;
}

/** Решение пользователя по одному трею. */
export interface AmsImportDecision {
  ams_unit: number;
  slot: number;
  action: AmsImportAction;
  /** Данные новой катушки; обязательны для `create_new`. */
  spool?: SpoolInput | null;
  /** Катушка склада; обязательна для `link_existing`. */
  spool_id?: string | null;
  /** Прежняя катушка слота закончилась: обнулить её остаток. */
  previous_empty?: boolean;
}
