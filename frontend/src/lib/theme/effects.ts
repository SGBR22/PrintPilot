/**
 * Тонкая настройка тем: что умеет каждая палитра и как она выглядит по умолчанию.
 *
 * В настройках ядра лежат только отличия от стандартного вида. Здесь они
 * складываются со стандартом и превращаются в атрибуты корня, которые читают
 * стили: `data-scene` — есть живой фон, `data-off` — выключенные эффекты.
 */
import type { EffectQuality, Palette, ThemeEffects, ThemeEffectsMap } from '$lib/api/types';

export const TOGGLES = ['scene', 'motion', 'cursor', 'frost', 'extras', 'cards', 'transitions'] as const;
export type EffectToggle = (typeof TOGGLES)[number];
export const SLIDERS = ['brightness', 'panel', 'speed'] as const;
export type EffectSlider = (typeof SLIDERS)[number];
export const SLIDER_MIN: Record<EffectSlider, number> = { brightness: 20, panel: 40, speed: 25 };
export const SLIDER_MAX: Record<EffectSlider, number> = { brightness: 100, panel: 100, speed: 200 };

export type Effects = Record<EffectToggle, boolean> & Record<EffectSlider, number> & { quality: EffectQuality };

/** Палитры, чей фон рисует `SceneStage`: рендер и лёгкое движение света. */
export const STILL_PALETTES: readonly Palette[] = [
  'atlas',
  'nothing',
  'glass',
  'blueprint',
  'terminal',
  'concrete',
  'carbon',
  'clay',
  'sumi',
];
export const CINEMA_PALETTES: readonly Palette[] = ['horizon', 'abyss', 'rain', 'polar', 'caliber'];

/** Чего у палитры нет: такие переключатели не показываются. */
const MISSING: Partial<Record<Palette, readonly EffectToggle[]>> = {
  caliber: ['cursor'],
};
const WITH_EXTRAS: readonly Palette[] = ['toon', 'hideout', 'caliber'];

export function supports(palette: Palette, toggle: EffectToggle): boolean {
  if (toggle === 'frost') return palette === 'glass';
  if (toggle === 'extras') return WITH_EXTRAS.includes(palette);
  return !MISSING[palette]?.includes(toggle);
}

export function defaultEffects(palette: Palette): Effects {
  return {
    scene: true,
    motion: true,
    cursor: true,
    frost: true,
    extras: true,
    cards: true,
    transitions: true,
    brightness: 100,
    // У «Стекла» прозрачность уже заложена в поверхность.
    panel: palette === 'glass' || palette === 'toon' ? 100 : palette === 'terminal' ? 94 : 88,
    speed: 100,
    quality: 'auto',
  };
}

export function resolveEffects(palette: Palette, all: ThemeEffectsMap): Effects {
  return { ...defaultEffects(palette), ...all[palette] };
}

/** Новый набор отличий: значение, равное стандартному, не хранится. */
export function withEffect<K extends keyof Effects>(
  all: ThemeEffectsMap,
  palette: Palette,
  key: K,
  value: Effects[K],
): ThemeEffectsMap {
  const own: ThemeEffects = { ...all[palette], [key]: value };
  if (value === defaultEffects(palette)[key]) delete own[key];
  return { ...all, [palette]: own };
}

/** Переносит настройку темы на корень документа. */
export function applyEffects(palette: Palette, all: ThemeEffectsMap, root: HTMLElement = document.documentElement): void {
  const fx = resolveEffects(palette, all);
  root.toggleAttribute('data-scene', fx.scene);
  root.dataset.off = TOGGLES.filter((toggle) => !fx[toggle]).join(' ');
  root.style.setProperty('--pp-panel', `${fx.panel}%`);
  root.style.setProperty('--pp-dim', String(1 - fx.brightness / 100));
  root.style.setProperty('--pp-speed', String(fx.speed / 100));
}
