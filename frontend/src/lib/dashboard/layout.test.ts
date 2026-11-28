import { describe, expect, it } from 'vitest';

import { DEFAULT_KIND_LIMITS, WIDGET_KINDS } from '$lib/api/types';
import type { DashboardView, WidgetInstance } from '$lib/api/types';
import { rectsIntersect } from './grid';
import {
  activeProfile,
  addWidget,
  applyWidgetRect,
  cloneState,
  countWidgets,
  createNewProfile,
  defaultState,
  deleteProfile,
  fromView,
  limitsMap,
  MAX_PROFILES,
  MAX_WIDGETS,
  profileName,
  removeWidget,
  renameProfile,
  resetProfile,
  rowCount,
  selectProfile,
  setHidden,
  toInput,
  updateWidgetSettings,
  withWidgets,
  type WorkspaceState,
} from './layout';

const limits = limitsMap();

/** Доступ по индексу без `!`: тест должен падать понятно, а не «где-то». */
function at<T>(items: readonly T[], index: number): T {
  const value = items[index];
  if (value === undefined) throw new Error(`нет элемента с индексом ${index}`);
  return value;
}

function idFactory(): () => string {
  let index = 0;
  return () => {
    index += 1;
    return `00000000-0000-4000-8000-${String(index).padStart(12, '0')}`;
  };
}

function profileOf(state: WorkspaceState, index = 0) {
  return at(state.profiles, index);
}

function widgetsOf(state: WorkspaceState, index = 0) {
  return profileOf(state, index).widgets;
}

function baseState() {
  return defaultState(limits, idFactory());
}

function fakeWidgets(count: number): WidgetInstance[] {
  return Array.from({ length: count }, (_, index) => ({
    id: `11111111-0000-4000-8000-${String(index).padStart(12, '0')}`,
    kind: 'quick_actions' as const,
    column: 0,
    row: index * 2,
    width: 3,
    height: 2,
    hidden: index % 2 === 0,
    settings: {},
  }));
}

function expectNoOverlaps(widgets: readonly WidgetInstance[]): void {
  for (let left = 0; left < widgets.length; left += 1) {
    for (let right = left + 1; right < widgets.length; right += 1) {
      expect(rectsIntersect(at(widgets, left), at(widgets, right))).toBe(false);
    }
  }
}

describe('defaultState', () => {
  it('создаёт профиль со стандартными виджетами без пересечений', () => {
    const state = baseState();
    expect(state.profiles).toHaveLength(1);
    expect(state.activeProfileId).toBe(profileOf(state).id);
    const widgets = widgetsOf(state);
    expect(widgets).toHaveLength(WIDGET_KINDS.length);
    expectNoOverlaps(widgets);
  });

  it('у каждого экземпляра свой идентификатор', () => {
    const state = baseState();
    const ids = new Set(widgetsOf(state).map((widget) => widget.id));
    expect(ids.size).toBe(widgetsOf(state).length);
  });

  it('порог заканчивающихся материалов задан по умолчанию', () => {
    const state = baseState();
    const lowStock = widgetsOf(state).find((widget) => widget.kind === 'low_stock');
    expect(lowStock?.settings.threshold).toEqual({ value: 20, unit: 'percent' });
  });
});

describe('addWidget', () => {
  it('добавляет второй экземпляр того же типа', () => {
    const result = addWidget(baseState(), 'stock_summary', limits, idFactory());
    expect(result).not.toBeNull();
    expect(countWidgets(result!.state, 'stock_summary')).toBe(2);
    expect(widgetsOf(result!.state)).toHaveLength(WIDGET_KINDS.length + 1);
  });

  it('ставит новый виджет в свободное место и не создаёт пересечений', () => {
    const result = addWidget(baseState(), 'quick_actions', limits, idFactory());
    expect(result).not.toBeNull();
    expectNoOverlaps(widgetsOf(result!.state));
    const added = widgetsOf(result!.state).find((widget) => widget.id === result!.widgetId);
    expect(added).toBeDefined();
  });

  it('уважает предел виджетов в профиле', () => {
    const state = withWidgets(baseState(), fakeWidgets(MAX_WIDGETS));
    expect(addWidget(state, 'quick_actions', limits, idFactory())).toBeNull();
  });
});

describe('removeWidget', () => {
  it('удаляет только выбранный экземпляр', () => {
    const state = baseState();
    const target = at(widgetsOf(state), 0).id;
    const next = removeWidget(state, target);
    expect(widgetsOf(next)).toHaveLength(WIDGET_KINDS.length - 1);
    expect(widgetsOf(next).some((widget) => widget.id === target)).toBe(false);
  });

  it('не меняет состояние для неизвестного идентификатора', () => {
    const state = baseState();
    expect(removeWidget(state, 'missing')).toEqual(state);
  });
});

describe('setHidden', () => {
  it('скрывает и показывает виджет, разрешая конфликт места', () => {
    const state = baseState();
    const target = at(widgetsOf(state), 0);
    const hidden = setHidden(state, target.id, true);
    expect(widgetsOf(hidden).find((widget) => widget.id === target.id)?.hidden).toBe(true);

    const shown = setHidden(hidden, target.id, false);
    expect(widgetsOf(shown).find((widget) => widget.id === target.id)?.hidden).toBe(false);
    expectNoOverlaps(widgetsOf(shown).filter((widget) => !widget.hidden));
  });

  it('не меняет исходное состояние', () => {
    const state = baseState();
    const next = setHidden(state, at(widgetsOf(state), 0).id, true);
    expect(at(widgetsOf(state), 0).hidden).toBe(false);
    expect(next).not.toBe(state);
  });
});

