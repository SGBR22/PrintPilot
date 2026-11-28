import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { getHealth, getSettings, patchSettings } from './client';
import { resetEndpoint, setEndpoint } from './endpoint';
import { ApiError, errorMessageKey, normaliseCode } from './errors';

const SETTINGS_BODY = {
  schema_version: 1,
  values: {
    theme: 'dark',
    locale: 'en',
    sidebar_collapsed: true,
    reduce_motion: false,
    telemetry_enabled: false,
  },
  updated_at: '2026-11-27T19:10:00Z',
};

function jsonResponse(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

type FetchCall = [string, RequestInit];

beforeEach(() => {
  setEndpoint({ baseUrl: 'http://core.test', token: 'session-token', desktop: true });
});

afterEach(() => {
  resetEndpoint();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('api client', () => {
  it('инициализирует адрес лениво, если initEndpoint ещё не завершился', async () => {
    resetEndpoint();
    const fetchMock = vi.fn(async () =>
      jsonResponse(200, {
        status: 'ok',
        version: '0.1.0-alpha',
        uptime_ms: 1,
        started_at: '2026-11-27T19:10:00Z',
        db: { path: 'x', journal_mode: 'wal', migrations_applied: 1, events: 0 },
      }),
    );
    vi.stubGlobal('fetch', fetchMock);

    await getHealth();

    const call = fetchMock.mock.calls[0] as unknown as FetchCall;
    expect(call[0]).toBe('http://127.0.0.1:8787/api/v1/meta/health');
  });

  it('шлёт токен сессии и разбирает ответ', async () => {
    const fetchMock = vi.fn(async () => jsonResponse(200, SETTINGS_BODY));
    vi.stubGlobal('fetch', fetchMock);

    const response = await getSettings();
    expect(response.values.theme).toBe('dark');

    const call = fetchMock.mock.calls[0] as unknown as FetchCall;
    expect(call[0]).toBe('http://core.test/api/v1/settings');
    const headers = call[1].headers as Record<string, string>;
    expect(headers['x-pp-session']).toBe('session-token');
  });

  it('отправляет PATCH с телом', async () => {
    const fetchMock = vi.fn(async () => jsonResponse(200, SETTINGS_BODY));
    vi.stubGlobal('fetch', fetchMock);

    await patchSettings({ theme: 'dark' });

    const call = fetchMock.mock.calls[0] as unknown as FetchCall;
    expect(call[1].method).toBe('PATCH');
    expect(JSON.parse(String(call[1].body))).toEqual({ theme: 'dark' });
  });

  it('преобразует ошибку валидации в ApiError с кодом', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        jsonResponse(422, {
          error: { code: 'validation_error', message: 'invalid value for setting `theme`' },
        }),
      ),
    );

    await expect(patchSettings({ theme: 'neon' as never })).rejects.toMatchObject({
      code: 'validation_error',
      status: 422,
    });
  });

  it('преобразует 401 в unauthorized даже без тела', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response(null, { status: 401 })));

    await expect(getHealth()).rejects.toMatchObject({ code: 'unauthorized' });
  });

  it('преобразует сетевой сбой в ApiError network', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        throw new TypeError('failed to fetch');
      }),
    );

    const error = await getHealth().catch((cause: unknown) => cause);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).code).toBe('network');
    expect(errorMessageKey(error)).toBe('error.network');
  });

  it('сообщает о таймауте', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        const abortError = new Error('aborted');
        abortError.name = 'AbortError';
        throw abortError;
      }),
    );

    await expect(getHealth()).rejects.toMatchObject({ code: 'timeout' });
  });
});

describe('error helpers', () => {
  it('нормализует неизвестные коды по HTTP-статусу', () => {
    expect(normaliseCode(undefined, 401)).toBe('unauthorized');
    expect(normaliseCode(undefined, 422)).toBe('validation_error');
    expect(normaliseCode(undefined, 404)).toBe('not_found');
    expect(normaliseCode(undefined, 500)).toBe('internal');
    expect(normaliseCode('timeout', 200)).toBe('timeout');
  });

  it('маппит коды на ключи локализации', () => {
    expect(errorMessageKey(new ApiError('internal', 'boom'))).toBe('error.internal');
    expect(errorMessageKey(new Error('boom'))).toBe('error.internal');
  });
});
