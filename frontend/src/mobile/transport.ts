/** Доставка запросов через оболочку: шифрование и поиск компьютера — в Rust. */
import { Channel, invoke } from '@tauri-apps/api/core';

import type { Transport } from '$lib/api/transport';

import { toApiError } from './native';

let last = 0;

function aborted(): DOMException {
  return new DOMException('Aborted', 'AbortError');
}

/** Выполняет команду оболочки; отмена доходит до сети, а не только до экрана. */
async function cancellable<T>(command: string, args: Record<string, unknown>, signal: AbortSignal): Promise<T> {
  if (signal.aborted) throw aborted();
  const request = ++last;
  const stop = () => void invoke('core_cancel', { request }).catch(() => {});
  signal.addEventListener('abort', stop, { once: true });
  try {
    return await invoke<T>(command, { ...args, request });
  } catch (cause) {
    throw signal.aborted ? aborted() : toApiError(cause);
  } finally {
    signal.removeEventListener('abort', stop);
  }
}

function toBase64(bytes: Uint8Array): string {
  let text = '';
  // Кусками: у `fromCharCode` ограничено число аргументов.
  for (let at = 0; at < bytes.length; at += 0x8000) text += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  return btoa(text);
}

function whenVisible(signal: AbortSignal): Promise<void> {
  if (!document.hidden) return Promise.resolve();
  return new Promise((resolve) => {
    const check = () => {
      if (document.hidden && !signal.aborted) return;
      document.removeEventListener('visibilitychange', check);
      signal.removeEventListener('abort', check);
      resolve();
    };
    document.addEventListener('visibilitychange', check);
    signal.addEventListener('abort', check);
  });
}

export const phoneTransport: Transport = {
  async send(path, { method, body, base, id, signal }) {
    const audio = body instanceof Uint8Array ? toBase64(body) : undefined;
    const reply = await cancellable<{ status: number; body: string }>(
      'core_request',
      { method, path, body: audio === undefined && body !== undefined ? JSON.stringify(body) : undefined, audio, base, id },
      signal,
    );
    return { status: reply.status, text: reply.body };
  },

  async blob(path) {
    // Без своих заголовков: с ними WebView сначала шлёт лишний запрос OPTIONS.
    const response = await fetch(`http://core.localhost${path}`);
    if (response.status === 502) throw toApiError({ code: 'network', message: 'Core is unreachable' });
    return response;
  },

  async stream(path, signal, onText) {
    // В фоне поток не нужен: за печатью следит оболочка.
    await whenVisible(signal);
    const own = new AbortController();
    const stop = () => own.abort();
    const hide = () => document.hidden && own.abort();
    if (signal.aborted) return;
    signal.addEventListener('abort', stop, { once: true });
    document.addEventListener('visibilitychange', hide);
    const channel = new Channel<string>();
    channel.onmessage = onText;
    try {
      await cancellable('core_stream', { path, channel }, own.signal);
    } finally {
      signal.removeEventListener('abort', stop);
      document.removeEventListener('visibilitychange', hide);
    }
  },
};