describe('updateWidgetSettings', () => {
  it('сохраняет настройки выбранного экземпляра', () => {
    const state = baseState();
    const detail = widgetsOf(state).find((widget) => widget.kind === 'spool_detail');
    expect(detail).toBeDefined();
    const next = updateWidgetSettings(state, detail!.id, { spool_id: 'abc' });
    const updated = widgetsOf(next).find((widget) => widget.id === detail!.id);
    expect(updated?.settings.spool_id).toBe('abc');
    expect(detail?.settings.spool_id).toBeUndefined();
  });
});

describe('applyWidgetRect', () => {
  it('перемещает виджет и сохраняет раскладку валидной', () => {
    const state = baseState();
    const target = at(widgetsOf(state), 0);
    const next = applyWidgetRect(
      state,
      target.id,
      { column: 8, row: 12, width: target.width, height: target.height },
      limits,
    );
    expect(next).not.toBeNull();
    expectNoOverlaps(widgetsOf(next!).filter((widget) => !widget.hidden));
  });

  it('возвращает null для неизвестного виджета', () => {
    expect(
      applyWidgetRect(baseState(), 'missing', { column: 0, row: 0, width: 4, height: 3 }, limits),
    ).toBeNull();
  });
});

describe('профили', () => {
  it('создаёт профиль и делает его активным', () => {
    const state = createNewProfile(baseState(), 'Подарки', limits, idFactory());
    expect(state).not.toBeNull();
    expect(state!.profiles).toHaveLength(2);
    expect(state!.activeProfileId).toBe(profileOf(state!, 1).id);
    expect(profileOf(state!, 1).name).toBe('Подарки');
    expect(widgetsOf(state!, 1)).toHaveLength(WIDGET_KINDS.length);
  });

  it('соблюдает предел профилей', () => {
    const factory = idFactory();
    let state = defaultState(limits, factory);
    for (let index = 1; index < MAX_PROFILES; index += 1) {
      state = createNewProfile(state, `Профиль ${index}`, limits, factory) ?? state;
    }
    expect(state.profiles).toHaveLength(MAX_PROFILES);
    expect(createNewProfile(state, 'Лишний', limits, factory)).toBeNull();
  });

  it('переименовывает с обрезкой пробелов и отвергает слишком длинное имя', () => {
    const state = baseState();
    const id = profileOf(state).id;
    expect(renameProfile(state, id, '  Цех  ')?.profiles[0]?.name).toBe('Цех');
    expect(renameProfile(state, id, 'x'.repeat(41))).toBeNull();
  });

  it('подставляет локализованное имя для пустого названия', () => {
    const state = baseState();
    expect(profileName(profileOf(state), 'Мастерская')).toBe('Мастерская');
  });

  it('переключает активный профиль только на существующий', () => {
    const factory = idFactory();
    const state = createNewProfile(defaultState(limits, factory), 'Второй', limits, factory)!;
    const switched = selectProfile(state, profileOf(state).id);
    expect(switched.activeProfileId).toBe(profileOf(state).id);
    expect(selectProfile(state, 'missing')).toBe(state);
  });

  it('удаляет профиль и переключается на оставшийся', () => {
    const factory = idFactory();
    const state = createNewProfile(defaultState(limits, factory), 'Второй', limits, factory)!;
    const removed = deleteProfile(state, state.activeProfileId);
    expect(removed?.profiles).toHaveLength(1);
    expect(removed?.activeProfileId).toBe(removed ? profileOf(removed).id : undefined);
    expect(removed ? profileOf(removed).position : -1).toBe(0);
  });

  it('не удаляет единственный профиль', () => {
    const state = baseState();
    expect(deleteProfile(state, profileOf(state).id)).toBeNull();
  });
});

describe('resetProfile', () => {
  it('возвращает стандартные виджеты активному профилю', () => {
    const state = withWidgets(baseState(), []);
    const next = resetProfile(state, limits, idFactory());
    expect(widgetsOf(next)).toHaveLength(WIDGET_KINDS.length);
  });
});

describe('сериализация', () => {
  it('toInput отбрасывает метаданные библиотеки', () => {
    const input = toInput(baseState());
    expect(Object.keys(input).sort()).toEqual(['active_profile_id', 'profiles']);
  });

  it('fromView восстанавливает состояние и не делит объекты с ответом', () => {
    const state = baseState();
    const view: DashboardView = {
      ...toInput(state),
      kinds: Object.values(DEFAULT_KIND_LIMITS),
    };
    const restored = fromView(view);
    expect(restored.activeProfileId).toBe(state.activeProfileId);
    at(widgetsOf(restored), 0).width = 99;
    expect(at(at(view.profiles, 0).widgets, 0).width).not.toBe(99);
  });

  it('cloneState создаёт независимую копию настроек', () => {
    const state = baseState();
    const copy = cloneState(state);
    at(widgetsOf(copy), 0).settings.spool_id = 'x';
    expect(at(widgetsOf(state), 0).settings.spool_id).toBeUndefined();
  });
});

describe('rowCount и activeProfile', () => {
  it('считает высоту рабочего стола по виджетам', () => {
    const state = baseState();
    expect(rowCount(state)).toBeGreaterThanOrEqual(6);
    expect(activeProfile(state)?.id).toBe(state.activeProfileId);
  });
});
