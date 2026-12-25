/**
 * Типы HTTP API PrintPilot Studio.
 *
 * Источник истины — Rust-крейты `pp-domain`/`pp-service`; здесь описано
 * подмножество, которое использует интерфейс. Имена полей совпадают с JSON
 * от ядра (`snake_case`).
 */

export type ThemePreference = 'system' | 'light' | 'dark';
export type LocaleCode = 'ru' | 'en';
/** Темы телефона: живут только в мобильном приложении, ядро их не знает. */
export type PhonePalette = 'layers' | 'resin' | 'titan' | 'eclipse' | 'dunes' | 'malachite' | 'marble' | 'velvet' | 'lava' | 'vinyl';
export type Palette = PhonePalette | DesktopPalette;
export type DesktopPalette = 'atlas' | 'nothing' | 'glass' | 'blueprint' | 'terminal' | 'concrete' | 'carbon' | 'clay' | 'sumi' | 'toon' | 'hideout' | 'horizon' | 'abyss' | 'rain' | 'polar' | 'caliber';

/** Палитры в порядке показа в настройках. */
export const PALETTES: readonly DesktopPalette[] = [
  'atlas',
  'nothing',
  'glass',
  'blueprint',
  'terminal',
  'concrete',
  'carbon',
  'clay',
  'sumi',
  'toon',
  'hideout',
  'horizon',
  'abyss',
  'rain',
  'polar',
  'caliber',
];

/** Полный набор пользовательских настроек. */
export interface SettingsValues {
  theme: ThemePreference;
  palette: Palette;
  locale: LocaleCode;
  sidebar_collapsed: boolean;
  reduce_motion: boolean;
  telemetry_enabled: boolean;
  /** Проверять обновления автоматически при запуске. */
  auto_update_check: boolean;
  /** Версия, для которой уже показано окно «Что нового» (пусто — не показано). */
  whats_new_seen: string;
  /** Пресеты прогрева пользователя; пустой список — стандартные. */
  heat_presets: HeatPresetValue[];
  /** Тонкая настройка тем: только отличия от стандартного вида. */
  theme_effects: ThemeEffectsMap;
  /** Закрытие окна при включённом доступе с телефона. */
  close_action: 'ask' | 'tray' | 'quit';
}

/** Качество живых сцен: само упрощается, всегда облегчённое или полное. */
export type EffectQuality = 'auto' | 'eco' | 'max';

/** Отличия темы от стандартного вида; проценты — яркость, плотность карточек, скорость. */
export interface ThemeEffects {
  scene?: boolean;
  motion?: boolean;
  cursor?: boolean;
  cards?: boolean;
  transitions?: boolean;
  extras?: boolean;
  frost?: boolean;
  brightness?: number;
  panel?: number;
  speed?: number;
  quality?: EffectQuality;
}

export type ThemeEffectsMap = Partial<Record<Palette, ThemeEffects>>;

