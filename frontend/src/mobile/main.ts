import { mount } from 'svelte';

import '@fontsource-variable/inter';
import '@fontsource-variable/jetbrains-mono';
import '@fontsource-variable/jura';
import '@fontsource-variable/literata';
import '@fontsource-variable/literata/wght-italic.css';
import '@fontsource-variable/manrope';
import '@fontsource-variable/playfair-display';
import '@fontsource-variable/raleway';
import '@fontsource-variable/tektur';

import '../app.css';
import './themes.css';
import './mobile.css';

import { setTransport } from '$lib/api/transport';
import { device } from '$lib/device';
import { showOwnSettings } from '$lib/stores/settings.svelte';
import { centerFonts } from '$lib/theme/fonts';

import Mobile from './Mobile.svelte';
import { call, onPhone } from './native';
import { phoneTransport } from './transport';

device.phone = true;
document.documentElement.dataset.mobile = '';

/** Отступы присылает Android: сверху, справа, снизу, слева, клавиатура. */
function applyInsets(text: string): void {
  const [top = 0, right = 0, bottom = 0, left = 0, keyboard = 0] = text.split(',').map(Number);
  const sides = { top, right, left, bottom: keyboard > 0 ? 0 : bottom };
  for (const [name, value] of Object.entries(sides)) document.documentElement.style.setProperty(`--safe-${name}`, `${value}px`);
  document.documentElement.style.setProperty('--keyboard', `${keyboard}px`);
  if (keyboard > 0) requestAnimationFrame(() => document.activeElement?.scrollIntoView({ block: 'center' }));
}

if (onPhone) {
  setTransport(phoneTransport);
  device.saveFile = (path, name) => call('save_file', { path, name });
  device.openUrl = (url) => call('plugin:opener|open_url', { url });
  (window as Window & { ppInsets?: typeof applyInsets }).ppInsets = applyInsets;
  void call<string>('insets').then(applyInsets, () => {});
}

showOwnSettings();
centerFonts();

export default mount(Mobile, { target: document.getElementById('app')! });
