/**
 * Типизированный клиент HTTP API.
 *
 * Единственное место, где фронтенд знает про маршруты и формат ошибок;
 * доставку запроса выполняет `transport.ts`. Компоненты работают с функциями
 * модуля и не собирают URL вручную.
 */

import type { LoadSample } from '$lib/load/load.svelte';
import type {
  AmsImportDecision,
  AmsImportResultView,
  AmsImportView,
  AmsSlotChange,
  CloudInput,
  CloudResult,
  DiscoveredPrinter,
  Printer,
  PrinterCertificate,
  PrinterCommand,
  PrinterInput,
  PrinterSnapshot,
  PrinterWorkspace,
} from './printers';
import { createSseParser } from './sse';
import { transport } from './transport';
import { ApiError, errorFromResponse } from './errors';
import type {
  DashboardLayoutInput,
  DashboardView,
  EventsResponse,
  HealthResponse,
  MaterialType,
  Money,
  SettingsPatch,
  SettingsResponse,
  Spool,
  SpoolInput,
  SpoolsResponse,
  SystemResponse,
  SpoolUsage,
} from './types';

const DEFAULT_TIMEOUT_MS = 8_000;

interface RequestOptions {
  method?: 'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE';
  body?: unknown;
  timeoutMs?: number;
  /** Отмена пользователем. */
  signal?: AbortSignal;
  base?: string;
  id?: string;
}

async function request<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const { method = 'GET', body, base, id } = options;
  const controller = new AbortController();
  const timeout = setTimeout(
    () => controller.abort(),
    options.timeoutMs ?? DEFAULT_TIMEOUT_MS,
  );
  options.signal?.addEventListener('abort', () => controller.abort(), { once: true });

  try {
    const { status, text } = await transport().send(path, { method, body, base, id, signal: controller.signal });
    if (status < 200 || status >= 300) throw failure(status, text);
    return (text === '' ? undefined : JSON.parse(text)) as T;
  } catch (error) {
    if (error instanceof ApiError) throw error;
    if (isAbortError(error)) {
      throw new ApiError('timeout', 'Core did not respond in time');
    }
    throw new ApiError('network', 'Core is unreachable');
  } finally {
    clearTimeout(timeout);
  }
}

function failure(status: number, text: string): ApiError {
  let body: { error?: { code?: string; message?: string } } | null = null;
  try {
    body = JSON.parse(text);
  } catch {
    // Не JSON: код определит статус.
  }
  return errorFromResponse(status, body?.error?.code, body?.error?.message);
}

function isAbortError(error: unknown): boolean {
  return (
    typeof error === 'object' &&
    error !== null &&
    'name' in error &&
    (error as { name?: string }).name === 'AbortError'
  );
}

/** Проверка здоровья ядра. */
export function getHealth(): Promise<HealthResponse> {
  return request<HealthResponse>('/meta/health');
}

/** Нагрузка программы на компьютер. */
export function getLoad(): Promise<LoadSample> {
  return request<LoadSample>('/meta/load');
}

/** Описание запущенного ядра. */
export function getSystem(): Promise<SystemResponse> {
  return request<SystemResponse>('/meta/system');
}

/** Последние события журнала ядра. */
export function getEvents(limit = 20): Promise<EventsResponse> {
  return request<EventsResponse>(`/meta/events?limit=${encodeURIComponent(limit)}`);
}

export type JobResult = 'running' | 'finished' | 'failed' | 'cancelled' | 'unknown';

/** Расход одного филамента за задание. */
export interface JobFilament {
  spool_id: string | null;
  material: string | null;
  color_hex: string | null;
  grams: number | null;
  meters: number | null;
}

