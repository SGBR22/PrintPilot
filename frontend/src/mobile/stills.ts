/** Кадры сцен: фон до запуска шейдера и миниатюры в настройках. */
import type { PhonePalette } from '$lib/api/types';

import layersDark from './stills/layers-dark.webp';
import layersLight from './stills/layers-light.webp';
import resinDark from './stills/resin-dark.webp';
import resinLight from './stills/resin-light.webp';
import titanDark from './stills/titan-dark.webp';
import titanLight from './stills/titan-light.webp';

export const THEME_STILLS: Record<PhonePalette, Record<'dark' | 'light', string>> = {
  layers: { dark: layersDark, light: layersLight },
  resin: { dark: resinDark, light: resinLight },
  titan: { dark: titanDark, light: titanLight },
};
