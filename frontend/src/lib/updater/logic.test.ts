import { describe, expect, it } from 'vitest';

import {
  classifyUpdateError,
  describeError,
  describeReleaseNotes,
  downloadRatio,
  isMajorUpdate,
  isNewerVersion,
} from './logic';

describe('describeReleaseNotes', () => {
  it('разбирает тело релиза в список пунктов', () => {
    const body = [
      '## Что внутри',
      '',
      '- склад катушек',
      '* автоматическое обновление',
      '• проверка подписи',
      '',
      '**Важно:** база не затрагивается.',
    ].join('\n');

    expect(describeReleaseNotes(body)).toEqual([
      'Что внутри',
      'склад катушек',
      'автоматическое обновление',
      'проверка подписи',
      'Важно: база не затрагивается.',
    ]);
  });

  it('убирает код-разметку и пустые строки', () => {
    expect(describeReleaseNotes('- шаг `npm run build`\n\n\n')).toEqual(['шаг npm run build']);
  });

  it('возвращает пустой список без текста', () => {
    expect(describeReleaseNotes('')).toEqual([]);
    expect(describeReleaseNotes(null)).toEqual([]);
    expect(describeReleaseNotes(undefined)).toEqual([]);
  });
});

describe('downloadRatio', () => {
  it('считает долю загрузки', () => {
    expect(downloadRatio({ downloaded: 50, total: 200 })).toBe(0.25);
  });

  it('не делит на неизвестный или нулевой размер', () => {
    expect(downloadRatio({ downloaded: 50, total: null })).toBeNull();
    expect(downloadRatio({ downloaded: 50, total: 0 })).toBeNull();
  });

  it('ограничивает диапазон', () => {
    expect(downloadRatio({ downloaded: 300, total: 200 })).toBe(1);
    expect(downloadRatio({ downloaded: -5, total: 200 })).toBe(0);
  });
});

describe('classifyUpdateError', () => {
  it('узнаёт отсутствие сети', () => {
    expect(classifyUpdateError(new Error('error sending request for url'))).toBe('offline');
    expect(classifyUpdateError(new Error('failed to fetch: dns error'))).toBe('offline');
  });

  it('узнаёт неверную подпись', () => {
    expect(
      classifyUpdateError(new Error('invalid signature: signature verification failed')),
    ).toBe('signature');
  });

  it('узнаёт ошибку сервера', () => {
    expect(classifyUpdateError(new Error('request failed with status 503'))).toBe('server');
  });

  it('узнаёт ошибку установки', () => {
    expect(classifyUpdateError(new Error('installer failed: access is denied'))).toBe('install');
  });

  it('узнаёт неподдерживаемую среду', () => {
    expect(classifyUpdateError(new Error('updater is not enabled'))).toBe('unsupported');
  });

  it('не додумывает причину', () => {
    expect(classifyUpdateError(new Error('что-то пошло не так'))).toBe('unknown');
    expect(classifyUpdateError(null)).toBe('unknown');
  });
});

describe('describeError', () => {
  it('достаёт текст из разных видов ошибок', () => {
    expect(describeError(new Error('boom'))).toBe('boom');
    expect(describeError('текст')).toBe('текст');
    expect(describeError({ message: 'из объекта' })).toBe('из объекта');
    expect(describeError(undefined)).toBe('');
  });
});

describe('isNewerVersion', () => {
  it('сравнивает номерные части', () => {
    expect(isNewerVersion('0.3.0-alpha', '0.2.0-alpha')).toBe(true);
    expect(isNewerVersion('0.2.1-alpha', '0.2.0-alpha')).toBe(true);
    expect(isNewerVersion('0.2.0-alpha', '0.2.0-alpha')).toBe(false);
    expect(isNewerVersion('0.1.9', '0.2.0')).toBe(false);
  });

  it('понимает префикс v и разное число частей', () => {
    expect(isNewerVersion('v0.3.0', '0.2')).toBe(true);
    expect(isNewerVersion('0.2', '0.2.0')).toBe(false);
  });

  it('стабильная версия новее предварительной', () => {
    expect(isNewerVersion('0.2.0', '0.2.0-alpha')).toBe(true);
    expect(isNewerVersion('0.2.0-alpha', '0.2.0')).toBe(false);
  });
});

describe('isMajorUpdate', () => {
  it('крупное — смена первой или второй цифры', () => {
    expect(isMajorUpdate('0.7.0', '0.6.3')).toBe(true);
    expect(isMajorUpdate('1.0.0', '0.9.9')).toBe(true);
    expect(isMajorUpdate('v0.7.0-rc.1', '0.6.3')).toBe(true);
    expect(isMajorUpdate('0.6.4', '0.6.3')).toBe(false);
    expect(isMajorUpdate('0.6.3', '0.7.0')).toBe(false);
  });
});
