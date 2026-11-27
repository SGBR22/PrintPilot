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
};

/** Ключи настроек, которые ядро принимает в PATCH. */
export const SETTINGS_KEYS: readonly (keyof SettingsValues)[] = [
  'theme',
  'locale',
  'sidebar_collapsed',
  'reduce_motion',
  'telemetry_enabled',
];