/** Пресет прогрева в настройках ядра. */
export interface HeatPresetValue {
  material: string;
  nozzle: number;
  bed: number;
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

/** Списано по AMS с одной катушки за период (`/meta/ams-usage`). */
export interface SpoolUsage {
  spool_id: string;
  spent_g: number;
}

/** Ответ журнала событий. */
export interface EventsResponse {
  total: number;
  items: AppEvent[];
}

/** Значения по умолчанию, синхронные с `pp_domain::Settings::default`. */
export const DEFAULT_SETTINGS: SettingsValues = {
  theme: 'system',
  palette: 'atlas',
  locale: 'ru',
  sidebar_collapsed: false,
  reduce_motion: false,
  telemetry_enabled: false,
  auto_update_check: true,
  whats_new_seen: '',
  heat_presets: [],
  theme_effects: {},
  close_action: 'ask',
};

/** Ключи настроек, которые ядро принимает в PATCH. */
export const SETTINGS_KEYS: readonly (keyof SettingsValues)[] = [
  'theme',
  'palette',
  'locale',
  'sidebar_collapsed',
  'reduce_motion',
  'telemetry_enabled',
  'auto_update_check',
  'whats_new_seen',
  'heat_presets',
  'theme_effects',
  'close_action',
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

// --- Рабочее пространство главной страницы ---

/** Тип виджета (закрытый список ядра). */
export type WidgetKind =
  | 'stock_summary'
  | 'spool_detail'
  | 'low_stock'
  | 'material_breakdown'
  | 'quick_actions'
  | 'fleet'
  | 'active_jobs'
  | 'filament_usage'
  | 'attention'
  | 'print_history'
  | 'printer_job'
  | 'printer_temperatures'
  | 'printer_ams'
  | 'printer_camera'
  | 'printer_chart'
  | 'printer_controls'
  | 'printer_fans'
  | 'printer_lights'
  | 'printer_presets'
  | 'printer_macros'
  | 'printer_info';

/** Все типы виджетов в порядке библиотеки. */
export const WIDGET_KINDS: readonly WidgetKind[] = [
  'stock_summary',
  'spool_detail',
  'low_stock',
  'material_breakdown',
  'quick_actions',
  'fleet',
  'active_jobs',
  'filament_usage',
  'attention',
  'print_history',
  'printer_job',
  'printer_temperatures',
  'printer_ams',
  'printer_camera',
  'printer_chart',
  'printer_controls',
  'printer_fans',
  'printer_lights',
  'printer_presets',
  'printer_macros',
  'printer_info',
];

/** Виджет показывает данные конкретного принтера. */
export function isPrinterKind(kind: WidgetKind): boolean {
  return kind.startsWith('printer_');
}

/** Допустимые шаги джойстика, мм: совпадают с `pp_domain::JOG_STEPS_MM`. */
export const JOG_STEPS_MM: readonly number[] = [1, 5, 10, 25, 50];

/** Единица измерения порога «заканчивающихся материалов». */
export type ThresholdUnit = 'percent' | 'grams';

/** Порог, ниже которого катушка считается заканчивающейся. */
export interface LowStockThreshold {
  value: number;
  unit: ThresholdUnit;
}

/** Индивидуальные настройки экземпляра виджета. */
export interface WidgetSettings {
  spool_id?: string;
  threshold?: LowStockThreshold;
  printer_id?: string;
  series?: string[];
  jog_step?: number;
}

/** Экземпляр виджета на сетке. */
export interface WidgetInstance {
  id: string;
  kind: WidgetKind;
  column: number;
  row: number;
  width: number;
  height: number;
  hidden: boolean;
  settings: WidgetSettings;
}

/** Профиль рабочего пространства. */
export interface DashboardProfile {
  id: string;
  name: string;
  position: number;
  widgets: WidgetInstance[];
}

/** Раскладка, которую ядро принимает на сохранение. */
export interface DashboardLayoutInput {
  active_profile_id: string;
  profiles: DashboardProfile[];
}

/** Допустимые размеры типа виджета (единицы сетки). */
export interface WidgetKindInfo {
  kind: WidgetKind;
  min_width: number;
  min_height: number;
  max_width: number;
  max_height: number;
  default_width: number;
  default_height: number;
}

/** Ответ ядра с раскладкой и метаданными библиотеки. */
export interface DashboardView extends DashboardLayoutInput {
  kinds: WidgetKindInfo[];
}

/** Размеры по умолчанию: совпадают с `pp_domain::WidgetKind::limits`. */
export const DEFAULT_KIND_LIMITS: Record<WidgetKind, WidgetKindInfo> = {
  stock_summary: {
    kind: 'stock_summary',
    min_width: 4,
    min_height: 3,
    max_width: 9,
    max_height: 4,
    default_width: 4,
    default_height: 3,
  },
  spool_detail: {
    kind: 'spool_detail',
    min_width: 3,
    min_height: 3,
    max_width: 6,
    max_height: 6,
    default_width: 4,
    default_height: 3,
  },
  low_stock: {
    kind: 'low_stock',
    min_width: 4,
    min_height: 3,
    max_width: 8,
    max_height: 6,
    default_width: 4,
    default_height: 3,
  },
  material_breakdown: {
    kind: 'material_breakdown',
    min_width: 4,
    min_height: 3,
    max_width: 8,
    max_height: 6,
    default_width: 4,
    default_height: 3,
  },
  quick_actions: {
    kind: 'quick_actions',
    min_width: 3,
    min_height: 2,
    max_width: 6,
    max_height: 3,
    default_width: 4,
    default_height: 2,
  },
  fleet: {
    kind: 'fleet',
    min_width: 4,
    min_height: 3,
    max_width: 12,
    max_height: 8,
    default_width: 6,
    default_height: 4,
  },
  active_jobs: {
    kind: 'active_jobs',
    min_width: 4,
    min_height: 2,
    max_width: 12,
    max_height: 6,
    default_width: 6,
    default_height: 3,
  },
  filament_usage: {
    kind: 'filament_usage',
    min_width: 4,
    min_height: 3,
    max_width: 8,
    max_height: 6,
    default_width: 4,
    default_height: 3,
  },
  print_history: {
    kind: 'print_history',
    min_width: 4,
    min_height: 3,
    max_width: 8,
    max_height: 6,
    default_width: 4,
    default_height: 3,
  },
  attention: {
    kind: 'attention',
    min_width: 4,
    min_height: 2,
    max_width: 8,
    max_height: 6,
    default_width: 4,
    default_height: 3,
  },
  printer_job: {
    kind: 'printer_job',
    min_width: 4,
    min_height: 3,
    max_width: 12,
    max_height: 6,
    default_width: 7,
    default_height: 3,
  },
  printer_temperatures: {
    kind: 'printer_temperatures',
    min_width: 3,
    min_height: 4,
    max_width: 8,
    max_height: 6,
    default_width: 4,
    default_height: 4,
  },
  printer_ams: {
    kind: 'printer_ams',
    min_width: 3,
    min_height: 2,
    max_width: 8,
    max_height: 7,
    default_width: 5,
    default_height: 3,
  },
  printer_camera: {
    kind: 'printer_camera',
    min_width: 3,
    min_height: 2,
    max_width: 8,
    max_height: 7,
    default_width: 6,
    default_height: 4,
  },
  printer_chart: {
    kind: 'printer_chart',
    min_width: 4,
    min_height: 3,
    max_width: 12,
    max_height: 7,
    default_width: 6,
    default_height: 4,
  },
  printer_controls: {
    kind: 'printer_controls',
    min_width: 3,
    min_height: 6,
    max_width: 8,
    max_height: 7,
    default_width: 5,
    default_height: 6,
  },
  printer_fans: {
    kind: 'printer_fans',
    min_width: 3,
    min_height: 3,
    max_width: 8,
    max_height: 6,
    default_width: 4,
    default_height: 3,
  },
  printer_lights: {
    kind: 'printer_lights',
    min_width: 3,
    min_height: 2,
    max_width: 6,
    max_height: 4,
    default_width: 4,
    default_height: 2,
  },
  printer_presets: {
    kind: 'printer_presets',
    min_width: 3,
    min_height: 3,
    max_width: 8,
    max_height: 6,
    default_width: 4,
    default_height: 3,
  },
  printer_macros: {
    kind: 'printer_macros',
    min_width: 3,
    min_height: 2,
    max_width: 8,
    max_height: 6,
    default_width: 4,
    default_height: 3,
  },
  printer_info: {
    kind: 'printer_info',
    min_width: 3,
    min_height: 4,
    max_width: 8,
    max_height: 6,
    default_width: 3,
    default_height: 4,
  },
};

/** Число колонок рабочей сетки: совпадает с `pp_domain::GRID_COLUMNS`. */
export const GRID_COLUMNS = 12;

/** Максимальное число строк рабочей сетки. */
export const GRID_MAX_ROWS = 48;

/** Порог «заканчивающихся материалов» по умолчанию: 20 %. */
export const DEFAULT_LOW_STOCK_THRESHOLD: LowStockThreshold = {
  value: 20,
  unit: 'percent',
};

