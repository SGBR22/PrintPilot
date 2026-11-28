import { describe, expect, it } from 'vitest';

import {
  durationParts,
  formatDate,
  formatDateTime,
  formatDuration,
  formatMoney,
  formatNumber,
  formatPercent,
  formatPercentValue,
  shortenPath,
} from './format';

const UNITS = { day: 'd', hour: 'h', minute: 'm', second: 's' };

describe('durationParts', () => {
  it('раскладывает миллисекунды', () => {
    expect(durationParts(0)).toEqual({ days: 0, hours: 0, minutes: 0, seconds: 0 });
    expect(durationParts(61_000)).toEqual({ days: 0, hours: 0, minutes: 1, seconds: 1 });
    expect(durationParts(90_061_000)).toEqual({ days: 1, hours: 1, minutes: 1, seconds: 1 });
  });

  it('защищается от отрицательных и нечисловых значений', () => {
    expect(durationParts(-5).seconds).toBe(0);
    expect(durationParts(Number.NaN).seconds).toBe(0);
    expect(durationParts(Number.POSITIVE_INFINITY).seconds).toBe(0);
  });
});

describe('formatDuration', () => {
  it('показывает две старшие единицы', () => {
    expect(formatDuration(90_061_000, UNITS)).toBe('1d 1h');
    expect(formatDuration(3_723_000, UNITS)).toBe('1h 2m');
    expect(formatDuration(45_000, UNITS)).toBe('45s');
  });

  it('не показывает пустую строку для нуля', () => {
    expect(formatDuration(0, UNITS)).toBe('0s');
  });
});

describe('shortenPath', () => {
  it('оставляет короткий путь без изменений', () => {
    expect(shortenPath('C:/data/studio.sqlite3')).toBe('C:/data/studio.sqlite3');
  });

  it('сохраняет хвост пути и помечает пропуск', () => {
    const path = 'C:\\Users\\sergi\\AppData\\Local\\PrintPilot\\PrintPilot Studio\\data\\studio.sqlite3';
    const shortened = shortenPath(path, 30);
    expect(shortened.startsWith('…\\')).toBe(true);
    expect(shortened.endsWith('studio.sqlite3')).toBe(true);
    expect(shortened).toContain('data');
    expect(shortened.length).toBeLessThanOrEqual(30);
  });

  it('понимает пути с прямыми слэшами', () => {
    const shortened = shortenPath('/home/user/.local/share/PrintPilot/data/studio.sqlite3', 28);
    expect(shortened.startsWith('…/')).toBe(true);
    expect(shortened.endsWith('studio.sqlite3')).toBe(true);
  });
});

describe('formatDateTime', () => {
  it('возвращает прочерк для пустого и невалидного значения', () => {
    expect(formatDateTime(null, 'ru')).toBe('—');
    expect(formatDateTime('not-a-date', 'ru')).toBe('—');
  });

  it('форматирует ISO-строку', () => {
    const formatted = formatDateTime('2026-11-27T19:10:00Z', 'en');
    expect(formatted).not.toBe('—');
    expect(formatted).toMatch(/\d/);
  });
});

describe('formatNumber', () => {
  it('добавляет разделители разрядов', () => {
    expect(formatNumber(1234567, 'en')).toBe('1,234,567');
  });

  it('не падает на нечисловых значениях', () => {
    expect(formatNumber(Number.NaN, 'ru')).toBe('—');
  });
});

describe('formatDate', () => {
  it('показывает только дату', () => {
    const formatted = formatDate('2026-11-27T19:10:00Z', 'en');
    expect(formatted).toMatch(/2026/);
    expect(formatted).not.toMatch(/:/);
  });

  it('возвращает прочерк для пустого значения', () => {
    expect(formatDate(null, 'ru')).toBe('—');
  });
});

describe('formatMoney', () => {
  it('переводит минорные единицы в валюту', () => {
    const formatted = formatMoney(2490, 'rub', 'ru');
    expect(formatted).toContain('24,90');
    expect(formatted).toMatch(/₽|RUB/i);
  });

  it('не падает на нечисловой сумме', () => {
    expect(formatMoney(Number.NaN, 'rub', 'ru')).toBe('—');
  });
});

describe('formatPercent', () => {
  it('использует локализованный разделитель', () => {
    expect(formatPercent(61.2, 'ru')).toBe('61,2%');
    expect(formatPercent(61.2, 'en')).toBe('61.2%');
  });

  it('печатает целые значения без дробной части', () => {
    expect(formatPercent(74, 'ru')).toBe('74%');
    expect(formatPercent(74.04, 'en')).toBe('74%');
  });

  it('не падает на нечисловом значении', () => {
    expect(formatPercent(Number.NaN, 'ru')).toBe('—');
  });

  it('отдаёт число без знака процента для вёрстки', () => {
    expect(formatPercentValue(1.5, 'ru')).toBe('1,5');
  });
});
