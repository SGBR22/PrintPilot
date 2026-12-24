/**
 * Реестр виджетов главной страницы.
 *
 * Тип виджета, его подписи и размеры описаны в одном месте: библиотека,
 * рабочая сетка и панель настроек читают отсюда, поэтому новый виджет
 * подключается добавлением записи, а не правкой механизма страницы.
 *
 * Размеры дополнительно приходят от ядра (`kinds` в ответе раскладки):
 * серверные границы важнее локальных, потому что именно они проверяются
 * при сохранении.
 */

import type { WidgetKind } from '$lib/api/types';
import { WIDGET_KINDS } from '$lib/api/types';
import type { TranslationKey } from '$lib/i18n';

/** Описание типа виджета для библиотеки. */
export interface WidgetDefinition {
  kind: WidgetKind;
  /** Техническая подпись в шапке виджета: короткая и одинаково читаемая. */
  code: string;
  /** Порядковый номер типа в «приборной» шапке: 01…05. */
  index: string;
  /** Ключ заголовка. */
  titleKey: TranslationKey;
  /** Ключ краткого описания. */
  descriptionKey: TranslationKey;
}

/** Технические подписи: моно-капс, как в остальном интерфейсе. */
const CODES: Record<WidgetKind, string> = {
  stock_summary: 'STOCK',
  spool_detail: 'SPOOL',
  low_stock: 'LOW',
  material_breakdown: 'SPLIT',
  quick_actions: 'ACTIONS',
  fleet: 'FLEET',
  active_jobs: 'JOBS',
  filament_usage: 'USAGE',
  attention: 'ALERT',
  print_history: 'HISTORY',
  printer_job: 'PJOB',
  printer_temperatures: 'PTEMP',
  printer_ams: 'PAMS',
  printer_camera: 'PCAM',
  printer_chart: 'PCHART',
  printer_controls: 'PCTRL',
  printer_fans: 'PFAN',
  printer_lights: 'PLIGHT',
  printer_presets: 'PHEAT',
  printer_macros: 'PMACRO',
  printer_info: 'PINFO',
};

/** Библиотека доступных виджетов в порядке отображения. */
export const WIDGET_LIBRARY: readonly WidgetDefinition[] = WIDGET_KINDS.map((kind, position) => ({
  kind,
  code: CODES[kind],
  index: String(position + 1).padStart(2, '0'),
  titleKey: `dashboard.kind.${kind}.title` as TranslationKey,
  descriptionKey: `dashboard.kind.${kind}.description` as TranslationKey,
}));

/** Описание типа по идентификатору. */
export function definitionFor(kind: WidgetKind): WidgetDefinition {
  const found = WIDGET_LIBRARY.find((entry) => entry.kind === kind);
  if (found) return found;
  // Неизвестный тип не должен ломать страницу: показываем нейтральную подпись.
  return {
    kind,
    code: 'WIDGET',
    index: '--',
    titleKey: 'dashboard.widget.empty' as TranslationKey,
    descriptionKey: 'dashboard.widget.empty' as TranslationKey,
  };
}
