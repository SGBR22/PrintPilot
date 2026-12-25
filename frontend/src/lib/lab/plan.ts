/** План печати и покупки: чистая логика без запросов к ядру. */

import type {
  FoundPlate,
  HiddenFile,
  ItemCount,
  LabProject,
  LinkedPrint,
  MaterialCheck,
  PlanItem,
  PlanPlate,
  PlanProgress,
  PrintPlan,
  ProjectDetails,
  ShoppingItem,
} from '$lib/api/client';
import type { LocaleCode } from '$lib/api/types';
import { gramsText, jobTime } from '$lib/history/format';
import { t } from '$lib/i18n';
import { materialLabel } from '$lib/spools/labels';

type Part = ProjectDetails['parts'][number];

/** Больше ядро не примет, и вместе с планом застряли бы остальные правки. */
const MAX_ROWS = 200;
export const MAX_QTY = 9_999;
/** Больше самой большой потребности не бывает; число влезает в u32 ядра. */
export const MAX_OWNED = MAX_QTY * MAX_QTY;
const MAX_SECONDS = 60 * 60 * 24 * 60;

/** Целое в границах; очищенное поле — наименьшее допустимое. */
export function whole(value: unknown, min: number, max = MAX_QTY): number {
  return Math.min(max, Math.max(min, Math.round(Number(value)) || 0));
}

export function emptyPlan(): PrintPlan {
  return { sets: 1, items: [], plates: [] };
}

/** Одна пластина — одна запись; у файла с единственной пластиной номера может не быть. */
const plateKey = ({ file, plate }: Pick<PlanPlate, 'file' | 'plate'>) => `${file}\n${plate ?? 1}`;

/** Запись без номера — весь файл: так 0.10.0 добавляла ненарезанный 3MF из нескольких пластин. */
const covers = (a: HiddenFile, b: HiddenFile) => a.file === b.file && (a.plate === null || b.plate === null || a.plate === b.plate);

const copyFilaments = (filaments: PlanPlate['filaments']): PlanPlate['filaments'] =>
  filaments.map(({ material, color_hex, grams }) => ({ material, color_hex, grams }));

export function shortName(file: string): string {
  return file.slice(file.lastIndexOf('/') + 1).replace(/\.(gcode\.3mf|3mf|gcode|stl)$/i, '');
}

export function plateName({ file, plate }: Pick<PlanPlate, 'file' | 'plate'>): string {
  return plate === null ? shortName(file) : `${shortName(file)} · ${t('history.plate', { plate })}`;
}

/** «11 x 11.stl» и «11_x_11.gcode.3mf» — одна и та же деталь. */
export function stem(file: string): string {
  return shortName(file).toLowerCase().replace(/[\s_-]+/g, ' ').trim();
}

export function isHidden(hidden: HiddenFile[], file: Pick<PlanPlate, 'file' | 'plate'>): boolean {
  return hidden.some((entry) => covers(entry, file));
}

/** Найденные пластины, которых в плане ещё нет, которые не убраны и поместятся в план. */
export function newPlates(plan: PrintPlan, found: FoundPlate[], hidden: HiddenFile[] = []): FoundPlate[] {
  const known: HiddenFile[] = [...plan.plates, ...hidden];
  const room = Math.max(0, MAX_ROWS - Math.max(plan.items.length, plan.plates.length));
  return found
    .filter((plate) => !isHidden(known, plate) && known.push(plate))
    .slice(0, room);
}

/** STL, которых в плане нет; `printable` — такая же деталь уже есть в файле печати. */
export function newModels(
  plan: PrintPlan,
  files: string[],
  found: FoundPlate[],
  hidden: HiddenFile[] = [],
): { file: string; printable: boolean }[] {
  const used = new Set(plan.items.map((item) => item.model));
  // Убрали 3MF — не нужен и STL той же детали.
  const dropped = new Set(hidden.map(({ file }) => stem(file)));
  const printable = new Set(found.flatMap((plate) => [stem(plate.file), ...(plate.name ? [stem(plate.name)] : [])]));
  return files
    .filter((file) => /\.stl$/i.test(file) && !used.has(file) && !dropped.has(stem(file)))
    .map((file) => ({ file, printable: printable.has(stem(file)) }));
}

