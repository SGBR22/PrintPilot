/**
 * Контракт палитр: контраст WCAG в каждой палитре и режиме и отсутствие
 * фиолетовых оттенков (AGENTS.md §5). Значения читаются прямо из tokens.css.
 */
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

import { describe, expect, it } from 'vitest';

const css = readFileSync(fileURLToPath(new URL('./tokens.css', import.meta.url)), 'utf-8')
  .split(String.fromCharCode(13))
  .join('');

function block(selector: string): Record<string, string> {
  const start = css.indexOf(`\n${selector} {`);
  if (start < 0) throw new Error(`нет блока ${selector}`);
  const body = css.slice(start, css.indexOf('}', start));
  return Object.fromEntries(
    [...body.matchAll(/(--pp-[\w-]+):\s*(#[0-9a-f]{6})\s*;/gi)].map((m) => [m[1], m[2]]),
  );
}

const atlasLight = block(":root,\n[data-palette='atlas']");
const nothingLight = block("[data-palette='nothing']");
const glassLight = block("[data-palette='glass']");
const glassDark = { ...glassLight, ...block("[data-palette='glass'][data-theme='dark']") };
const blueprintLight = block("[data-palette='blueprint']");

/** У «Стекла» поверхность полупрозрачна: контраст считается по её сплошному эквиваленту. */
function opaque(tokens: Record<string, string>): Record<string, string> {
  return { ...tokens, '--pp-surface': tokens['--pp-surface-opaque']! };
}
const PALETTES = {
  'atlas/light': atlasLight,
  'atlas/dark': { ...atlasLight, ...block("[data-theme='dark']") },
  'nothing/light': nothingLight,
  'nothing/dark': { ...nothingLight, ...block("[data-palette='nothing'][data-theme='dark']") },
  'glass/light': opaque(glassLight),
  'glass/dark': opaque(glassDark),
  'blueprint/light': blueprintLight,
  'blueprint/dark': { ...blueprintLight, ...block("[data-palette='blueprint'][data-theme='dark']") },
  'terminal/light': block("[data-palette='terminal']"),
  'terminal/dark': { ...block("[data-palette='terminal']"), ...block("[data-palette='terminal'][data-theme='dark']") },
  'concrete/light': block("[data-palette='concrete']"),
  'concrete/dark': { ...block("[data-palette='concrete']"), ...block("[data-palette='concrete'][data-theme='dark']") },
  'carbon/light': block("[data-palette='carbon']"),
  'carbon/dark': { ...block("[data-palette='carbon']"), ...block("[data-palette='carbon'][data-theme='dark']") },
  'clay/light': block("[data-palette='clay']"),
  'clay/dark': { ...block("[data-palette='clay']"), ...block("[data-palette='clay'][data-theme='dark']") },
  'sumi/light': block("[data-palette='sumi']"),
  'sumi/dark': { ...block("[data-palette='sumi']"), ...block("[data-palette='sumi'][data-theme='dark']") },
  'toon/light': block("[data-palette='toon']"),
  'toon/dark': { ...block("[data-palette='toon']"), ...block("[data-palette='toon'][data-theme='dark']") },
  'hideout/light': block("[data-palette='hideout']"),
  'hideout/dark': { ...block("[data-palette='hideout']"), ...block("[data-palette='hideout'][data-theme='dark']") },
  'horizon/light': block("[data-palette='horizon']"),
  'horizon/dark': { ...block("[data-palette='horizon']"), ...block("[data-palette='horizon'][data-theme='dark']") },
  'abyss/light': block("[data-palette='abyss']"),
  'abyss/dark': { ...block("[data-palette='abyss']"), ...block("[data-palette='abyss'][data-theme='dark']") },
  'rain/light': block("[data-palette='rain']"),
  'rain/dark': { ...block("[data-palette='rain']"), ...block("[data-palette='rain'][data-theme='dark']") },
  'polar/light': block("[data-palette='polar']"),
  'polar/dark': { ...block("[data-palette='polar']"), ...block("[data-palette='polar'][data-theme='dark']") },
  'caliber/light': block("[data-palette='caliber']"),
  'caliber/dark': { ...block("[data-palette='caliber']"), ...block("[data-palette='caliber'][data-theme='dark']") },
} as const;

function channel(value: number): number {
  const c = value / 255;
  return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

function luminance(hex: string): number {
  const n = Number.parseInt(hex.slice(1), 16);
  return 0.2126 * channel((n >> 16) & 255) + 0.7152 * channel((n >> 8) & 255) + 0.0722 * channel(n & 255);
}

function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

function hue(hex: string): number | null {
  const n = Number.parseInt(hex.slice(1), 16);
  const [r, g, b] = [(n >> 16) & 255, (n >> 8) & 255, n & 255].map((v) => v / 255) as [number, number, number];
  const max = Math.max(r, g, b);
  const d = max - Math.min(r, g, b);
  if (d < 0.08) return null; // почти серый: оттенок не важен
  const h = max === r ? ((g - b) / d) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return (h * 60 + 360) % 360;
}

const TEXT_PAIRS = [
  ['--pp-ink', '--pp-bg'],
  ['--pp-ink', '--pp-surface'],
  ['--pp-ink-soft', '--pp-surface'],
  ['--pp-ink-muted', '--pp-bg'],
  ['--pp-ink-muted', '--pp-surface'],
  ['--pp-accent', '--pp-surface'],
  ['--pp-accent-ink', '--pp-accent'],
  ['--pp-danger', '--pp-surface'],
  ['--pp-danger-ink', '--pp-danger'],
  ['--pp-ink-inverse', '--pp-surface-inverse'],
] as const;

describe.each(Object.entries(PALETTES))('палитра %s', (name, tokens) => {
  it.each(TEXT_PAIRS)('%s на %s — не ниже AA', (fg, bg) => {
    const [a, b] = [tokens[fg], tokens[bg]];
    expect(a, `${name}: нет ${fg}`).toBeDefined();
    expect(b, `${name}: нет ${bg}`).toBeDefined();
    expect(contrast(a!, b!)).toBeGreaterThanOrEqual(4.5);
  });

  it.each([
    '--pp-success',
    '--pp-warning',
    '--pp-data-1',
    '--pp-data-2',
    '--pp-data-3',
    '--pp-data-4',
    '--pp-data-5',
  ] as const)('%s различим на поверхности (не ниже 3:1)', (token) => {
    const value = (tokens as Record<string, string | undefined>)[token];
    expect(value, `${name}: нет ${token}`).toBeDefined();
    expect(contrast(value!, tokens['--pp-surface']!)).toBeGreaterThanOrEqual(3);
  });

  it('без фиолетовых оттенков', () => {
    for (const [token, value] of Object.entries(tokens)) {
      const h = hue(value);
      expect(h !== null && h >= 270 && h <= 330, `${token} ${value}`).toBe(false);
    }
  });
});

describe('палитра «Атлас»', () => {
  it.each(['atlas/light', 'atlas/dark'] as const)('основной текст %s — не ниже 7:1', (name) => {
    const tokens = PALETTES[name];
    expect(contrast(tokens['--pp-ink']!, tokens['--pp-bg']!)).toBeGreaterThanOrEqual(7);
  });
});

describe('палитра «Стекло»', () => {
  it.each(['glass/light', 'glass/dark'] as const)('текст читается прямо на обоях %s', (name) => {
    const tokens = PALETTES[name] as Record<string, string>;
    for (const wall of ['--pp-wall-1', '--pp-wall-2', '--pp-wall-3']) {
      expect(tokens[wall], wall).toBeDefined();
      expect(contrast(tokens['--pp-ink']!, tokens[wall]!), wall).toBeGreaterThanOrEqual(7);
      expect(contrast(tokens['--pp-ink-muted']!, tokens[wall]!), wall).toBeGreaterThanOrEqual(4.5);
    }
  });
});
