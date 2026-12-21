/** Подписи и форматирование для экранов принтеров. */

import type { PrinterSnapshot, PrinterWidgetKind } from '$lib/api/printers';
import { t, type TranslationKey } from '$lib/i18n';

const STATE_KEYS: Record<string, TranslationKey> = {
  IDLE: 'printers.state_idle',
  RUNNING: 'printers.state_running',
  PREPARE: 'printers.state_prepare',
  PAUSE: 'printers.state_pause',
  FINISH: 'printers.state_finish',
  FAILED: 'printers.state_failed',
  CANCELLED: 'printers.state_cancelled',
};

/** Подпись состояния печати; неизвестное состояние показывается как есть. */
export function stateLabel(state: string | null): string {
  if (!state) return '—';
  const key = STATE_KEYS[state.toUpperCase()];
  return key ? t(key) : state;
}

/** Температура с единицей либо прочерк. */
export function temperature(value: number | null): string {
  return value === null || !Number.isFinite(value) ? '—' : `${Math.round(value)} °C`;
}

/** Процент либо прочерк. */
export function percent(value: number | null): string {
  return value === null || !Number.isFinite(value) ? '—' : `${Math.round(value)} %`;
}

/** Длительность в часах и минутах. */
export function duration(minutes: number | null): string {
  if (minutes === null || !Number.isFinite(minutes) || minutes < 0) return '—';
  const hours = Math.floor(minutes / 60);
  const rest = Math.round(minutes % 60);
  return hours > 0 ? `${hours}${t('unit.hour')} ${rest}${t('unit.minute')}` : `${rest}${t('unit.minute')}`;
}

/** Подпись способа подключения. */
export function connectionLabel(snapshot: PrinterSnapshot): string {
  const connection = snapshot.printer.connection;
  if (connection.type === 'cloud') return t('printers.connection_bambu_cloud');
  return connection.protocol === 'klipper'
    ? t('printers.connection_klipper')
    : t('printers.connection_bambu_lan');
}

/** Почему данные принтера сейчас не живые; пусто — связь есть. */
export function linkProblem(snapshot: PrinterSnapshot, online = true): string {
  if (!online) return t('printers.stale');
  if (snapshot.connection === 'authentication_required') return t('printers.link.auth');
  if (snapshot.connection === 'connecting') return t('printers.link.connecting');
  if (snapshot.connection === 'disconnected') return t('printers.link.lost');
  return snapshot.stale ? t('printers.stale') : '';
}

/** Подпись стадии прошивки; неизвестная стадия показывается кодом. */
export function stageLabel(stage: number | null | undefined): string {
  if (typeof stage !== 'number') return '';
  const key = `printers.stage.${stage}` as TranslationKey;
  const label = t(key);
  return label === key ? '' : label;
}

/** Подпись вентилятора: известные id — через i18n, иначе имя из прошивки. */
export function fanLabel(fan: { id: string; name?: string | null }): string {
  const known: Record<string, TranslationKey> = {
    part: 'printers.fan.part',
    auxiliary: 'printers.fan.auxiliary',
    chamber: 'printers.fan.chamber',
    heatbreak: 'printers.fan.heatbreak',
    fan: 'printers.fan.part',
  };
  const key = known[fan.id];
  return key ? t(key) : (fan.name ?? fan.id);
}

/** Подпись температурного датчика. */
export function sensorLabel(sensor: { id: string; name?: string | null }): string {
  if (sensor.name) return sensor.name;
  if (sensor.id === 'chamber') return t('printers.chamber');
  if (sensor.id.startsWith('ams.')) {
    return `${t('printers.ams_short')} ${Number.parseInt(sensor.id.slice(4), 10) + 1}`;
  }
  return sensor.id;
}

/** Подпись узла подсветки. */
export function lightLabel(node: string): string {
  const known: Record<string, TranslationKey> = {
    chamber_light: 'printers.light.chamber',
    chamber_light2: 'printers.light.chamber2',
    work_light: 'printers.light.work',
  };
  const key = known[node];
  // У Klipper узел — полное имя объекта: «led LED0».
  return key ? t(key) : node.replace(/^(led|neopixel|dotstar|pca\d+|output_pin) /, '');
}

/** ETA по остатку: «≈ 14:35». */
export function etaTime(minutes: number | null): string {
  if (minutes === null || !Number.isFinite(minutes) || minutes <= 0) return '—';
  const at = new Date(Date.now() + minutes * 60_000);
  return `≈ ${at.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' })}`;
}

