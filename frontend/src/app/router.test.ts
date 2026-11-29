import { describe, expect, it } from 'vitest';

import { DEFAULT_ROUTE, parseHash, parsePrinterId, printerHref, ROUTES, routeHref } from './router';

describe('parseHash', () => {
  it('распознаёт все объявленные маршруты', () => {
    for (const route of ROUTES) {
      expect(parseHash(`#/${route}`)).toBe(route);
      expect(parseHash(`#${route}`)).toBe(route);
    }
  });

  it('возвращает обзор для пустого хеша', () => {
    expect(parseHash('')).toBe(DEFAULT_ROUTE);
    expect(parseHash('#')).toBe(DEFAULT_ROUTE);
    expect(parseHash('#/')).toBe(DEFAULT_ROUTE);
  });

  it('неизвестный маршрут даёт not-found', () => {
    expect(parseHash('#/reports')).toBe('not-found');
    expect(parseHash('#/dashboard/extra')).toBe('not-found');
  });

  it('игнорирует query-строку и регистр', () => {
    expect(parseHash('#/Settings')).toBe('settings');
    expect(parseHash('#/printers?tab=ams')).toBe('printers');
  });
});

describe('routeHref', () => {
  it('строит ссылку с ведущим #/', () => {
    expect(routeHref('dashboard')).toBe('#/dashboard');
    expect(routeHref('not-found')).toBe('#/not-found');
  });
});

describe('printer route', () => {
  it('раздел принтеров остаётся printers и для рабочего места', () => {
    expect(parseHash('#/printers/abc')).toBe('printers');
    expect(parseHash('#/printers/abc?tab=ams')).toBe('printers');
    expect(parseHash('#/printers/abc/extra')).toBe('printers');
  });

  it('идентификатор достаётся из адреса и кодируется обратно', () => {
    expect(parsePrinterId('#/printers/abc')).toBe('abc');
    expect(parsePrinterId('#/printers/a%20b')).toBe('a b');
    expect(parsePrinterId('#/printers')).toBeNull();
    expect(parsePrinterId('#/printers/')).toBeNull();
    expect(parsePrinterId('#/printers/a/b')).toBeNull();
    expect(parsePrinterId('#/dashboard')).toBeNull();
    expect(printerHref('a b')).toBe('#/printers/a%20b');
  });
});
