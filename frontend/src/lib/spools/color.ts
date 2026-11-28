/**
 * Цвет материала для диаграммы.
 *
 * Филамент бывает почти белым и почти чёрным. Если рисовать сегменты ровно
 * тем цветом, который указал пользователь, на светлой теме белая катушка
 * исчезает, а на тёмной — чёрная. Поэтому цвет для индикатора смещается к
 * чернилам темы до тех пор, пока контраст не станет читаемым. Сам оттенок
 * при этом сохраняется: пользователь видит свой цвет, а не подменённый.
 */

/** Разобранный цвет. */
export interface Rgb {
  r: number;
  g: number;
  b: number;
}

/** Тема, в которой рисуется индикатор. */
export type RingTheme = 'light' | 'dark';

/** Минимальная различимость на светлой теме (белый фон). */
export const LIGHT_MAX_LUMINANCE = 0.65;
/** Максимальная яркость на тёмной теме (чёрный фон). */
export const DARK_MIN_LUMINANCE = 0.22;
/** Доля подмешивания чернил темы за одну итерацию. */
const MIX_STEP = 0.18;
/** Сколько итераций допускается: больше не требуется для любого оттенка. */
const MAX_STEPS = 8;

const INK_LIGHT: Rgb = { r: 0x0a, g: 0x0a, b: 0x0a };
const INK_DARK: Rgb = { r: 0xf2, g: 0xf2, b: 0xf0 };

/** Разбирает `#rrggbb`; неверный ввод даёт нейтральный серый. */
export function parseHex(hex: string): Rgb {
  const match = /^#([0-9a-f]{6})$/i.exec(hex.trim());
  if (!match) return { r: 0x6b, g: 0x6b, b: 0x68 };
  const value = Number.parseInt(match[1] as string, 16);
  return {
    r: (value >> 16) & 0xff,
    g: (value >> 8) & 0xff,
    b: value & 0xff,
  };
}

/** Собирает `#rrggbb`. */
export function toHex({ r, g, b }: Rgb): string {
  const part = (channel: number): string =>
    Math.max(0, Math.min(255, Math.round(channel)))
      .toString(16)
      .padStart(2, '0');
  return `#${part(r)}${part(g)}${part(b)}`;
}

/** Относительная яркость по WCAG. */
export function relativeLuminance({ r, g, b }: Rgb): number {
  const channel = (value: number): number => {
    const normalized = value / 255;
    return normalized <= 0.03928
      ? normalized / 12.92
      : ((normalized + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b);
}

function mix(from: Rgb, to: Rgb, amount: number): Rgb {
  return {
    r: from.r + (to.r - from.r) * amount,
    g: from.g + (to.g - from.g) * amount,
    b: from.b + (to.b - from.b) * amount,
  };
}

/**
 * Цвет сегментов диаграммы, читаемый на текущей теме.
 *
 * Возвращает исходный цвет, если он уже различим, иначе — тот же оттенок,
 * подмешанный к чернилам темы.
 */
export function ringColor(hex: string, theme: RingTheme): string {
  let color = parseHex(hex);
  const ink = theme === 'light' ? INK_LIGHT : INK_DARK;

  for (let step = 0; step < MAX_STEPS; step += 1) {
    const luminance = relativeLuminance(color);
    const tooLight = theme === 'light' && luminance > LIGHT_MAX_LUMINANCE;
    const tooDark = theme === 'dark' && luminance < DARK_MIN_LUMINANCE;
    if (!tooLight && !tooDark) break;
    color = mix(color, ink, MIX_STEP);
  }

  return toHex(color);
}
