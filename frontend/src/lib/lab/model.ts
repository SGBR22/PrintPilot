/** Чистая логика лаборатории: данные проекта, роли файлов, сравнение настроек. */

import type { LabNote, LabProject, NoteInput, ProjectDetails, ProjectFile, ProjectInput } from '$lib/api/client';

import { cleanPart, cleanPlan } from './plan';

export function emptyDetails(folder = ''): ProjectDetails {
  return { folder, cover: '', assembly_file: '', wiring_file: '', steps: [], wires: [], parts: [] };
}

/** То, что уходит в ядро: без вычисленных полей, очищенное число не ломает запись. */
export function toInput(project: LabProject): ProjectInput {
  const { name, status, description, due_date, tags, files, spool_ids, details } = project;
  const plan = cleanPlan(project.plan);
  return {
    name,
    status,
    description,
    due_date: due_date || null,
    tags,
    files,
    spool_ids,
    details: {
      ...details,
      parts: details.parts.map((part) => cleanPart(part, plan.sets)),
    },
    plan,
  };
}

export function blankNote(kind: NoteInput['kind'], projectId: string | null = null): NoteInput {
  return {
    kind,
    title: '',
    body: '',
    tags: [],
    project_id: projectId,
    printer_id: null,
    spool_id: null,
    params: {},
    result: '',
    rating: null,
  };
}

/** Быстрая заметка: первая строка — заголовок, остальное — текст. */
export function quickNote(text: string): { title: string; body: string } | null {
  const trimmed = text.trim();
  if (trimmed === '') return null;
  const [first = '', ...rest] = trimmed.split('\n');
  // Длинная первая строка целиком остаётся в тексте: ничего не теряется.
  if (first.length > 120) return { title: `${first.slice(0, 117).trimEnd()}…`, body: trimmed };
  return { title: first.trim(), body: rest.join('\n').trim() };
}

const ROLES = {
  cover: /cover|облож|render|рендер|photo|фото|preview/i,
  assembly_file: /assembl|сбор|explod|взрыв/i,
  wiring_file: /wir|schem|circuit|электр|схем|распинов|pinout/i,
} as const;

/** Подбирает обложку и схемы по именам файлов; заполненное не трогает. */
export function guessRoles(details: ProjectDetails, files: ProjectFile[]): ProjectDetails {
  const images = files.filter((file) => file.kind === 'image').map((file) => file.path);
  const next = { ...details };
  const taken = new Set([next.cover, next.assembly_file, next.wiring_file]);
  // «Схема сборки» подходит под обе схемы, поэтому сборка выбирается раньше.
  for (const role of ['assembly_file', 'wiring_file', 'cover'] as const) {
    if (next[role]) continue;
    const free = images.filter((path) => !taken.has(path));
    next[role] = free.find((path) => ROLES[role].test(path)) ?? (role === 'cover' ? (free[0] ?? '') : '');
    taken.add(next[role]);
  }
  return next;
}

export interface CompareRow {
  key: string;
  values: string[];
  differs: boolean;
}

/** Настройки экспериментов построчно; отличия — первыми. */
export function compare(notes: Pick<LabNote, 'params'>[]): CompareRow[] {
  const keys = [...new Set(notes.flatMap((note) => Object.keys(note.params)))];
  return keys
    .map((key) => {
      const values = notes.map((note) => note.params[key] ?? '');
      return { key, values, differs: new Set(values).size > 1 };
    })
    .sort((a, b) => Number(b.differs) - Number(a.differs));
}

/** Ядро начинает ошибку с имени поля; для папки и файла оно пользователю не нужно. */
export function errorText(cause: unknown): string {
  return (cause instanceof Error ? cause.message : String(cause)).replace(/^(folder|path): /, '');
}

export function fileName(path: string): string {
  return path.slice(path.lastIndexOf('/') + 1);
}

export function isImage(path: string): boolean {
  return /\.(png|jpe?g|webp|gif|svg)$/i.test(path);
}

/** Контуры слоёв для проекта без обложки: у каждого проекта свой рисунок. */
export function contours(seed: string): string[] {
  let hash = 2_166_136_261;
  for (const char of seed) hash = Math.imul(hash ^ char.charCodeAt(0), 16_777_619) >>> 0;
  const phase = (shift: number) => (((hash >>> shift) & 255) / 255) * Math.PI * 2;
  const [a, b, c] = [phase(0), phase(8), phase(16)];
  return Array.from({ length: 13 }, (_, ring) => {
    const points = Array.from({ length: 72 }, (_, step) => {
      const angle = (step / 72) * Math.PI * 2;
      const wave = 0.2 * Math.sin(2 * angle + a) + 0.13 * Math.sin(3 * angle + b) + 0.06 * Math.sin(5 * angle + c);
      const radius = (10 + ring * 9) * (1 + wave * (0.35 + ring / 14));
      return `${(160 + 1.35 * radius * Math.cos(angle)).toFixed(1)} ${(100 + radius * Math.sin(angle)).toFixed(1)}`;
    });
    return `M${points.join('L')}Z`;
  });
}

/** Запись, начатая при уходе со страницы: галерея ждёт её, чтобы не показать старое. */
let pending: Promise<unknown> = Promise.resolve();

export function trackSave(work: Promise<unknown>): void {
  pending = Promise.allSettled([pending, work]);
}

export function savesDone(): Promise<unknown> {
  return pending;
}
