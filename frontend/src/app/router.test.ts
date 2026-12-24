import { describe, expect, it } from 'vitest';

import { DEFAULT_ROUTE, labHref,
  parseHash,
  parseLabProjectId, parsePrinterId, printerHref, ROUTES, routeHref } from './router';
import { amsImportHref, parseAmsImportPrinterId, routeSection } from './router';
import { parseSettingsTab, settingsHref, SETTINGS_TABS } from './router';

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

describe('ams-import route', () => {
  it('экран импорта — отдельный маршрут с идентификатором принтера', () => {
    expect(parseHash('#/ams-import/abc')).toBe('ams-import');
    expect(parseHash('#/ams-import/abc?x=1')).toBe('ams-import');
    expect(parseAmsImportPrinterId('#/ams-import/abc')).toBe('abc');
    expect(parseAmsImportPrinterId('#/ams-import/a%20b')).toBe('a b');
    expect(parseAmsImportPrinterId('#/ams-import')).toBeNull();
    expect(parseAmsImportPrinterId('#/ams-import/')).toBeNull();
    expect(parseAmsImportPrinterId('#/printers/abc')).toBeNull();
    expect(amsImportHref('a b')).toBe('#/ams-import/a%20b');
  });

  it('импорт относится к разделу принтеров в навигации', () => {
    expect(routeSection('ams-import')).toBe('printers');
    expect(routeSection('settings')).toBe('settings');
    expect(routeSection('materials')).toBe('materials');
  });
});

describe('вкладки настроек', () => {
  it('каждая вкладка — раздел настроек со своим адресом', () => {
    for (const tab of SETTINGS_TABS) {
      expect(parseHash(settingsHref(tab))).toBe('settings');
      expect(parseSettingsTab(settingsHref(tab))).toBe(tab);
    }
  });

  it('без вкладки и с неизвестной вкладкой открывается «Оформление»', () => {
    expect(parseSettingsTab('#/settings')).toBe('appearance');
    expect(parseSettingsTab('#/settings/nope')).toBe('appearance');
    expect(parseSettingsTab('#/dashboard')).toBe('appearance');
  });

  it('старые ссылки на вкладки работают', () => {
    expect(parseHash('#/settings/diagnostics')).toBe('settings');
    expect(parseSettingsTab('#/settings/Diagnostics')).toBe('system');
    expect(parseSettingsTab('#/settings/updates')).toBe('system');
    expect(parseSettingsTab('#/settings/interface')).toBe('appearance');
  });
});

describe('lab project address', () => {
  it('opens the gallery or one project', () => {
    expect(parseHash('#/lab/AbC-1')).toBe('lab');
    expect(parseLabProjectId(labHref('AbC-1'))).toBe('AbC-1');
    expect(parseLabProjectId('#/lab')).toBeNull();
    expect(parseLabProjectId('#/lab/a/b')).toBeNull();
  });
});
