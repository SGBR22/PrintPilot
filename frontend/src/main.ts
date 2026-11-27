import { mount } from 'svelte';

import App from './App.svelte';
import './app.css';
import { initEndpoint } from '$lib/api/endpoint';
import { initTheme } from '$lib/theme/theme';

initTheme();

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
