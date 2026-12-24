import { describe, expect, it } from 'vitest';

import type { LabProject, ProjectFile } from '$lib/api/client';

import { compare, contours, emptyDetails, guessRoles, quickNote, toInput } from './model';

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
      details: { ...emptyDetails(), parts: [{ name: 'Винт', qty: null, note: '', have: false }] },
    } as unknown as LabProject;
    const input = toInput(project);
    expect(input).not.toHaveProperty('id');
    expect(input.due_date).toBeNull();
    expect(input.details?.parts[0]?.qty).toBe(1);
  });

  it('draws a different cover for every project', () => {
    expect(contours('a')).not.toEqual(contours('b'));
    expect(contours('a').join('')).not.toContain('NaN');
  });
});
