import { mount } from 'svelte';

import '@fontsource-variable/inter';
import '@fontsource-variable/jetbrains-mono';
import '@fontsource-variable/literata/opsz.css';
import '@fontsource-variable/literata/opsz-italic.css';
import '@fontsource-variable/shantell-sans/bnce.css';
import '@fontsource-variable/jura';
import '@fontsource-variable/manrope';
import '@fontsource-variable/playfair-display';
import '@fontsource-variable/playfair-display/wght-italic.css';
import '@fontsource-variable/raleway';
import '@fontsource-variable/tektur';

import App from './App.svelte';
import '$lib/theme/fonts.css';
import './app.css';
import { initEndpoint, openLink } from '$lib/api/endpoint';
import { device } from '$lib/device';
import { centerFonts } from '$lib/theme/fonts';
import { initTheme } from '$lib/theme/theme';

centerFonts();
initTheme();
if ('__TAURI_INTERNALS__' in window) device.openUrl = openLink;

// Адрес ядра нужен до первых запросов; ошибка не блокирует отрисовку —
// интерфейс покажет офлайн-состояние.
void initEndpoint().catch((error: unknown) => {
  console.error('Не удалось определить адрес ядра', error);
});

const target = document.getElementById('app');
if (!target) {
  throw new Error('Не найден корневой элемент #app');
}

const app = mount(App, { target });

export default app;
