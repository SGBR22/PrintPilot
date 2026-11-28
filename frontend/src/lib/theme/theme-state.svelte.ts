/**
 * Текущая разрешённая тема как реактивное состояние.
 *
 * Нужна компонентам, которые считают цвета в JS (например, диаграмме
 * остатка): значение приходит из того же места, которое ставит `data-theme`,
 * поэтому интерфейс и расчёт цвета не расходятся.
 */

import type { ResolvedTheme } from './theme';

export const themeState = $state<{ resolved: ResolvedTheme }>({
  resolved: 'light',
});

/** Запоминает тему, применённую к документу. */
export function setResolvedTheme(theme: ResolvedTheme): void {
  themeState.resolved = theme;
}
