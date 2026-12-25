/** Настройки самого телефона: на компьютер и другие телефоны не влияют. */
import { type Block, readHidden, readOrder, readTabs, type Section } from './tabs';

const KEY = 'pp.phone';

export interface Prefs {
  tabs: Section[];
  order: Block[];
  hidden: Block[];
  haptics: boolean;
  keep_awake: boolean;
  notify: boolean;
  lock: boolean;
  /** Камера на экране принтера развёрнута. */
  camera: boolean;
}

function read(): Prefs {
  let saved: Partial<Record<keyof Prefs, unknown>> = {};
  try {
    saved = JSON.parse(localStorage.getItem(KEY) ?? '{}') ?? {};
  } catch {
    // Испорченная запись: стандартные настройки.
  }
  const flag = (key: keyof Prefs, standard: boolean) => (typeof saved[key] === 'boolean' ? saved[key] : standard);
  return {
    tabs: readTabs(saved.tabs),
    order: readOrder(saved.order),
    hidden: readHidden(saved.hidden),
    haptics: flag('haptics', true),
    keep_awake: flag('keep_awake', true),
    notify: flag('notify', true),
    lock: flag('lock', false),
    camera: flag('camera', true),
  };
}

export const prefs = $state(read());

export function setPref<K extends keyof Prefs>(key: K, value: Prefs[K]): void {
  prefs[key] = value;
  localStorage.setItem(KEY, JSON.stringify(prefs));
}
