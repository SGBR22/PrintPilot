import { describe, expect, it } from 'vitest';

import { DEFAULT_ROUTE, parseHash, ROUTES, routeHref } from './router';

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