/** Задание в истории печати. */
export interface PrintJob {
  id: string;
  printer_id: string | null;
  printer_name: string;
  name: string | null;
  plate: number | null;
  result: JobResult;
  started_at: string;
  finished_at: string | null;
  duration_s: number;
  progress: number;
  filament_source: 'slicer' | 'ams' | 'moonraker' | null;
  estimated: boolean;
  filaments: JobFilament[];
  /** Время по расчёту слайсера, секунды. */
  planned_s: number | null;
  has_preview: boolean;
  /** Файл задания сохранён (печать пришла через программу). */
  has_file: boolean;
}

/** Приём печати из Bambu Studio. */
export interface BridgeView {
  printer_id: string | null;
  listening: boolean;
  error: 'ports_busy' | 'printer_unavailable' | 'certificate' | null;
  name: string | null;
  address: string | null;
  serial: string | null;
  /** `null` — Bambu Studio не найдена. */
  trusted: boolean | null;
  trust_command: string | null;
  certificate_path: string | null;
  connected: boolean;
  developer_mode: boolean | null;
  last_file: string | null;
}

export function getBridge(): Promise<BridgeView> {
  return request('/bridge');
}

/** Включает приём для принтера; `null` — выключает. */
export function selectBridgePrinter(printerId: string | null): Promise<BridgeView> {
  return request('/bridge', { method: 'PUT', body: { printer_id: printerId } });
}

/** Картинка модели. */
export function getJobPreview(id: string): Promise<Blob> {
  return fetchBlob(`/history/${encodeURIComponent(id)}/preview`);
}

/** Кладёт файл задания в «Загрузки»; окно программы само файлы не скачивает. */
export function exportJobFile(id: string): Promise<{ path: string }> {
  return request(`/history/${encodeURIComponent(id)}/export`, { method: 'POST' });
}

export interface PrintHistory {
  items: PrintJob[];
  truncated: boolean;
  totals: { jobs: number; seconds: number; grams: number; failed: number; cancelled: number };
}

/** История печати и итоги по отбору. */
export function getHistory(
  filter: { days?: number; printerId?: string; result?: JobResult } = {},
): Promise<PrintHistory> {
  const query = new URLSearchParams();
  if (filter.days) query.set('days', String(filter.days));
  if (filter.printerId) query.set('printer_id', filter.printerId);
  if (filter.result) query.set('result', filter.result);
  return request(`/history${query.size > 0 ? `?${query}` : ''}`);
}

/** Расход филамента по AMS за последние дни (по катушкам). */
export function getAmsUsage(days: number): Promise<{ days: number; items: SpoolUsage[] }> {
  return request(`/meta/ams-usage?days=${encodeURIComponent(days)}`);
}

/** Текущие настройки. */
export function getSettings(): Promise<SettingsResponse> {
  return request<SettingsResponse>('/settings');
}

/** Частичное обновление настроек. */
export function patchSettings(patch: SettingsPatch): Promise<SettingsResponse> {
  return request<SettingsResponse>('/settings', { method: 'PATCH', body: patch });
}

/** Все катушки склада и сводка по нему. */
export function getSpools(): Promise<SpoolsResponse> {
  return request<SpoolsResponse>('/spools');
}

/** Добавление катушки. */
export function createSpool(input: SpoolInput, newId?: string): Promise<Spool> {
  return request<Spool>('/spools', { method: 'POST', body: input, id: newId });
}

/** Полная замена содержимого катушки. */
export function updateSpool(id: string, input: SpoolInput, base?: string): Promise<Spool> {
  return request<Spool>(`/spools/${encodeURIComponent(id)}`, {
    method: 'PATCH',
    body: input,
    base,
  });
}