/** Сообщение о причине недоступности камеры. */
export function cameraMessage(snapshot: PrinterSnapshot): string {
  const mode = snapshot.capabilities.camera_mode;
  if (mode === 'rtsp') return t('printers.camera_rtsp');
  if (mode === 'cloud_via_lan') return t('printers.camera_cloud_loading');
  if (mode === 'local') return t('printers.camera_offline');
  return t('printers.camera_unavailable');
}

/** Печатает ли принтер прямо сейчас (для блокировки движений). */
export function isPrinting(snapshot: PrinterSnapshot | undefined): boolean {
  const state = snapshot?.telemetry.state;
  return state === 'RUNNING' || state === 'PREPARE' || state === 'PAUSE';
}

/** Разрешены ли команды парковки и перемещения. */
export function canJog(snapshot: PrinterSnapshot | undefined): boolean {
  if (!snapshot?.capabilities.jog) return false;
  return !isPrinting(snapshot) && snapshot.connection === 'connected';
}

/** Код Bambu «MQTT command verification failed» (HMS 0500-0500-0001-0007). */
export const COMMAND_VERIFICATION_FAILED = 0x10007;

/**
 * Принтер отклонил управляющую команду: прошивка Bambu с проверкой подписи
 * принимает команды сторонних программ только в режиме LAN + Developer Mode.
 */
export function commandsRejected(snapshot: PrinterSnapshot | undefined): boolean {
  const telemetry = snapshot?.telemetry;
  if (!telemetry) return false;
  return (
    telemetry.print_error === COMMAND_VERIFICATION_FAILED ||
    (telemetry.hms_codes ?? []).includes(COMMAND_VERIFICATION_FAILED)
  );
}

/** Есть ли данные для управления печатью. */
export function canControl(snapshot: PrinterSnapshot | undefined): boolean {
  return Boolean(snapshot?.capabilities.controls) && snapshot?.connection === 'connected';
}

/** Разбивает прогресс на сегменты индикатора. */
export function segments(value: number | null, count = 20): boolean[] {
  const filled = value === null ? 0 : Math.round((Math.min(100, Math.max(0, value)) / 100) * count);
  return Array.from({ length: count }, (_, index) => index < filled);
}

/** Контрастный цвет текста для плашки цвета катушки. */
export function inkFor(hex: string | null): string {
  if (!hex || !/^#[0-9a-f]{6}$/i.test(hex)) return 'var(--pp-ink)';
  const value = Number.parseInt(hex.slice(1), 16);
  const r = (value >> 16) & 0xff;
  const g = (value >> 8) & 0xff;
  const b = value & 0xff;
  const luminance = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
  return luminance > 0.55 ? '#0a0a0a' : '#ffffff';
}

/** Показывать ли виджет для этого снимка. */
export function widgetAvailable(kind: PrinterWidgetKind, snapshot: PrinterSnapshot): boolean {
  switch (kind) {
    case 'ams':
      return Boolean(snapshot.telemetry.ams);
    case 'camera':
      return snapshot.capabilities.camera && snapshot.connection === 'connected';
    case 'fans':
      return (snapshot.telemetry.fans?.length ?? 0) > 0;
    case 'lights':
      return (snapshot.telemetry.lights?.length ?? 0) > 0;
    case 'macros':
      // Встроенные сценарии есть у любого принтера с управлением.
      return snapshot.capabilities.macros.length > 0 || snapshot.capabilities.controls;
    default:
      return true;
  }
}

/** Значение поля для паспорта принтера. */
export function printerAddress(snapshot: PrinterSnapshot): string {
  const connection = snapshot.printer.connection;
  if (connection.type === 'cloud') return connection.account_id.split(':')[1] ?? '—';
  return connection.port ? `${connection.address}:${connection.port}` : connection.address;
}

/** Коды моделей из SSDP-объявлений Bambu Lab → названия. */
const BAMBU_MODELS: Record<string, string> = {
  'BL-P001': 'X1 Carbon',
  'BL-P002': 'X1',
  C13: 'X1E',
  C11: 'P1P',
  C12: 'P1S',
  N7: 'P2S',
  N1: 'A1 mini',
  N2S: 'A1',
  O1D: 'H2D',
  O1S: 'H2S',
};

/** Название модели по коду; неизвестный код возвращается как есть. */
export function bambuModelName(code: string): string {
  return BAMBU_MODELS[code.trim().toUpperCase()] ?? code;
}