export function addModels(plan: PrintPlan, files: string[]): PrintPlan {
  const items = files
    .filter((file) => !plan.items.some((item) => item.model === file))
    .map((file) => ({ id: crypto.randomUUID(), name: shortName(file).slice(0, 200), qty: 1, have: 0, model: file }));
  return { ...plan, items: [...plan.items, ...items].slice(0, MAX_ROWS) };
}

export const platesOf = (plan: PrintPlan, item: string): PlanPlate[] =>
  plan.plates.filter((plate) => plate.items.some((entry) => entry.item === item));

export type ItemFile = 'sliced' | 'project' | 'model' | 'none';

/** Насколько деталь готова к печати: нарезана, есть в 3MF, есть только модель. */
export function itemFile(plan: PrintPlan, item: PlanItem): ItemFile {
  const plates = platesOf(plan, item.id);
  if (plates.some((plate) => /\.gcode(\.3mf)?$/i.test(plate.file) || plate.seconds !== null || plate.filaments.length > 0)) return 'sliced';
  if (plates.length > 0) return 'project';
  return item.model ? 'model' : 'none';
}

/** Откуда брать картинку детали. */
export function itemImage(plan: PrintPlan, item: PlanItem): { path: string; plate?: number | null } {
  const plate = platesOf(plan, item.id).find(({ file }) => /\.3mf$/i.test(file));
  return plate ? { path: plate.file, plate: plate.plate } : { path: item.model ?? '' };
}

/** Откуда брать 3D: своя модель точнее, чем пластина целиком. */
export function itemMesh(plan: PrintPlan, item: PlanItem): { path: string; plate: number | null } | null {
  if (item.model) return { path: item.model, plate: null };
  const plate = platesOf(plan, item.id).find(({ file }) => /\.3mf$/i.test(file));
  // Разные детали одной пластины файл не разделяет: её показывает первая.
  return plate && plate.items[0]?.item === item.id ? { path: plate.file, plate: plate.plate } : null;
}

/** Убирает деталь вместе с опустевшими пластинами; их файлы больше не предлагаются. */
export function dropItem(plan: PrintPlan, id: string): { plan: PrintPlan; hidden: HiddenFile[] } {
  const model = plan.items.find((item) => item.id === id)?.model;
  const hidden: HiddenFile[] = model ? [{ file: model, plate: null }] : [];
  const plates = plan.plates.flatMap((plate) => {
    const items = plate.items.filter((entry) => entry.item !== id);
    if (items.length > 0 || plate.items.length === 0) return [{ ...plate, items }];
    hidden.push({ file: plate.file, plate: plate.plate });
    return [];
  });
  return { plan: { ...plan, items: plan.items.filter((item) => item.id !== id), plates }, hidden };
}

/** Печать привязали, а её детали уже отмечены как напечатанные раньше: дважды не считаем. */
export function uncount(plan: PrintPlan, made: ItemCount[]): PrintPlan {
  return { ...plan, items: plan.items.map((item) => ({ ...item, have: Math.max(0, item.have - countOf(made, item.id)) })) };
}

/** Каждая новая пластина становится деталью; деталь с тем же именем без файла печати получает его. */
export function addPlates(plan: PrintPlan, found: FoundPlate[]): PrintPlan {
  const items = [...plan.items];
  const plates = [...plan.plates];
  for (const { file, plate, seconds, filaments, name: title, copies = 1 } of newPlates(plan, found)) {
    const name = title || (plate !== null && plate > 1 ? `${shortName(file)} ${plate}` : shortName(file));
    const same = items.find(
      (item) =>
        [item.name, item.model ?? ''].some((known) => known !== '' && stem(known) === stem(name)) &&
        !plates.some((other) => other.items.some((entry) => entry.item === item.id)),
    );
    const item = same?.id ?? crypto.randomUUID();
    const qty = whole(copies, 1);
    if (!same) items.push({ id: item, name: name.slice(0, 200), qty, have: 0 });
    plates.push({
      id: crypto.randomUUID(),
      file,
      plate,
      items: [{ item, qty }],
      spool_id: null,
      seconds,
      filaments: copyFilaments(filaments),
      added_at: '',
    });
  }
  return { ...plan, items, plates };
}