/** Удаление катушки. */
export async function deleteSpool(id: string): Promise<void> {
  await request<void>(`/spools/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

/** Раскладка рабочего пространства и метаданные библиотеки виджетов. */
export function getDashboardLayout(): Promise<DashboardView> {
  return request<DashboardView>('/dashboard/layout');
}

/** Полное сохранение раскладки рабочего пространства. */
export function saveDashboardLayout(layout: DashboardLayoutInput): Promise<DashboardView> {
  return request<DashboardView>('/dashboard/layout', { method: 'PUT', body: layout });
}

/** Возврат активного профиля к стандартной компоновке. */
export function resetDashboardLayout(): Promise<DashboardView> {
  return request<DashboardView>('/dashboard/layout/reset', { method: 'POST' });
}

export function checkPrinter(input: PrinterInput): Promise<void> {
  return request('/printers/check', { method: 'POST', body: input, timeoutMs: 14_000 });
}

export function savePrinter(input: PrinterInput, id?: string): Promise<Printer> {
  const path = id ? `/printers/${encodeURIComponent(id)}` : '/printers';
  return request(path, { method: id ? 'PATCH' : 'POST', body: input });
}

export function deletePrinter(id: string): Promise<void> {
  return request(`/printers/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

export function getPrinterCertificate(address: string): Promise<PrinterCertificate> {
  return request(`/printers/certificate/${encodeURIComponent(address)}`);
}

/** Ищет принтеры Bambu Lab в локальной сети (около 11 секунд). */
export function discoverPrinters(): Promise<DiscoveredPrinter[]> {
  return request('/printers/discover', { timeoutMs: 14_000 });
}

export function loginPrinterCloud(input: CloudInput): Promise<CloudResult> {
  return request('/printers/cloud/login', { method: 'POST', body: input, timeoutMs: 14_000 });
}

/** План импорта катушек из AMS принтера. */
export function getAmsChanges(): Promise<AmsSlotChange[]> {
  return request('/printers/ams/changes');
}

export function getAmsImportPlan(id: string): Promise<AmsImportView> {
  return request(`/printers/${encodeURIComponent(id)}/ams/import`);
}

/** Снятие привязки слота AMS к катушке склада. */
export function unlinkAmsSlot(id: string, unit: number, slot: number): Promise<void> {
  return request(`/printers/${encodeURIComponent(id)}/ams/links/${unit}/${slot}`, {
    method: 'DELETE',
  });
}

/** Подтверждение импорта катушек из AMS принтера. */
export function confirmAmsImport(
  id: string,
  decisions: AmsImportDecision[],
): Promise<AmsImportResultView> {
  return request(`/printers/${encodeURIComponent(id)}/ams/import`, {
    method: 'POST',
    body: { decisions },
    timeoutMs: 14_000,
  });
}

/** Отправка типизированной команды принтеру. */
export async function sendPrinterCommand(id: string, command: PrinterCommand): Promise<void> {
  await request(`/printers/${encodeURIComponent(id)}/command`, {
    method: 'POST',
    body: command,
    timeoutMs: 14_000,
  });
}

/** Переподключает принтер сразу, не дожидаясь паузы между повторами. */
export async function reconnectPrinter(id: string): Promise<void> {
  await request(`/printers/${encodeURIComponent(id)}/reconnect`, { method: 'POST' });
}

/** Модель помощника. */
export interface AssistantModel {
  id: string;
  label: string;
  min_vram_mib: number;
  size: number;
  installed: boolean;
  /** Чужая программа или папка с файлом; `null` — скачан помощником. */
  source: string | null;
}

/** Состояние встроенного помощника. */
export type AssistantStatus = {
  supported: boolean;
  vram_mib: number | null;
  recommended: string;
  models: AssistantModel[];
  voices: AssistantModel[];
  /** Выбранные модели, если они есть на ПК. */
  model: string | null;
  voice: string | null;
  engine_ready: boolean;
  voice_engine_ready: boolean;
  running: string | null;
} & (
  | { phase: 'idle' | 'starting' }
  | { phase: 'downloading'; done: number; total: number }
  | { phase: 'failed'; message: string }
);

/** Реплика переписки с помощником. */
export interface ChatTurn {
  role: 'user' | 'assistant';
  content: string;
}

/** Ответ помощника. */
/** Карточки катушек под ответом; числа берутся со склада. */
export interface ShowSpools {
  kind: 'show_spools';
  spools: { id: string; place: { printer: string; unit: number; slot: number } | null }[];
  /** Спрашивали о заканчивающихся, но ниже порога никого нет. */
  none_low: boolean;
}

export interface ChatReply {
  reply: string;
  steps: { tool: string; ok: boolean }[];
  actions: ({ kind: 'navigate'; screen: string } | ShowSpools)[];
  pending: { id: string; summary: string }[];
  /** Разговор в опыте помощника: по нему отправляется оценка. */
  episode: number | null;
}

/** Факт из долговременной памяти помощника. */
export interface MemoryFact {
  id: number;
  text: string;
  created_at: string;
  /** Помощник вывел сам. */
  learned: boolean;
  score: number;
}

/** Оценённый разговор: удача или исправленная ошибка. */
export interface Episode {
  id: number;
  question: string;
  tools: string[];
  answer: string;
  correction: string | null;
  score: number;
}

export function getExperience(): Promise<Episode[]> {
  return request('/assistant/experience');
}

/** Оценивает ответ; пояснение учит, как было правильно. */
export async function rateAnswer(id: number, good: boolean, correction?: string): Promise<void> {
  await request(`/assistant/experience/${id}`, { method: 'POST', body: { good, correction } });
}

export async function forgetEpisode(id: number): Promise<void> {
  await request(`/assistant/experience/${id}`, { method: 'DELETE' });
}

export function getMemory(): Promise<MemoryFact[]> {
  return request('/assistant/memory');
}

export async function rememberFact(text: string): Promise<void> {
  await request('/assistant/memory', { method: 'POST', body: { text } });
}

export async function editFact(id: number, text: string): Promise<void> {
  await request(`/assistant/memory/${id}`, { method: 'PATCH', body: { text } });
}

/** Забывает факт или, без `id`, всю память. */
export async function forgetMemory(id?: number): Promise<void> {
  await request(id === undefined ? '/assistant/memory' : `/assistant/memory/${id}`, {
    method: 'DELETE',
  });
}

/** Разрешает или отклоняет действие, предложенное помощником. */
export function confirmAssistant(id: string, approve: boolean): Promise<{ message: string }> {
  return request(`/assistant/actions/${encodeURIComponent(id)}`, {
    method: 'POST',
    body: { approve },
  });
}

export function getAssistant(): Promise<AssistantStatus> {
  return request('/assistant');
}

export async function installAssistant(model: string): Promise<void> {
  await request('/assistant/install', { method: 'POST', body: { model } });
}

export async function selectModel(model: string): Promise<void> {
  await request('/assistant/select', { method: 'POST', body: { model } });
}

/** Стирает файл модели с диска. */
export async function removeModel(model: string): Promise<void> {
  await request(`/assistant/models/${encodeURIComponent(model)}`, {
    method: 'DELETE',
    timeoutMs: 60_000,
  });
}

/** Ищет уже скачанные модели в других программах и в указанной папке. */
export function searchModels(folder?: string): Promise<{ found: number }> {
  return request('/assistant/search', { method: 'POST', body: { folder }, timeoutMs: 60_000 });
}

export function chatAssistant(
  model: string,
  messages: ChatTurn[],
  think: boolean,
  signal: AbortSignal,
): Promise<ChatReply> {
  return request('/assistant/chat', {
    method: 'POST',
    body: { model, messages, think },
    // Первая загрузка модели в память занимает до нескольких минут.
    timeoutMs: 360_000,
    signal,
  });
}

/** Распознаёт речь на этом ПК; звук не сохраняется. */
export function transcribeVoice(wav: Uint8Array): Promise<{ text: string }> {
  return request('/assistant/transcribe', { method: 'POST', body: wav, timeoutMs: 120_000 });
}

export async function stopAssistant(): Promise<void> {
  await request('/assistant/stop', { method: 'POST' });
}

/** Компоновка рабочего места принтера. */
export function getPrinterWorkspace(): Promise<PrinterWorkspace> {
  return request('/printers/workspace');
}

/** Полное сохранение компоновки рабочего места принтера. */
export function savePrinterWorkspace(workspace: PrinterWorkspace): Promise<PrinterWorkspace> {
  return request('/printers/workspace', { method: 'PUT', body: workspace });
}

/** Возврат рабочего места принтера к компоновке по умолчанию. */
export function resetPrinterWorkspace(): Promise<PrinterWorkspace> {
  return request('/printers/workspace/reset', { method: 'POST' });
}

/** Отпечаток сертификата камеры: показывается пользователю до доверия. */
export function getCameraCertificate(id: string): Promise<string> {
  return request(`/printers/${encodeURIComponent(id)}/camera/certificate`, {
    timeoutMs: 14_000,
  });
}

/** Подтверждение отпечатка сертификата камеры. */
export async function trustCameraCertificate(id: string, fingerprint: string): Promise<void> {
  await request(`/printers/${encodeURIComponent(id)}/camera/trust`, {
    method: 'POST',
    body: { fingerprint },
    timeoutMs: 20_000,
  });
}

/**
 * Кадр с камеры принтера.
 *
 * Заголовок сессии нельзя передать в `<img src>`, поэтому кадр забирается
 * через API и превращается в blob-URL; токен в адрес страницы не попадает.
 */
export function fetchPrinterFrame(id: string): Promise<Blob> {
  return fetchBlob(`/printers/${encodeURIComponent(id)}/camera/frame`);
}

async function fetchBlob(path: string): Promise<Blob> {
  const response = await transport().blob(path);
  if (!response.ok) throw failure(response.status, await response.text());
  return response.blob();
}

/** Держит поток событий открытым; `null` — связь потеряна, скоро повтор. */
async function watch<T>(path: string, signal: AbortSignal, update: (value: T | null) => void): Promise<void> {
  while (!signal.aborted) {
    const push = createSseParser((payload) => {
      try {
        update(JSON.parse(payload) as T);
      } catch {
        // Битое событие пропускаем: в следующем придёт полное состояние.
      }
    });
    // Новое соединение начинается с полного снимка.
    await transport().stream(path, signal, push).catch(() => {});
    if (signal.aborted) return;
    update(null);
    await new Promise((resolve) => setTimeout(resolve, 1_500));
  }
}

export function watchPrinters(signal: AbortSignal, update: (value: PrinterSnapshot[] | null) => void): Promise<void> {
  return watch('/printers/events', signal, update);
}

export type ChangeTopic =
  | 'spools'
  | 'settings'
  | 'printers'
  | 'workspace'
  | 'ams'
  | 'history'
  | 'lab'
  | 'assistant'
  | 'devices'
  | 'dashboard';

/** Номера изменений по темам; новая эпоха — ядро перезапустилось. */
export interface Revisions {
  epoch: string;
  topics: Partial<Record<ChangeTopic, number>>;
}

export function watchChanges(signal: AbortSignal, update: (value: Revisions | null) => void): Promise<void> {
  return watch('/changes', signal, update);
}

// ---------------------------------------------------------------------------
// Доступ с телефона.

export interface MobileView {
  enabled: boolean;
  port: number;
  status: 'off' | 'running' | 'port_busy' | 'failed';
  addresses: string[];
  fingerprint: string | null;
  devices: { id: string; name: string; created_at: string; last_seen_at: string | null }[];
  /** Телефоны, которые ждут подтверждения. */
  pending: { id: string; name: string; address: string }[];
}

export interface MobileInvite {
  code: string;
  link: string;
  expires_in: number;
  qr_size: number;
  qr_path: string;
}

export function getMobile(): Promise<MobileView> {
  return request('/mobile');
}

export function configureMobile(enabled: boolean, port: number): Promise<MobileView> {
  return request('/mobile', { method: 'PUT', body: { enabled, port } });
}

export function inviteMobile(): Promise<MobileInvite> {
  return request('/mobile/invite', { method: 'POST' });
}

export function answerMobile(id: string, accept: boolean): Promise<void> {
  return request(`/mobile/pending/${encodeURIComponent(id)}`, { method: 'POST', body: { accept } });
}

export function revokeMobile(id: string): Promise<void> {
  return request(`/mobile/devices/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

// ---------------------------------------------------------------------------
// Лаборатория: проекты, заметки и эксперименты.

export type ProjectStatus = 'idea' | 'active' | 'done' | 'archived';
export type NoteKind = 'note' | 'experiment';

export interface ProjectInput {
  name: string;
  status: ProjectStatus;
  description: string;
  due_date: string | null;
  tags: string[];
  files: string[];
  spool_ids: string[];
  /** Не передано — у существующего проекта остаётся прежним. */
  details?: ProjectDetails;
  /** Не передан — план печати остаётся прежним. */
  plan?: PrintPlan;
}

export interface ItemCount {
  item: string;
  qty: number;
}

/** Деталь для печати: `qty` — на один комплект, `have` — уже есть помимо истории. */
export interface PlanItem {
  id: string;
  name: string;
  qty: number;
  have: number;
  /** Файл 3D-модели; поля нет у ядра до 0.10.1, и ему его не присылают. */
  model?: string | null;
}

/** Одна печать: файл, пластина и что на ней лежит. */
export interface PlanPlate {
  id: string;
  file: string;
  plate: number | null;
  items: ItemCount[];
  /** Катушка для расчёта стоимости, когда принтер её не сообщает (Klipper). */
  spool_id: string | null;
  seconds: number | null;
  filaments: { material: string | null; color_hex: string | null; grams: number }[];
  /** Ставит ядро; у новой пластины — пустая строка. */
  added_at: string;
}

export interface PrintPlan {
  sets: number;
  items: PlanItem[];
  plates: PlanPlate[];
}

export interface PrintLink {
  job_id: string;
  project_id: string | null;
  plate_id: string | null;
  state: 'linked' | 'nobody' | 'ask';
  /** Привязала программа, а не пользователь. */
  auto: boolean;
  /** Состав пластины на момент привязки. */
  contents: ItemCount[];
  /** Сколько вышло годных; `null` — пользователь ещё не отвечал. */
  good: ItemCount[] | null;
  updated_at: string;
}

export interface LinkedPrint {
  job: PrintJob;
  link: PrintLink;
}

export interface PlanProgress {
  /** `need` — на все комплекты; `planned` — есть хотя бы на одной пластине. */
  items: { id: string; need: number; done: number; planned: boolean }[];
  /** `running` — прогресс идущей печати, %. `seconds` и `grams` — на одну печать. */
  plates: { id: string; made: number; left: number; seconds: number | null; grams: number | null; running: number | null }[];
  prints_left: number;
  /** `null` — неизвестно ни для одной оставшейся печати. */
  seconds_left: number | null;
  /** Вес или время части печатей неизвестны. */
  partial: boolean;
}

/** Хватает ли пластика. `material: null` — материал не распознан, ответа нет. */
export interface MaterialCheck {
  material: MaterialType | null;
  need_g: number;
  have_g: number;
  short_g: number;
  /** Всего достаточно, но ни на одной катушке нет столько, сколько нужно на одну печать. */
  split: boolean;
  /** Активные проекты, с которыми пластика на всех не хватит. */
  shared_with: string[];
}

export interface MissingPart {
  name: string;
  note: string;
  url: string;
  qty: number;
}

/** Пластина, найденная в папке проекта. */
export interface FoundPlate {
  file: string;
  plate: number | null;
  /** Файл нарезан: вес и время известны. */
  sliced: boolean;
  seconds: number | null;
  filaments: PlanPlate['filaments'];
  /** Название пластины или единственной модели на ней. */
  name?: string | null;
  /** Сколько одинаковых моделей на пластине. */
  copies?: number;
}

export interface ProjectPrints {
  /** Привязанные печати, сначала новые. */
  linked: LinkedPrint[];
  /** Печати без проекта: сначала похожие (`plate_id` подсказан), затем последние. */
  found: {
    job: PrintJob;
    plate_id: string | null;
    /** Версия прежнего решения («ничья» или вопрос) для `setPrint`; `null` — решения не было. */
    updated_at: string | null;
  }[];
}

export interface PrintInbox {
  /** Все привязки: печать → проект. */
  projects: Record<string, { id: string; name: string; updated_at: string }>;
  /** «Чья это печать?» */
  ask: {
    job: PrintJob;
    options: { project_id: string; project: string; plate_id: string; file: string; plate: number | null }[];
    /** Версия вопроса для `setPrint`. */
    updated_at: string;
  }[];
  /** «Всё годное?»: печати активных проектов без ответа пользователя. */
  review: (LinkedPrint & { project: string })[];
}

export interface ShoppingItem {
  name: string;
  note: string;
  url: string;
  qty: number;
  projects: { id: string; name: string; qty: number }[];
}

/** Пути — от папки проекта через «/». */
export interface ProjectDetails {
  folder: string;
  cover: string;
  assembly_file: string;
  wiring_file: string;
  steps: { text: string; done: boolean; image: string }[];
  wires: { from: string; to: string; color: string; note: string }[];
  /** `have_qty` — сколько есть на все комплекты; `have` ядро и старый телефон понимают как «есть всё». */
  parts: { name: string; qty: number; note: string; have: boolean; have_qty: number | null; url: string }[];
  /** Убранные файлы и 3D-сборка; ядро до 0.10.1 этих полей не знает. */
  hidden?: HiddenFile[];
  scene?: ScenePart[];
}

/** Файл, который больше не предлагают. */
export interface HiddenFile {
  file: string;
  plate: number | null;
}

/** Место детали в 3D: десятые доли миллиметра и градуса. */
export interface ScenePart {
  item: string;
  copy: number;
  position: [number, number, number];
  rotation: [number, number, number];
}

export interface ProjectFile {
  path: string;
  kind: 'model' | 'image' | 'document' | 'scheme' | 'other';
  size: number;
}

export interface FolderView {
  exists: boolean;
  files: ProjectFile[];
  truncated: boolean;
}

export interface Usage {
  used_g: number;
  seconds: number;
  spent: Money[];
}

/** Проект с итогами по привязанным печатям (считает ядро). */
export interface LabProject extends ProjectInput {
  id: string;
  details: ProjectDetails;
  plan: PrintPlan;
  created_at: string;
  updated_at: string;
  /** Вместе с браком; `partial` — часть веса или цены неизвестна, `estimated` — прикинута. */
  totals: Usage & { waste: Usage; remaining_g: number; prints: number; partial: boolean; estimated: boolean };
  progress: PlanProgress;
  materials: MaterialCheck[];
  missing: MissingPart[];
}

export interface NoteInput {
  kind: NoteKind;
  title: string;
  body: string;
  tags: string[];
  project_id: string | null;
  printer_id: string | null;
  spool_id: string | null;
  params: Record<string, string>;
  result: string;
  rating: number | null;
}

export interface LabNote extends NoteInput {
  id: string;
  created_at: string;
  updated_at: string;
}

export function getProjects(): Promise<LabProject[]> {
  return request('/lab/projects');
}

/** `version` — `updated_at` правимой записи или номер новой. */
export function saveProject(input: ProjectInput, id?: string, version?: string): Promise<LabProject> {
  return id
    ? request(`/lab/projects/${encodeURIComponent(id)}`, { method: 'PATCH', body: input, base: version })
    : request('/lab/projects', { method: 'POST', body: input, id: version });
}

export async function removeProject(id: string): Promise<void> {
  await request(`/lab/projects/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

export function getProjectFiles(id: string): Promise<FolderView> {
  return request(`/lab/projects/${encodeURIComponent(id)}/files`);
}

export function getProjectImage(id: string, path: string): Promise<Blob> {
  return fetchBlob(`/lab/projects/${encodeURIComponent(id)}/image?path=${encodeURIComponent(path)}`);
}

/** Картинка пластины из файла печати в папке проекта; у ненарезанного её может не быть. */
export function getPlateImage(id: string, path: string, plate: number | null): Promise<Blob> {
  return fetchBlob(`/lab/projects/${encodeURIComponent(id)}/image?path=${encodeURIComponent(path)}&plate=${plate ?? 1}`);
}

/** Модель для 3D: координаты вершин, по девять чисел на треугольник. */
export async function getMesh(id: string, path: string, plate?: number | null): Promise<Float32Array<ArrayBuffer>> {
  const query = `path=${encodeURIComponent(path)}${plate ? `&plate=${plate}` : ''}`;
  const blob = await fetchBlob(`/lab/projects/${encodeURIComponent(id)}/mesh?${query}`);
  return new Float32Array(await blob.arrayBuffer());
}

/** Файлы печати в папке проекта, разложенные по пластинам. */
export function findPlates(id: string): Promise<FoundPlate[]> {
  return request(`/lab/projects/${encodeURIComponent(id)}/plates`);
}

export function getProjectPrints(id: string): Promise<ProjectPrints> {
  return request(`/lab/projects/${encodeURIComponent(id)}/prints`);
}

/** «Собрать ещё раз»: новый проект без печатей, отметок и срока. */
export function copyProject(id: string, name: string): Promise<LabProject> {
  return request(`/lab/projects/${encodeURIComponent(id)}/copy`, { method: 'POST', body: { name }, id: crypto.randomUUID() });
}

export function getPrintInbox(): Promise<PrintInbox> {
  return request('/lab/prints');
}

/**
 * Решение по печати. `project_id: null` — «Ничья», сама она больше не привяжется.
 * `good: null` — считать по результату печати. `base` — `updated_at` открытой связи.
 */
export function setPrint(
  jobId: string,
  input: { project_id: string | null; plate_id: string | null; good: ItemCount[] | null },
  base?: string,
): Promise<void> {
  return request(`/lab/prints/${encodeURIComponent(jobId)}`, { method: 'PUT', body: input, base });
}

/** Недостающее из всех проектов «В работе». */
export function getShopping(): Promise<ShoppingItem[]> {
  return request('/lab/shopping');
}

/** Открывает папку проекта или файл из неё в системе; делает это ядро. */
export async function openProject(id: string, path?: string): Promise<void> {
  await request(`/lab/projects/${encodeURIComponent(id)}/open`, { method: 'POST', body: path ? { path } : {} });
}

export function getNotes(
  filter: { q?: string; kind?: NoteKind; projectId?: string } = {},
): Promise<LabNote[]> {
  const query = new URLSearchParams();
  if (filter.q) query.set('q', filter.q);
  if (filter.kind) query.set('kind', filter.kind);
  if (filter.projectId) query.set('project_id', filter.projectId);
  const suffix = query.size > 0 ? `?${query}` : '';
  return request(`/lab/notes${suffix}`);
}

/** `version` — `updated_at` правимой записи или номер новой. */
export function saveNote(input: NoteInput, id?: string, version?: string): Promise<LabNote> {
  return id
    ? request(`/lab/notes/${encodeURIComponent(id)}`, { method: 'PATCH', body: input, base: version })
    : request('/lab/notes', { method: 'POST', body: input, id: version });
}

export async function removeNote(id: string): Promise<void> {
  await request(`/lab/notes/${encodeURIComponent(id)}`, { method: 'DELETE' });
}
