import { describe, expect, it } from 'vitest';

import type { FoundPlate, LabProject, LinkedPrint, MaterialCheck, PlanPlate, PlanProgress, PrintPlan } from '$lib/api/client';

import { emptyDetails } from './model';
import {
  addPlates,
  buyParts,
  cleanPart,
  cleanPlan,
  countOf,
  emptyPlan,
  goodItems,
  lacking,
  mainProblem,
  materialVerdicts,
  needed,
  newPlates,
  owned,
  planSummary,
  refreshPlates,
  shoppingText,
  shopUrl,
} from './plan';

const found = (file: string, plate: number | null, seconds: number | null = 600): FoundPlate => ({
  file,
  plate,
  sliced: seconds !== null,
  seconds,
  filaments: seconds === null ? [] : [{ material: 'PETG', color_hex: null, grams: 40 }],
});

const progress = (patch: Partial<PlanProgress>): PlanProgress => ({
  items: [],
  plates: [],
  prints_left: 0,
  seconds_left: null,
  partial: false,
  ...patch,
});

const check = (patch: Partial<MaterialCheck>): MaterialCheck => ({
  material: 'petg',
  need_g: 180,
  have_g: 500,
  short_g: 0,
  split: false,
  shared_with: [],
  ...patch,
});

describe('print plan', () => {
  it('turns every found plate into one part and never adds it twice', () => {
    const files = [found('print/Лампа.gcode.3mf', 1), found('print/Лампа.gcode.3mf', 2), found('clip.gcode', null)];
    const plan = addPlates(emptyPlan(), files);
    expect(plan.items.map((item) => item.name)).toEqual(['Лампа', 'Лампа 2', 'clip']);
    expect(plan.plates[0]?.items).toEqual([{ item: plan.items[0]?.id, qty: 1 }]);
    // Ядро отвергает незнакомые поля.
    expect(Object.keys(plan.plates[0]!).sort()).toEqual(
      ['added_at', 'filaments', 'file', 'id', 'items', 'plate', 'seconds', 'spool_id'],
    );
    expect(newPlates(plan, [...files, found('new.gcode', null)]).map((plate) => plate.file)).toEqual(['new.gcode']);
    expect(addPlates(plan, files).plates).toHaveLength(3);
  });

  it('does not outgrow the limit of the core', () => {
    const many = Array.from({ length: 260 }, (_, index) => found(`${index}.gcode`, null));
    expect(addPlates(emptyPlan(), many).plates).toHaveLength(200);
  });

  it('refreshes weight and time but keeps typed values when the file knows nothing', () => {
    const plan = addPlates(emptyPlan(), [found('a.gcode.3mf', 1), found('b.3mf', null, null)]);
    plan.plates[1]!.seconds = 900;
    const next = refreshPlates(plan, [found('a.gcode.3mf', 1, 700), found('b.3mf', null, null)]);
    expect(next.plates.map((plate) => plate.seconds)).toEqual([700, 900]);
    expect(next.plates[0]?.id).toBe(plan.plates[0]?.id);
  });

  it('repairs cleared numbers and keeps an unknown weight unknown', () => {
    const plate = { ...addPlates(emptyPlan(), [found('a.gcode', null)]).plates[0]!, seconds: 0, plate: 0 };
    const plan = {
      sets: null,
      items: [{ id: 'a', name: '', qty: null, have: null }],
      plates: [
        { ...plate, items: [{ item: 'a', qty: null }], filaments: [{ material: 'PLA', color_hex: null, grams: null }] },
      ] as unknown as PlanPlate[],
    } as unknown as PrintPlan;
    const clean = cleanPlan(plan);
    expect(clean).toMatchObject({ sets: 1, items: [{ qty: 1, have: 0 }] });
    expect(clean.plates[0]).toMatchObject({ plate: null, seconds: null, filaments: [], items: [{ item: 'a', qty: 1 }] });
    expect(cleanPlan(clean)).toEqual(clean);
  });

  it('counts parts to buy for all sets', () => {
    const part = { qty: 10, have: false, have_qty: 6 };
    expect([needed(part, 2), owned(part, 2), lacking(part, 2)]).toEqual([20, 6, 14]);
    const old = { qty: 10, have: true, have_qty: null };
    expect([owned(old, 2), lacking(old, 2)]).toEqual([20, 0]);
    // Лишние цифры не должны выйти за u32 и сорвать запись проекта.
    expect(cleanPart({ ...part, name: '', note: '', url: '', have_qty: 1e15 }, 1).have_qty).toBeLessThan(2 ** 32);
  });

  it('describes what is left and never shows an unknown as zero', () => {
    const items = [
      { id: 'a', need: 4, done: 9, planned: true },
      { id: 'b', need: 8, done: 3, planned: true },
    ];
    const plate = { id: 'p', made: 0, left: 2, seconds: null, grams: null, running: null };
    expect(planSummary(progress({}))).toBe('');
    const text = planSummary(progress({ items, plates: [plate], prints_left: 2, partial: true }));
    expect(text).toContain('7 из 12');
    expect(text).toContain('время неизвестно');
    expect(planSummary(progress({ items: [items[0]!] }))).toContain('Всё напечатано');
    expect(materialVerdicts([], progress({ plates: [plate], prints_left: 2 }), 'ru')).toHaveLength(1);
  });

  it('names one main problem, the lack of plastic first', () => {
    const project = {
      status: 'active',
      materials: [check({}), check({ short_g: 120 })],
      missing: [{ name: 'Винт', note: '', url: '', qty: 4 }],
      progress: progress({}),
    } as unknown as LabProject;
    expect(mainProblem(project, 'ru')).toBe('PETG: не хватает 120 г');
    expect(mainProblem({ ...project, materials: [check({ split: true })] }, 'ru')).toContain('Винт × 4');
    expect(mainProblem({ ...project, status: 'done' }, 'ru')).toBeNull();
    expect(mainProblem({ ...project, materials: [check({})], missing: [] }, 'ru')).toBeNull();
  });

  it('marks bought parts and copies the list as text', () => {
    const screw = { name: 'Винт M3', qty: 4, note: '10 мм', have: false, have_qty: 1, url: '' };
    const nut = { ...screw, name: 'Гайка' };
    const project = { plan: { ...emptyPlan(), sets: 2 }, details: { ...emptyDetails(), parts: [screw, nut] } } as unknown as LabProject;
    const parts = buyParts(project, { name: 'винт m3', note: '10 мм' }).details.parts;
    expect(parts.map((part) => part.have_qty)).toEqual([8, 1]);
    expect(shoppingText([{ ...screw, qty: 7, url: 'https://shop/1', projects: [] }])).toBe('Винт M3 × 7 — 10 мм — https://shop/1');
  });

  it('lets only web links through', () => {
    expect(shopUrl(' ozon.ru/1 ')).toBe('https://ozon.ru/1');
    expect(shopUrl('javascript:alert(1)')).toBe('https://javascript:alert(1)');
    expect(shopUrl('')).toBe('');
  });

  it('counts good parts by the answer, then by the result', () => {
    const print = { job: { result: 'finished' }, link: { contents: [{ item: 'a', qty: 4 }], good: null } } as unknown as LinkedPrint;
    expect(countOf(goodItems(print))).toBe(4);
    expect(countOf(goodItems({ ...print, link: { ...print.link, good: [{ item: 'a', qty: 3 }] } }))).toBe(3);
    expect(goodItems({ ...print, job: { ...print.job, result: 'failed' } })).toEqual([]);
  });
});