/** Файл нарезали заново: вес и время берутся из него, введённое руками неизвестным не затирается. */
export function refreshPlates(plan: PrintPlan, found: FoundPlate[]): PrintPlan {
  const fresh = new Map(found.map((plate) => [plateKey(plate), plate]));
  return {
    ...plan,
    plates: plan.plates.map((plate) => {
      const file = fresh.get(plateKey(plate));
      if (!file) return plate;
      return {
        ...plate,
        seconds: file.seconds ?? plate.seconds,
        filaments: file.filaments.length > 0 ? copyFilaments(file.filaments) : plate.filaments,
      };
    }),
  };
}

/** План для ядра: неизвестный вес остаётся неизвестным, а не нулём. */
export function cleanPlan(plan: PrintPlan): PrintPlan {
  return {
    sets: whole(plan.sets, 1),
    items: plan.items.map(({ id, name, qty, have, model }) => ({ id, name, qty: whole(qty, 1), have: whole(have, 0), model })),
    plates: plan.plates.map((plate) => ({
      id: plate.id,
      file: plate.file,
      plate: plate.plate ? whole(plate.plate, 1) : null,
      items: plate.items.map(({ item, qty }) => ({ item, qty: whole(qty, 1) })),
      spool_id: plate.spool_id || null,
      seconds: plate.seconds ? whole(plate.seconds, 1, MAX_SECONDS) : null,
      filaments: copyFilaments(plate.filaments)
        .filter(({ grams }) => grams > 0)
        .map((filament) => ({ ...filament, grams: Math.min(100_000, filament.grams) })),
      added_at: plate.added_at,
    })),
  };
}

export function needed(part: Pick<Part, 'qty'>, sets: number): number {
  return whole(part.qty, 1) * whole(sets, 1);
}

/** Сколько есть; у данных до 0.10 вместо числа была отметка. */
export function owned(part: Pick<Part, 'qty' | 'have' | 'have_qty'>, sets: number): number {
  return part.have_qty ?? (part.have ? needed(part, sets) : 0);
}

export function lacking(part: Pick<Part, 'qty' | 'have' | 'have_qty'>, sets: number): number {
  return Math.max(0, needed(part, sets) - owned(part, sets));
}

