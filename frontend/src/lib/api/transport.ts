/**
 * Чем запросы доходят до ядра. На компьютере — `fetch`, на телефоне — команды
 * оболочки (`src/mobile/transport.ts`): WebView не умеет закреплять сертификат.
 */
import { ensureEndpoint } from './endpoint';

export interface Outgoing {
  method: string;
  /** Байты — запись голоса, остальное — JSON. */
  body?: unknown;
  /** Версия записи, от которой сделана правка: чужая правка даёт `conflict`. */
  base?: string;
  /** Номер новой записи: повтор запроса не создаёт вторую. */
  id?: string;
  signal: AbortSignal;
}

export interface Transport {
  send(path: string, outgoing: Outgoing): Promise<{ status: number; text: string }>;
  blob(path: string): Promise<Response>;
  /** Отдаёт куски потока, пока он не оборвётся. */
  stream(path: string, signal: AbortSignal, onText: (text: string) => void): Promise<void>;
}

const API_PREFIX = '/api/v1';
const SESSION_HEADER = 'x-pp-session';

const web: Transport = {
  async send(path, { method, body, base, id, signal }) {
    // Первый запрос может стартовать раньше ответа Tauri-команды с адресом ядра.
    const { baseUrl, token } = await ensureEndpoint();
    const audio = body instanceof Uint8Array;
    const response = await fetch(`${baseUrl}${API_PREFIX}${path}`, {
      method,
      signal,
      headers: {
        'content-type': audio ? 'audio/wav' : 'application/json',
        [SESSION_HEADER]: token,
        ...(base ? { 'x-pp-base': base } : {}),
        ...(id ? { 'x-pp-id': id } : {}),
      },
      body: body === undefined ? undefined : audio ? (body as BodyInit) : JSON.stringify(body),
    });
    return { status: response.status, text: await response.text() };
  },

  async blob(path) {
    const { baseUrl, token } = await ensureEndpoint();
    return fetch(`${baseUrl}${API_PREFIX}${path}`, { headers: { [SESSION_HEADER]: token }, cache: 'no-store' });
  },

  async stream(path, signal, onText) {
    const { baseUrl, token } = await ensureEndpoint();
    const response = await fetch(`${baseUrl}${API_PREFIX}${path}`, {
      signal,
      headers: { [SESSION_HEADER]: token },
      cache: 'no-store',
    });
    if (!response.ok || !response.body) throw new Error('Stream unavailable');
    const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
    try {
      while (!signal.aborted) {
        const { done, value } = await reader.read();
        if (done) break;
        onText(value);
      }
    } finally {
      await reader.cancel().catch(() => {});
      reader.releaseLock();
    }
  },
};

let current = web;

export function transport(): Transport {
  return current;
}

/** Без аргумента возвращает `fetch`. */
export function setTransport(next: Transport = web): void {
  current = next;
}
