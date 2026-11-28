import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  createSpool,
  deleteSpool,
  getHealth,
  getSettings,
  getSpools,
  patchSettings,
  updateSpool,
} from './client';
import { resetEndpoint, setEndpoint } from './endpoint';
import { ApiError, errorMessageKey, normaliseCode } from './errors';
import type { SpoolInput } from './types';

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

const SPOOL_INPUT: SpoolInput = {
  manufacturer: 'Bambu Lab',
  name: 'PLA Basic',
  material: 'pla',
  color_hex: '#ff8a00',
  color_name: 'Orange',
  nominal_weight_g: 1000,
  remaining_weight_g: 400,
  purchase_cost: { amount_minor: 2490, currency: 'rub' },
  note: null,
};

describe('spool endpoints', () => {
  it('читает склад вместе со сводкой', async () => {
    const fetchMock = vi.fn(async () =>
      jsonResponse(200, {
        items: [],
        summary: { count: 0, remaining_total_g: 0, nominal_total_g: 0, remaining_percent: 0 },
      }),
    );
    vi.stubGlobal('fetch', fetchMock);

    const response = await getSpools();
    expect(response.summary.count).toBe(0);

    const call = fetchMock.mock.calls[0] as unknown as FetchCall;
    expect(call[0]).toBe('http://core.test/api/v1/spools');
    expect(call[1].method).toBe('GET');
  });

  it('создаёт катушку методом POST', async () => {
    const fetchMock = vi.fn(async () => jsonResponse(201, { id: 'spool-1', ...SPOOL_INPUT }));
    vi.stubGlobal('fetch', fetchMock);

    const created = await createSpool(SPOOL_INPUT);
    expect(created.id).toBe('spool-1');

    const call = fetchMock.mock.calls[0] as unknown as FetchCall;
    expect(call[0]).toBe('http://core.test/api/v1/spools');
    expect(call[1].method).toBe('POST');
    expect(JSON.parse(String(call[1].body))).toEqual(SPOOL_INPUT);
  });

  it('обновляет катушку методом PATCH по её идентификатору', async () => {
    const fetchMock = vi.fn(async () => jsonResponse(200, { id: 'spool 1/x', ...SPOOL_INPUT }));
    vi.stubGlobal('fetch', fetchMock);

    await updateSpool('spool 1/x', SPOOL_INPUT);

    const call = fetchMock.mock.calls[0] as unknown as FetchCall;
    expect(call[0]).toBe('http://core.test/api/v1/spools/spool%201%2Fx');
    expect(call[1].method).toBe('PATCH');
  });

  it('удаляет катушку и принимает ответ без тела', async () => {
    const fetchMock = vi.fn(async () => new Response(null, { status: 204 }));
    vi.stubGlobal('fetch', fetchMock);

    await expect(deleteSpool('spool-1')).resolves.toBeUndefined();

    const call = fetchMock.mock.calls[0] as unknown as FetchCall;
    expect(call[0]).toBe('http://core.test/api/v1/spools/spool-1');
    expect(call[1].method).toBe('DELETE');
  });

  it('пробрасывает ошибку валидации от ядра', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        jsonResponse(422, {
          error: {
            code: 'validation_error',
            message: 'invalid spool field `remaining_weight_g`: too large',
          },
        }),
      ),
    );

    const error = await createSpool(SPOOL_INPUT).catch((cause: unknown) => cause);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).code).toBe('validation_error');
    expect((error as ApiError).message).toContain('remaining_weight_g');
  });
});

describe('error helpers', () => {  it('нормализует неизвестные коды по HTTP-статусу', () => {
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
