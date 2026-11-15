// Command source for the palette: navigation, actions, printers and spools.
// Everything is built from the application state at call time, so the list is never stale.
import { SECTIONS, SETTINGS_SECTIONS, buildHash } from '../core/router.js';
import { printerFreshness } from '../core/format.js';

const SPOOL_LIMIT = 30;

function spoolRemaining(spool) {
  const value = spool.weight_remaining !== undefined ? spool.weight_remaining : spool.weight_netto;
  return Number.isFinite(Number(value)) ? `${Math.round(Number(value))} г` : '—';
}

/**
 * @param {{getState: () => {printers?: any[], spools?: any[], theme?: string, density?: string},
 *   go: (hash: string) => void,
 *   actions: Record<string, (...args: any[]) => void>}} deps
 * @returns {(query: string) => Array<object>}
 */
export function createCommandSource({ getState, go, actions }) {
  return function getCommands(query = '') {
    const state = getState() || {};
    const commands = [];

    for (const section of SECTIONS) {
      commands.push({
        id: `go-${section.name}`, group: 'Переход', title: `Перейти: ${section.title}`, icon: section.icon,
        keywords: `${section.name} ${section.path}`, run: () => go(buildHash(section.name)),
      });
    }
    commands.push({
      id: 'go-history', group: 'Переход', title: 'Перейти: История заданий', icon: 'history',
      keywords: 'история журнал jobs history', run: () => go(buildHash('jobs', {}, { tab: 'history' })),
    });
    for (const item of SETTINGS_SECTIONS) {
      commands.push({
        id: `go-settings-${item.id}`, group: 'Переход', title: `Настройки: ${item.label}`, icon: 'sliders-horizontal',
        keywords: 'настройки settings', run: () => go(buildHash('settings', { section: item.id })),
      });
    }

    const dark = state.theme === 'dark';
    commands.push(
      { id: 'act-new-spool', group: 'Действия', title: 'Новая катушка', icon: 'plus', keywords: 'добавить spool материал', run: () => actions.openAddSpoolModal?.() },
      { id: 'act-add-printer', group: 'Действия', title: 'Добавить принтер', icon: 'plus', keywords: 'printer станок', run: () => actions.openAddPrinterModal?.() },
      { id: 'act-log-job', group: 'Действия', title: 'Учесть расход', icon: 'scale', keywords: 'записать печать задание списать', hint: 'N', run: () => actions.openLogJobModal?.() },
      { id: 'act-theme', group: 'Действия', title: dark ? 'Включить светлую тему' : 'Включить тёмную тему', icon: dark ? 'sun' : 'moon', keywords: 'тема оформление theme', run: () => actions.toggleTheme?.() },
      { id: 'act-density', group: 'Действия', title: state.density === 'compact' ? 'Обычная плотность' : 'Плотный режим', icon: 'list', keywords: 'плотность density компактно', run: () => actions.toggleDensity?.() },
      { id: 'act-notify', group: 'Действия', title: 'Настройки уведомлений', icon: 'bell', keywords: 'telegram webhook оповещения', run: () => actions.openNotifications?.() },
    );

    for (const printer of state.printers || []) {
      commands.push({
        id: `printer-${printer.id}`, group: 'Принтеры', title: printer.name || `Принтер ${printer.id}`,
        subtitle: printerFreshness(printer).label, icon: 'printer',
        keywords: `${printer.model || ''} ${printer.kinematics || ''}`, run: () => go(buildHash('printers', { id: printer.id })),
      });
    }

    // Spools only appear once the user types something, so the empty palette stays short.
    if (String(query).trim().length >= 2) {
      (state.spools || []).filter(spool => !spool.is_archived).slice(0, SPOOL_LIMIT * 10).forEach(spool => {
        commands.push({
          id: `spool-${spool.id}`, group: 'Катушки',
          title: [spool.brand, spool.material, spool.color_name ? `· ${spool.color_name}` : ''].filter(Boolean).join(' '),
          subtitle: spoolRemaining(spool), icon: 'disc-3', keywords: '',
          run: () => actions.focusSpool?.(spool),
        });
      });
    }
    return commands;
  };
}
