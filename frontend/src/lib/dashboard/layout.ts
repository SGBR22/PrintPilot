/**
 * Модель рабочего пространства главной страницы.
 *
 * Все операции чистые: получают состояние, возвращают новое. Поэтому режим
 * редактирования может работать с черновиком, а отмена — просто вернуть
 * сохранённый снимок, не разбирая «что именно изменилось».
 */

import { DEFAULT_KIND_LIMITS, DEFAULT_LOW_STOCK_THRESHOLD, WIDGET_KINDS } from '$lib/api/types';
import type {
  DashboardLayoutInput,
  DashboardProfile,
  DashboardView,
  WidgetInstance,
  WidgetKind,
  WidgetKindInfo,
  WidgetSettings,
} from '$lib/api/types';
import {
  applyRect,
  boardRowCount,
  findFreeSlot,
  resolveLayout,
  toPlaced,
  type GridRect,
} from './grid';

/** Сколько профилей допускает ядро. */
export const MAX_PROFILES = 12;

/** Сколько виджетов допускает один профиль. */
export const MAX_WIDGETS = 24;

/** Ограничение длины имени профиля. */
export const PROFILE_NAME_MAX_CHARS = 40;

/** Размеры виджетов по типу. */
export type KindLimitsMap = Record<WidgetKind, WidgetKindInfo>;

/** Состояние раскладки без метаданных библиотеки. */
export interface WorkspaceState {
  activeProfileId: string;
  profiles: DashboardProfile[];
}

/** Генератор идентификаторов: в тестах подменяется детерминированным. */
export type IdFactory = () => string;

/** Размеры: серверные значения перекрывают встроенные. */
export function limitsMap(kinds: readonly WidgetKindInfo[] = []): KindLimitsMap {
  const map: KindLimitsMap = { ...DEFAULT_KIND_LIMITS };
  for (const info of kinds) {
    map[info.kind] = info;
  }
  return map;
}

/** Новый экземпляр виджета с настройками по умолчанию. */
export function createWidget(
  kind: WidgetKind,
  limits: KindLimitsMap,
  newId: IdFactory,
  placement?: { column: number; row: number },
): WidgetInstance {
  const info = limits[kind];
  return {
    id: newId(),
    kind,
    column: placement?.column ?? 0,
    row: placement?.row ?? 0,
    width: info.default_width,
    height: info.default_height,
    hidden: false,
    settings:
      kind === 'low_stock'
        ? { threshold: { ...DEFAULT_LOW_STOCK_THRESHOLD } }
        : kind === 'printer_controls'
          ? { jog_step: 10 }
          : {},
  };
}

/** Стандартный набор профиля: только складские виджеты. */
const DEFAULT_KIND_ORDER: readonly WidgetKind[] = [
  'stock_summary',
  'material_breakdown',
  'low_stock',
  'quick_actions',
  'spool_detail',
];

/**
 * Стандартный набор виджетов профиля.
 *
 * Компоновка повторяет `pp_domain::default_widgets`: сводка, распределение
 * и заканчивающиеся материалы в первом ряду, быстрые действия и катушка —
 * во втором.
 */
export function defaultWidgets(limits: KindLimitsMap, newId: IdFactory): WidgetInstance[] {
  const placement: Partial<Record<WidgetKind, { column: number; row: number }>> = {
    stock_summary: { column: 0, row: 0 },
    material_breakdown: { column: 4, row: 0 },
    low_stock: { column: 8, row: 0 },
    quick_actions: { column: 0, row: 3 },
    spool_detail: { column: 4, row: 3 },
  };
  return DEFAULT_KIND_ORDER.map((kind) =>
    createWidget(kind, limits, newId, placement[kind]),
  );
}

/** Новый профиль со стандартной компоновкой. */
export function createProfile(
  name: string,
  position: number,
  limits: KindLimitsMap,
  newId: IdFactory,
): DashboardProfile {
  return {
    id: newId(),
    name,
    position,
    widgets: defaultWidgets(limits, newId),
  };
}

/** Рабочее пространство по умолчанию: один профиль. */
export function defaultState(limits: KindLimitsMap, newId: IdFactory): WorkspaceState {
  const profile = createProfile('', 0, limits, newId);
  return { activeProfileId: profile.id, profiles: [profile] };
}

