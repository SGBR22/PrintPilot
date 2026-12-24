import { describe, expect, it } from 'vitest';

import type { LabProject, ProjectFile } from '$lib/api/client';

import { compare, contours, emptyDetails, guessRoles, quickNote, toInput } from './model';
import { emptyPlan } from './plan';

const image = (path: string): ProjectFile => ({ path, kind: 'image', size: 1 });

describe('lab model', () => {
  it('finds the cover and drawings by file name and keeps chosen ones', () => {
    const files = [image('a.png'), image('Схема сборки.png'), image('электрика.png'), image('render.jpg')];
    const found = guessRoles(emptyDetails(), files);
    expect(found).toMatchObject({
      cover: 'render.jpg',
      assembly_file: 'Схема сборки.png',
      wiring_file: 'электрика.png',
    });
    expect(guessRoles({ ...emptyDetails(), cover: 'a.png' }, files).cover).toBe('a.png');
    expect(guessRoles(emptyDetails(), [image('x.png')])).toMatchObject({ cover: 'x.png', wiring_file: '' });
  });

  it('puts differing settings first', () => {
    const rows = compare([{ params: { сопло: '240', стол: '80' } }, { params: { стол: '80', поток: '0.98' } }]);
    expect(rows.map((row) => [row.key, row.differs])).toEqual([
      ['сопло', true],
      ['поток', true],
      ['стол', false],
    ]);
  });

  it('splits a quick note without losing text', () => {
    expect(quickNote('  \n ')).toBeNull();
    expect(quickNote('Заголовок\nтекст\nещё')).toEqual({ title: 'Заголовок', body: 'текст\nещё' });
    const long = 'я'.repeat(300);
    expect(quickNote(long)?.body).toBe(long);
  });

  it('sends only stored fields and repairs a cleared quantity', () => {
    const project = {
      id: 'x',
      totals: {},
      name: 'Лампа',
      due_date: '',
      plan: { sets: null, items: [], plates: [] },
      details: { ...emptyDetails(), parts: [{ name: 'Винт', qty: null, note: '', have: false, have_qty: 0, url: '' }] },
    } as unknown as LabProject;
    const input = toInput(project);
    expect(input).not.toHaveProperty('id');
    expect(input.due_date).toBeNull();
    expect(input.details?.parts[0]?.qty).toBe(1);
    expect(input.plan?.sets).toBe(1);
    // Повторная очистка ничего не меняет: иначе проект сохранялся бы по кругу.
    expect(toInput({ ...project, ...input } as LabProject)).toEqual(input);
  });

  it('keeps the owned quantity when more is needed', () => {
    const part = { name: 'Винт', qty: 5, note: '', have: true, have_qty: 5, url: '' };
    const parts = (sets: number, qty = 5) =>
      toInput({ plan: { ...emptyPlan(), sets }, details: { ...emptyDetails(), parts: [{ ...part, qty }] } } as unknown as LabProject)
        .details?.parts[0];
    expect(parts(1)).toMatchObject({ have: true, have_qty: 5 });
    expect(parts(2)).toMatchObject({ have: false, have_qty: 5 });
    expect(parts(1, 3)).toMatchObject({ have: true, have_qty: 5 });
  });

  it('draws a different cover for every project', () => {
    expect(contours('a')).not.toEqual(contours('b'));
    expect(contours('a').join('')).not.toContain('NaN');
  });
});
