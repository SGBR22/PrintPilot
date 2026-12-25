/**
 * Определение адреса ядра.
 *
 * В десктопном приложении адрес и токен сессии выдаёт Tauri-команда
 * `bootstrap_info`. В браузере (`npm run dev:web` + `pp-serve`) используется
 * пара `VITE_API_BASE_URL` / `VITE_API_TOKEN` из `.env.local`.
 */

export interface EndpointInfo {
  baseUrl: string;
  token: string;
  desktop: boolean;
}

interface TauriBootstrapPayload {
  api_base_url: string;
  session_token: string;
  app_version: string;
  is_desktop: boolean;
}

const FALLBACK_BASE_URL = 'http://127.0.0.1:8787';

let current: EndpointInfo | null = null;
let initialising: Promise<EndpointInfo> | null = null;

/**
 * Возвращает адрес ядра, при необходимости дожидаясь инициализации.
 *
 * Первый запрос интерфейса может произойти раньше, чем Tauri-команда
 * `bootstrap_info` ответит, поэтому клиент обязан дождаться адреса, а не падать.
 */
export async function ensureEndpoint(): Promise<EndpointInfo> {
  if (current) return current;
  return initEndpoint();
}

/** Возвращает текущий адрес ядра; инициализируется один раз при старте. */
export async function initEndpoint(): Promise<EndpointInfo> {
  if (current) return current;
  if (initialising) return initialising;

  initialising = resolveEndpoint()
    .then((info) => {
      current = info;
      return info;
    })
    .finally(() => {
      initialising = null;
    });

  return initialising;
}

async function resolveEndpoint(): Promise<EndpointInfo> {
  const fromTauri = await tryTauriBootstrap();
  if (fromTauri) return fromTauri;

  const env = import.meta.env as Record<string, string | undefined>;
  return {
    baseUrl: env.VITE_API_BASE_URL?.replace(/\/$/, '') ?? FALLBACK_BASE_URL,
    token: env.VITE_API_TOKEN ?? '',
    desktop: false,
  };
}

/** Текущий адрес; бросает, если `initEndpoint` ещё не вызывался. */
export function endpoint(): EndpointInfo {
  if (!current) throw new Error('API endpoint is not initialised');
  return current;
}

/** Подмена адреса — только для тестов и диагностических экранов. */
export function setEndpoint(next: EndpointInfo): void {
  current = next;
  initialising = null;
}

/** Сбрасывает адрес (используется в тестах). */
export function resetEndpoint(): void {
  current = null;
  initialising = null;
}

/** Системное окно выбора папки; в браузере его нет — путь вводят руками. */
export async function pickFolder(): Promise<string | null> {
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<string | null>('pick_folder');
}

/** Системное окно выбора файлов проекта: пути от его папки, `null` — файл лежит вне её. */
export async function pickFiles(folder: string): Promise<(string | null)[]> {
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<(string | null)[]>('pick_files', { folder });
}

/** Открывает ссылку в системном браузере; вне оболочки хватает обычной ссылки. */
export async function openLink(url: string): Promise<void> {
  const { invoke } = await import('@tauri-apps/api/core');
  await invoke('open_link', { url: new URL(url).href });
}

async function tryTauriBootstrap(): Promise<EndpointInfo | null> {
  if (typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window)) {
    return null;
  }
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    const payload = await invoke<TauriBootstrapPayload>('bootstrap_info');
    if (!payload.api_base_url || !payload.session_token) return null;
    return {
      baseUrl: payload.api_base_url,
      token: payload.session_token,
      desktop: payload.is_desktop,
    };
  } catch (error) {
    console.error('Не удалось получить параметры ядра от оболочки', error);
    return null;
  }
}