/** Ссылку без `https://` ядро не примет; чужие схемы ссылкой не становятся. */
export function shopUrl(url: string): string {
  const trimmed = url.trim();
  return trimmed === '' || /^https?:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`;
}

export function cleanPart(part: Part, sets: number): Part {
  const have_qty = whole(owned(part, sets), 0, MAX_OWNED);
  return {
    name: part.name,
    qty: whole(part.qty, 1),
    note: part.note,
    have: have_qty >= needed(part, sets),
    have_qty,
    url: shopUrl(part.url ?? ''),
  };
}

/** Готово и нужно в штуках; лишние детали не закрывают нехватку других. */
export function printed(progress: PlanProgress): { done: number; need: number } {
  let [done, need] = [0, 0];
  for (const item of progress.items) {
    done += Math.min(item.done, item.need);
    need += item.need;
  }
  return { done, need };
}

export function allPrinted(progress: PlanProgress): boolean {
  return progress.items.length > 0 && progress.items.every((item) => item.done >= item.need);
}

export function timeText(seconds: number | null): string {
  return seconds === null ? t('lab.unknown') : jobTime(seconds);
}

export function weightText(grams: number | null, locale: LocaleCode): string {
  return grams === null ? t('lab.unknown') : gramsText(grams, locale);
}

const unknownLeft = (progress: PlanProgress, field: 'seconds' | 'grams') =>
  progress.plates.some((plate) => plate.left > 0 && plate[field] === null);

/** «Напечатано деталей: 7 из 12 · Осталось печатей: 3 · 5 ч 20 мин». */
export function planSummary(progress: PlanProgress): string {
  const { done, need } = printed(progress);
  if (need === 0) return '';
  const lines = [t('lab.print.done', { done, total: need })];
  if (allPrinted(progress)) lines.push(t('lab.print.all'));
  else if (progress.prints_left > 0) {
    lines.push(t('lab.print.left', { count: progress.prints_left }));
    if (progress.seconds_left === null) lines.push(t('lab.print.time.unknown'));
    else {
      const time = jobTime(progress.seconds_left);
      lines.push(unknownLeft(progress, 'seconds') ? t('lab.print.time.partial', { time }) : time);
    }
  }
  return lines.join(' · ');
}

export interface Verdict {
  text: string;
  /** Нужно вмешательство пользователя. */
  warn: boolean;
}

/** Хватит ли пластика: по строке на материал. */
export function materialVerdicts(materials: MaterialCheck[], progress: PlanProgress, locale: LocaleCode): Verdict[] {
  const partial = unknownLeft(progress, 'grams');
  const verdicts = materials.map((check) => {
    const need = gramsText(check.need_g, locale);
    if (check.material === null) return { text: t('lab.plastic.unrecognized', { need }), warn: false };
    const material = materialLabel(check.material);
    if (check.short_g > 0) return { text: t('lab.plastic.short', { material, short: gramsText(check.short_g, locale) }), warn: true };
    if (check.split) return { text: t('lab.plastic.split', { material }), warn: true };
    if (check.shared_with.length > 0) {
      return { text: t('lab.plastic.shared', { material, projects: check.shared_with.join(', ') }), warn: true };
    }
    return { text: t(partial ? 'lab.plastic.partial' : 'lab.plastic.enough', { material, need }), warn: false };
  });
  if (partial) verdicts.push({ text: t('lab.plastic.unknown'), warn: false });
  return verdicts;
}

export function toBuy({ name, qty }: Pick<ShoppingItem, 'name' | 'qty'>): string {
  return `${name || t('lab.print.item.unnamed')} × ${qty}`;
}

/** Главная проблема проекта для карточки в списке. */
export function mainProblem(project: LabProject, locale: LocaleCode): string | null {
  if (project.status === 'done' || project.status === 'archived') return null;
  const short = project.materials.reduce<MaterialCheck | null>(
    (worst, check) => (check.material && check.short_g > (worst?.short_g ?? 0) ? check : worst),
    null,
  );
  if (short?.material) {
    return t('lab.plastic.short', { material: materialLabel(short.material), short: gramsText(short.short_g, locale) });
  }
  const [first] = project.missing;
  if (first) {
    return project.missing.length === 1
      ? t('lab.missing', { list: toBuy(first) })
      : t('lab.missing.count', { count: project.missing.length });
  }
  return materialVerdicts(project.materials, project.progress, locale).find((verdict) => verdict.warn)?.text ?? null;
}

/** «Куплено»: детали с тем же названием и примечанием есть полностью. */
export function buyParts(project: LabProject, bought: Pick<ShoppingItem, 'name' | 'note'>): LabProject {
  const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
  const parts = project.details.parts.map((part) =>
    same(part.name, bought.name) && same(part.note, bought.note) && lacking(part, project.plan.sets) > 0
      ? { ...part, have: true, have_qty: needed(part, project.plan.sets) }
      : part,
  );
  return { ...project, details: { ...project.details, parts } };
}

/** Список покупок для мессенджера: по строке на деталь. */
export function shoppingText(items: ShoppingItem[]): string {
  return items
    .map((item) => [toBuy(item), item.note, item.url].filter(Boolean).join(' — '))
    .join('\n');
}

/** Годные детали: ответ пользователя, иначе — по результату печати. */
export function goodItems({ job, link }: LinkedPrint): ItemCount[] {
  return link.good ?? (job.result === 'finished' ? link.contents : []);
}

export function countOf(items: ItemCount[], item?: string): number {
  return items.reduce((sum, entry) => sum + (item === undefined || entry.item === item ? entry.qty : 0), 0);
}