/** Состояние из ответа ядра. */
export function fromView(view: DashboardView): WorkspaceState {
  return {
    activeProfileId: view.active_profile_id,
    profiles: view.profiles.map((profile) => ({
      ...profile,
      widgets: profile.widgets.map((widget) => ({
        ...widget,
        settings: { ...widget.settings },
      })),
    })),
  };
}

/** Тело запроса на сохранение: метаданные библиотеки не отправляются. */
export function toInput(state: WorkspaceState): DashboardLayoutInput {
  return {
    active_profile_id: state.activeProfileId,
    profiles: state.profiles,
  };
}

/** Активный профиль. */
export function activeProfile(state: WorkspaceState): DashboardProfile | undefined {
  return state.profiles.find((profile) => profile.id === state.activeProfileId);
}

/** Копия состояния: черновик режима редактирования. */
export function cloneState(state: WorkspaceState): WorkspaceState {
  return {
    activeProfileId: state.activeProfileId,
    profiles: state.profiles.map((profile) => ({
      ...profile,
      widgets: profile.widgets.map((widget) => ({
        ...widget,
        settings: {
          ...widget.settings,
          threshold: widget.settings.threshold ? { ...widget.settings.threshold } : undefined,
        },
      })),
    })),
  };
}

/** Отображаемое имя профиля: пустое имя — стандартное на языке интерфейса. */
export function profileName(profile: DashboardProfile, fallback: string): string {
  const name = profile.name.trim();
  return name === '' ? fallback : name;
}

function replaceProfile(
  state: WorkspaceState,
  profileId: string,
  update: (profile: DashboardProfile) => DashboardProfile,
): WorkspaceState {
  return {
    ...state,
    profiles: state.profiles.map((profile) =>
      profile.id === profileId ? update(profile) : profile,
    ),
  };
}

/** Изменяет виджеты активного профиля. */
export function withWidgets(
  state: WorkspaceState,
  widgets: WidgetInstance[],
): WorkspaceState {
  return replaceProfile(state, state.activeProfileId, (profile) => ({ ...profile, widgets }));
}

/**
 * Добавляет экземпляр виджета в активный профиль.
 *
 * Возвращает `null`, если достигнут предел количества или место не найдено.
 */
export function addWidget(
  state: WorkspaceState,
  kind: WidgetKind,
  limits: KindLimitsMap,
  newId: IdFactory,
): { state: WorkspaceState; widgetId: string } | null {
  const profile = activeProfile(state);
  if (!profile || profile.widgets.length >= MAX_WIDGETS) return null;

  const info = limits[kind];
  const slot = findFreeSlot(toPlaced(profile.widgets), info.default_width, info.default_height);
  const widget = createWidget(kind, limits, newId, slot);
  const candidates = [...profile.widgets, widget];
  const resolved = resolveLayout(toPlaced(candidates), widget.id);
  if (!resolved) return null;

  const widgets = candidates.map((item) => {
    const next = resolved.find((entry) => entry.id === item.id);
    return next ? { ...item, column: next.column, row: next.row } : item;
  });
  return {
    state: withWidgets(state, widgets),
    widgetId: widget.id,
  };
}

/** Удаляет экземпляр виджета. */
export function removeWidget(state: WorkspaceState, widgetId: string): WorkspaceState {
  const profile = activeProfile(state);
  if (!profile) return state;
  return withWidgets(
    state,
    profile.widgets.filter((widget) => widget.id !== widgetId),
  );
}

/** Показывает или скрывает виджет. Скрытый виджет не занимает место. */
export function setHidden(
  state: WorkspaceState,
  widgetId: string,
  hidden: boolean,
): WorkspaceState {
  const profile = activeProfile(state);
  const widget = profile?.widgets.find((item) => item.id === widgetId);
  if (!profile || !widget) return state;

  const updated = profile.widgets.map((item) =>
    item.id === widgetId ? { ...item, hidden } : item,
  );
  if (hidden) return withWidgets(state, updated);

  // При показе виджет мог остаться на месте, которое уже занято: он встаёт
  // в свою область, а соседи сдвигаются вниз.
  const resolved = resolveLayout(toPlaced(updated), widgetId);
  if (!resolved) return state;
  const widgets = updated.map((item) => {
    const next = resolved.find((entry) => entry.id === item.id);
    return next ? { ...item, column: next.column, row: next.row } : item;
  });
  return withWidgets(state, widgets);
}

