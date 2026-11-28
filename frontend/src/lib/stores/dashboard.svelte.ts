/**
 * Состояние рабочего пространства главной страницы.
 *
 * Источник истины — SQLite на стороне ядра: раскладка сохраняется целиком по
 * кнопке «Сохранить», а не на каждом движении мыши. Пока пользователь
 * в режиме редактирования, изменения копятся в черновике (`snapshot`);
 * «Отмена» просто возвращает сохранённое состояние.
 *
 * Изменения вне режима редактирования (добавление виджета, переключение
 * профиля) сохраняются сразу: это явные действия, и пользователь ждёт
 * немедленного результата.
 */

import { getDashboardLayout, resetDashboardLayout, saveDashboardLayout } from '$lib/api/client';
import { errorMessage } from '$lib/api/errors';
import { DEFAULT_KIND_LIMITS } from '$lib/api/types';
import type { DashboardProfile, DashboardView, WidgetKind, WidgetSettings } from '$lib/api/types';
import type { GridRect } from '$lib/dashboard/grid';
import {
  activeProfile,
  addWidget as addWidgetTo,
  applyWidgetRect,
  cloneState,
  createNewProfile,
  deleteProfile as deleteProfileFrom,
  fromView,
  limitsMap,
  removeWidget as removeWidgetFrom,
  renameProfile as renameProfileIn,
  resetProfile,
  selectProfile as selectProfileIn,
  setHidden,
  toInput,
  updateWidgetSettings as updateSettingsIn,
  type KindLimitsMap,
  type WorkspaceState,
} from '$lib/dashboard/layout';

export type DashboardStatus = 'idle' | 'loading' | 'ready' | 'error';

const EMPTY_STATE: WorkspaceState = { activeProfileId: '', profiles: [] };

export const dashboardState = $state({
  state: EMPTY_STATE as WorkspaceState,
  kinds: [] as DashboardView['kinds'],
  limits: { ...DEFAULT_KIND_LIMITS } as KindLimitsMap,
  status: 'idle' as DashboardStatus,
  loaded: false,
  error: null as string | null,
  /** Черновик режима редактирования; `null` — режим выключен. */
  snapshot: null as WorkspaceState | null,
  saving: false,
  saveError: null as string | null,
});

function newId(): string {
  return crypto.randomUUID();
}

function commitView(view: DashboardView): void {
  dashboardState.state = fromView(view);
  dashboardState.kinds = view.kinds;
  dashboardState.limits = limitsMap(view.kinds);
  dashboardState.status = 'ready';
  dashboardState.loaded = true;
  dashboardState.error = null;
}

/** Загружает раскладку при входе на главную страницу. */
export async function loadDashboard(): Promise<void> {
  if (dashboardState.status === 'loading') return;
  dashboardState.status = 'loading';
  try {
    commitView(await getDashboardLayout());
  } catch (error) {
    dashboardState.status = 'error';
    dashboardState.error = errorMessage(error);
  }
}

/** Включён ли режим редактирования. */
export function isEditing(): boolean {
  return dashboardState.snapshot !== null;
}

/** Раскладка, которую нужно показать: черновик или сохранённая. */
export function currentState(): WorkspaceState {
  return dashboardState.snapshot ?? dashboardState.state;
}

/** Активный профиль текущей раскладки. */
export function currentProfile(): DashboardProfile | undefined {
  return activeProfile(currentState());
}

/** Включает режим редактирования и запоминает снимок для отмены. */
export function beginEdit(): void {
  if (dashboardState.snapshot) return;
  dashboardState.snapshot = cloneState(dashboardState.state);
  dashboardState.saveError = null;
}

/** Отменяет все изменения режима редактирования. */
export function cancelEdit(): void {
  const snapshot = dashboardState.snapshot;
  if (!snapshot) return;
  dashboardState.state = snapshot;
  dashboardState.snapshot = null;
  dashboardState.saveError = null;
}

