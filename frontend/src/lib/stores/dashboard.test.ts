import { beforeEach, expect, it } from 'vitest';

import { DEFAULT_KIND_LIMITS } from '$lib/api/types';
import { defaultState } from '$lib/dashboard/layout';
import { beginEdit, cancelEdit, currentProfile, dashboardState, isEditing, removeWidget } from './dashboard.svelte';

beforeEach(() => {
  let id = 0;
  dashboardState.state = defaultState(DEFAULT_KIND_LIMITS, () => `id-${(id += 1)}`);
  dashboardState.snapshot = null;
});

it('отмена возвращает сохранённую раскладку', () => {
  const before = currentProfile()!.widgets.map((widget) => widget.id);
  beginEdit();
  removeWidget(before[0]!);
  expect(currentProfile()!.widgets).toHaveLength(before.length - 1);

  cancelEdit();

  expect(isEditing()).toBe(false);
  expect(currentProfile()!.widgets.map((widget) => widget.id)).toEqual(before);
});