/** Обновляет индивидуальные настройки виджета. */
export function updateWidgetSettings(
  state: WorkspaceState,
  widgetId: string,
  settings: WidgetSettings,
): WorkspaceState {
  const profile = activeProfile(state);
  if (!profile) return state;
  return withWidgets(
    state,
    profile.widgets.map((widget) =>
      widget.id === widgetId ? { ...widget, settings: { ...settings } } : widget,
    ),
  );
}

/** Перемещает или растягивает виджет; `null` — если раскладка не помещается. */
export function applyWidgetRect(
  state: WorkspaceState,
  widgetId: string,
  rect: GridRect,
  limits: KindLimitsMap,
): WorkspaceState | null {
  const profile = activeProfile(state);
  const widget = profile?.widgets.find((item) => item.id === widgetId);
  if (!profile || !widget) return null;
  const next = applyRect(profile.widgets, widgetId, rect, limits[widget.kind]);
  if (!next) return null;
  return withWidgets(state, next);
}

/** Создаёт профиль; `null` — если достигнут предел. */
export function createNewProfile(
  state: WorkspaceState,
  name: string,
  limits: KindLimitsMap,
  newId: IdFactory,
): WorkspaceState | null {
  if (state.profiles.length >= MAX_PROFILES) return null;
  const trimmed = name.trim().slice(0, PROFILE_NAME_MAX_CHARS);
  const profile = createProfile(trimmed, state.profiles.length, limits, newId);
  return {
    activeProfileId: profile.id,
    profiles: [...state.profiles, profile],
  };
}

/** Переименовывает профиль; `null` — если имя недопустимо. */
export function renameProfile(
  state: WorkspaceState,
  profileId: string,
  name: string,
): WorkspaceState | null {
  const trimmed = name.trim();
  if (trimmed.length > PROFILE_NAME_MAX_CHARS) return null;
  if (!state.profiles.some((profile) => profile.id === profileId)) return null;
  return replaceProfile(state, profileId, (profile) => ({ ...profile, name: trimmed }));
}

/** Удаляет профиль; последний профиль удалить нельзя. */
export function deleteProfile(state: WorkspaceState, profileId: string): WorkspaceState | null {
  if (state.profiles.length <= 1) return null;
  const remaining = state.profiles.filter((profile) => profile.id !== profileId);
  // Ничего не удалили или удалили всё (повреждённые идентификаторы) — отказ.
  const fallback = remaining[0];
  if (!fallback || remaining.length === state.profiles.length) return null;

  const activeProfileId =
    state.activeProfileId === profileId ? fallback.id : state.activeProfileId;
  return {
    activeProfileId,
    profiles: remaining.map((profile, index) => ({ ...profile, position: index })),
  };
}

/** Переключает активный профиль. */
export function selectProfile(state: WorkspaceState, profileId: string): WorkspaceState {
  if (!state.profiles.some((profile) => profile.id === profileId)) return state;
  return { ...state, activeProfileId: profileId };
}

/** Возвращает активному профилю стандартную компоновку. */
export function resetProfile(
  state: WorkspaceState,
  limits: KindLimitsMap,
  newId: IdFactory,
): WorkspaceState {
  return withWidgets(state, defaultWidgets(limits, newId));
}

/** Сколько экземпляров указанного типа уже на странице. */
export function countWidgets(state: WorkspaceState, kind: WidgetKind): number {
  return activeProfile(state)?.widgets.filter((widget) => widget.kind === kind).length ?? 0;
}

/** Сколько строк занимает рабочий стол: по нему считается высота области. */
export function rowCount(state: WorkspaceState): number {
  const profile = activeProfile(state);
  if (!profile) return 6;
  return boardRowCount(toPlaced(profile.widgets));
}
