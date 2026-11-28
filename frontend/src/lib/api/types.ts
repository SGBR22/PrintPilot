/**
 * Типы HTTP API PrintPilot Studio.
 *
 * Источник истины — Rust-крейты `pp-domain`/`pp-service`; здесь описано
 * подмножество, которое использует интерфейс. Имена полей совпадают с JSON
 * от ядра (`snake_case`).
 */

export type ThemePreference = 'system' | 'light' | 'dark';
export type LocaleCode = 'ru' | 'en';

/** Полный набор пользовательских настроек. */
export interface SettingsValues {
  theme: ThemePreference;
  locale: LocaleCode;
  sidebar_collapsed: boolean;
  reduce_motion: boolean;
  telemetry_enabled: boolean;
  /** Проверять обновления автоматически при запуске. */
  auto_update_check: boolean;
}

/** Частичное обновление настроек. */
export type SettingsPatch = Partial<SettingsValues>;

/** Ответ эндпоинта настроек. */
export interface SettingsResponse {
  schema_version: number;
  values: SettingsValues;
  updated_at: string | null;
}

/** Состояние базы данных. */
export interface DbHealth {
  path: string;
  journal_mode: string;
  migrations_applied: number;
  events: number;
}

/** Ответ проверки здоровья ядра. */
export interface HealthResponse {
  status: string;
  version: string;
  uptime_ms: number;
  started_at: string;
  db: DbHealth;
}

/** Описание запущенного ядра. */
export interface SystemResponse {
  app_name: string;
  app_version: string;
  api_version: string;
  build_target: string;
  os: string;
  arch: string;
  is_desktop: boolean;
  data_dir: string;
  log_dir: string;
  db_path: string;
  started_at: string;
  uptime_ms: number;
}

/** Событие журнала ядра. */
export interface AppEvent {
  id: number;
  level: string;
  kind: string;
  message: string;
  payload: unknown;
  created_at: string;
}

/** Ответ журнала событий. */
export interface EventsResponse {
  total: number;
  items: AppEvent[];
}

/** Значения по умолчанию, синхронные с `pp_domain::Settings::default`. */
export const DEFAULT_SETTINGS: SettingsValues = {
  theme: 'system',
  locale: 'ru',
  sidebar_collapsed: false,
  reduce_motion: false,
  telemetry_enabled: false,
  auto_update_check: true,
};

/** Ключи настроек, которые ядро принимает в PATCH. */
export const SETTINGS_KEYS: readonly (keyof SettingsValues)[] = [
  'theme',
  'locale',
  'sidebar_collapsed',
  'reduce_motion',
  'telemetry_enabled',
  'auto_update_check',
];

/** Тип материала катушки (закрытый список ядра). */
export type MaterialType =
  | 'pla'
  | 'petg'
  | 'abs'
  | 'asa'
  | 'tpu'
  | 'pa'
  | 'pc'
  | 'hips'
  | 'support'
  | 'other';

/** Все типы материалов в порядке ядра. */
export const MATERIAL_TYPES: readonly MaterialType[] = [
  'pla',
  'petg',
  'abs',
  'asa',
  'tpu',
  'pa',
  'pc',
  'hips',
  'support',
  'other',
];

/** Валюта стоимости приобретения. */
export type CurrencyCode = 'rub' | 'usd' | 'eur';

/** Все поддерживаемые валюты. */
export const CURRENCY_CODES: readonly CurrencyCode[] = ['rub', 'usd', 'eur'];

/** Стоимость приобретения в минорных единицах валюты. */
export interface Money {
  amount_minor: number;
  currency: CurrencyCode;
}

/** Физическая катушка на складе. */
export interface Spool {
  id: string;
  manufacturer: string;
  name: string;
  material: MaterialType;
  color_hex: string;
  color_name: string | null;
  nominal_weight_g: number;
  remaining_weight_g: number;
  purchase_cost: Money | null;
  note: string | null;
  added_at: string;
  updated_at: string;
  /** Остаток в процентах от номинала: считает ядро, не интерфейс. */
  remaining_percent: number;
}

/** Данные, которые отправляются при создании и редактировании. */
export interface SpoolInput {
  manufacturer: string;
  name: string;
  material: MaterialType;
  color_hex: string;
  color_name: string | null;
  nominal_weight_g: number;
  remaining_weight_g: number;
  purchase_cost: Money | null;
  note: string | null;
}

/** Сводка по складу. */
export interface SpoolSummary {
  count: number;
  remaining_total_g: number;
  nominal_total_g: number;
  remaining_percent: number;
}

/** Ответ списка катушек. */
export interface SpoolsResponse {
  items: Spool[];
  summary: SpoolSummary;
}

/** Пустая сводка: используется до первого ответа ядра. */
export const EMPTY_SUMMARY: SpoolSummary = {
  count: 0,
  remaining_total_g: 0,
  nominal_total_g: 0,
  remaining_percent: 0,
};

