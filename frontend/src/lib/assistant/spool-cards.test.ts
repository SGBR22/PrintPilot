import { render } from 'svelte/server';
import { afterEach, describe, expect, it } from 'vitest';

import type { Spool } from '$lib/api/types';
import { spoolsState } from '$lib/stores/spools.svelte';

import SpoolCards from './SpoolCards.svelte';

const spool = (id: string, grams: number) =>
  ({ id, manufacturer: 'eSun', name: `Катушка ${id}`, material: 'pla', color_hex: '#ff0000', color_name: null, nominal_weight_g: 1000, remaining_weight_g: grams, remaining_percent: grams / 10, purchase_cost: null, note: null, added_at: '2026-01-01T00:00:00Z' }) as unknown as Spool;
const show = (ids: string[]) =>
  render(SpoolCards, { props: { action: { kind: 'show_spools', none_low: false, spools: ids.map((id) => ({ id, place: null })) } } }).body;

describe('карточки катушек в ответе помощника', () => {
  afterEach(() => Object.assign(spoolsState, { items: [], loaded: false }));

  it('берут остаток со склада, а удалённую катушку помечают', () => {
    Object.assign(spoolsState, { items: [spool('a', 120)], loaded: true });
    const html = show(['a', 'b']);
    expect(html).toContain('#/materials?focus=a');
    expect(html).toContain('120');
    expect(html).toContain('class="gone');
    spoolsState.items = [spool('a', 45)];
    expect(show(['a'])).toContain('45');
  });

  it('показывают не больше трёх', () => {
    Object.assign(spoolsState, { items: ['a', 'b', 'c', 'd', 'e'].map((id) => spool(id, 50)), loaded: true });
    const html = show(['a', 'b', 'c', 'd', 'e']);
    expect(html.match(/materials\?focus=/g)).toHaveLength(3);
    expect(html).toContain('class="more');
  });
});
