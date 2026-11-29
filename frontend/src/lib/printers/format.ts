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
    case 'macros':
      return snapshot.capabilities.macros.length > 0;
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
