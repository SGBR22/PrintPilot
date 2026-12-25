import { describe, expect, it } from 'vitest';

import type { FoundPlate, LabProject, LinkedPrint, MaterialCheck, PlanPlate, PlanProgress, PrintPlan } from '$lib/api/client';

import { emptyDetails } from './model';
import {
  addModels,
  addPlates,
  buyParts,
  cleanPart,
  cleanPlan,
  countOf,
  dropItem,
  emptyPlan,
  goodItems,
  itemFile,
  itemMesh,
  lacking,
  mainProblem,
  materialVerdicts,
  needed,
  newModels,
  newPlates,
  owned,
  planSummary,
  refreshPlates,
  shoppingText,
  shopUrl,
  uncount,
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

describe('файлы деталей', () => {
  it('убранный файл больше не предлагается, пока его не вернут', () => {
    const files = [found('a.3mf', null), found('b.3mf', 1), found('b.3mf', 2)];
    const plan = addPlates(emptyPlan(), files);
    const second = plan.items[2]!;
    const dropped = dropItem(plan, second.id);
    expect(dropped.hidden).toEqual([{ file: 'b.3mf', plate: 2 }]);
    expect(dropped.plan.plates).toHaveLength(2);
    expect(newPlates(dropped.plan, files, dropped.hidden)).toEqual([]);
    expect(newPlates(dropped.plan, files, [])).toHaveLength(1);
  });

  it('пластина с другими деталями остаётся в плане', () => {
    const plan = addPlates(emptyPlan(), [found('a.3mf', null)]);
    plan.items.push({ id: 'x', name: 'x', qty: 1, have: 0 });
    plan.plates[0]!.items.push({ item: 'x', qty: 2 });
    const { plan: left, hidden } = dropItem(plan, plan.items[0]!.id);
    expect(left.plates[0]?.items).toEqual([{ item: 'x', qty: 2 }]);
    expect(hidden).toEqual([]);
  });

  it('3MF с именем модели достаётся её детали', () => {
    const plan = addModels(emptyPlan(), ['stl/11 x 11.stl', 'клипса.stl']);
    expect(plan.items.map((item) => itemFile(plan, item))).toEqual(['model', 'model']);
    const printed = addPlates(plan, [found('11_x_11.3mf', null, null)]);
    expect(printed.items).toHaveLength(2);
    expect(itemFile(printed, printed.items[0]!)).toBe('project');
    expect(itemMesh(printed, printed.items[0]!)).toEqual({ path: 'stl/11 x 11.stl', plate: null });
  });

  it('название и число копий берутся из пластины', () => {
    const plan = addPlates(emptyPlan(), [{ ...found('all.3mf', 3, null), name: 'Клипсы', copies: 14 }]);
    expect(plan.items[0]).toMatchObject({ name: 'Клипсы', qty: 14 });
    expect(plan.plates[0]?.items[0]?.qty).toBe(14);
  });

  it('STL, который уже есть в файле печати, помечен', () => {
    const plates = [{ ...found('4_Columns.3mf', 4, null), name: '4 x 5' }];
    expect(newModels(emptyPlan(), ['4 x 5.stl', 'ручка.STL', 'a.png'], plates)).toEqual([
      { file: '4 x 5.stl', printable: true },
      { file: 'ручка.STL', printable: false },
    ]);
    expect(newModels(emptyPlan(), ['ручка.STL'], [], [{ file: 'ручка.STL', plate: null }])).toEqual([]);
  });

  it('файл, добавленный в 0.10.0 целиком, не предлагается по пластинам', () => {
    const plates = [found('4_Columns.3mf', 1, null), found('4_Columns.3mf', 2, null), found('4_Columns.3mf', 3, null)];
    const old = addPlates(emptyPlan(), [found('4_Columns.3mf', null, null)]);
    expect(newPlates(old, plates)).toEqual([]);
    expect(refreshPlates(old, plates)).toEqual(old);
    const { plan, hidden } = dropItem(old, old.items[0]!.id);
    expect(newPlates(plan, plates, hidden)).toEqual([]);
    // Возвращённый файл предлагается уже по пластинам.
    expect(newPlates(plan, plates)).toHaveLength(3);
  });

  it('вместе с 3MF скрывается STL той же детали', () => {
    const hidden = [{ file: 'corner Mount.3mf', plate: null }];
    expect(newModels(emptyPlan(), ['corner_Mount.stl'], [found('corner Mount.3mf', null)], hidden)).toEqual([]);
  });

  it('привязанная печать не считается второй раз', () => {
    const plan = addPlates(emptyPlan(), [found('a.3mf', null)]);
    const [item] = plan.items;
    item!.have = 3;
    expect(uncount(plan, [{ item: item!.id, qty: 2 }]).items[0]?.have).toBe(1);
    expect(uncount(plan, [{ item: item!.id, qty: 9 }]).items[0]?.have).toBe(0);
  });

  it('ядру 0.10.0 поле model не уходит', () => {
    const plan = addPlates(emptyPlan(), [found('a.3mf', null)]);
    expect(JSON.stringify(cleanPlan(plan))).not.toContain('model');
  });
});
