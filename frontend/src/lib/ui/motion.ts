/**
 * Единая проверка режима уменьшенной анимации.
 *
 * Настройка приложения (`reduce_motion`) выставляет `data-motion="reduced"`
 * на корне документа, а системная настройка приходит через media query.
 * JS-анимации (счётчики) обязаны учитывать оба источника.
 */
export function prefersReducedMotion(): boolean {
  if (typeof window === 'undefined' || typeof document === 'undefined') return true;
  if (document.documentElement.dataset.motion === 'reduced') return true;
  return window.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false;
}