/** Сохраняет черновик целиком. */
export async function saveEdit(): Promise<boolean> {
  const draft = dashboardState.snapshot;
  if (!draft) return false;

  dashboardState.saving = true;
  try {
    commitView(await saveDashboardLayout(toInput(draft)));
    dashboardState.snapshot = null;
    dashboardState.saveError = null;
    return true;
  } catch (error) {
    dashboardState.saveError = errorMessage(error);
    return false;
  } finally {
    dashboardState.saving = false;
  }
}

/** Отправляет раскладку на сохранение; при ошибке возвращает прежнюю. */
async function persist(next: WorkspaceState, previous: WorkspaceState): Promise<boolean> {
  dashboardState.saving = true;
  try {
    commitView(await saveDashboardLayout(toInput(next)));
    dashboardState.saveError = null;
    return true;
  } catch (error) {
    dashboardState.state = previous;
    dashboardState.saveError = errorMessage(error);
    return false;
  } finally {
    dashboardState.saving = false;
  }
}

/**
 * Применяет изменение к активной раскладке.
 *
 * В режиме редактирования правится черновик, иначе — сохранённое состояние
 * с немедленной записью. `null` от операции означает «недопустимо»; тогда
 * состояние остаётся прежним.
 */
function mutate(update: (state: WorkspaceState) => WorkspaceState | null): boolean {
  const base = currentState();
  const next = update(base);
  if (!next) return false;

  if (dashboardState.snapshot) {
    dashboardState.snapshot = next;
    dashboardState.saveError = null;
    return true;
  }

  const previous = dashboardState.state;
  dashboardState.state = next;
  void persist(next, previous);
  return true;
}

/** Добавляет экземпляр виджета. */
export function addWidget(kind: WidgetKind): boolean {
  return mutate((state) => addWidgetTo(state, kind, dashboardState.limits, newId)?.state ?? null);
}

/** Удаляет экземпляр виджета. */
export function removeWidget(widgetId: string): void {
  mutate((state) => removeWidgetFrom(state, widgetId));
}

/** Показывает или скрывает виджет. */
export function toggleHidden(widgetId: string): void {
  mutate((state) => {
    const profile = activeProfile(state);
    const widget = profile?.widgets.find((item) => item.id === widgetId);
    if (!widget) return null;
    return setHidden(state, widgetId, !widget.hidden);
  });
}

/** Обновляет настройки экземпляра виджета. */
export function updateWidgetSettings(widgetId: string, settings: WidgetSettings): void {
  mutate((state) => updateSettingsIn(state, widgetId, settings));
}

/** Перемещает или растягивает виджет. */
export function moveWidget(widgetId: string, rect: GridRect): void {
  mutate((state) =>
    applyWidgetRect(state, widgetId, rect, dashboardState.limits),
  );
}

/** Переключает активный профиль. */
export function selectProfile(profileId: string): void {
  mutate((state) => selectProfileIn(state, profileId));
}

/** Создаёт профиль со стандартной компоновкой. */
export function createProfile(name: string): boolean {
  return mutate((state) => createNewProfile(state, name, dashboardState.limits, newId));
}

/** Переименовывает профиль. */
export function renameProfile(profileId: string, name: string): boolean {
  return mutate((state) => renameProfileIn(state, profileId, name));
}

/** Удаляет профиль (последний удалить нельзя). */
export function deleteProfile(profileId: string): boolean {
  return mutate((state) => deleteProfileFrom(state, profileId));
}

/**
 * Возвращает стандартную компоновку.
 *
 * В режиме редактирования это изменение черновика (можно отменить), вне его —
 * отдельный вызов ядра, чтобы сброс применился сразу.
 */
export async function resetLayout(): Promise<boolean> {
  if (dashboardState.snapshot) {
    return mutate((state) => resetProfile(state, dashboardState.limits, newId));
  }

  dashboardState.saving = true;
  try {
    commitView(await resetDashboardLayout());
    dashboardState.saveError = null;
    return true;
  } catch (error) {
    dashboardState.saveError = errorMessage(error);
    return false;
  } finally {
    dashboardState.saving = false;
  }
}
