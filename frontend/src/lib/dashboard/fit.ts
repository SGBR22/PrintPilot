/**
 * Сколько строк списка влезает в его высоту: виджеты не прокручиваются,
 * остальное уходит в «и ещё K». Возвращает функцию отписки для `$effect`.
 */
export function observeFit(list: HTMLElement, onfit: (count: number) => void): () => void {
  const measure = () => {
    const row = list.querySelector<HTMLElement>(':scope > li');
    if (!row) return;
    const style = getComputedStyle(list);
    const gap = Number.parseFloat(style.rowGap) || 0;
    // Не getBoundingClientRect: пока карточка появляется, она сжата анимацией.
    const step = row.offsetHeight + gap;
    // Сетка карточек: строк × колонок; обычный список — одна колонка.
    const columns = style.display === 'grid' ? style.gridTemplateColumns.split(' ').filter(Boolean).length : 1;
    if (step > 0) onfit(Math.max(1, Math.floor((list.clientHeight + gap) / step)) * Math.max(1, columns));
  };
  measure();
  const observer = new ResizeObserver(measure);
  observer.observe(list);
  return () => observer.disconnect();
}

/** Видимая часть и сколько скрыто; последнее место уходит под «ещё K». */
export function fitSlice<T>(items: readonly T[], fit: number): { shown: T[]; hidden: number } {
  const shown = items.length > fit ? items.slice(0, Math.max(1, fit - 1)) : items.slice();
  return { shown, hidden: items.length - shown.length };
}

/** Ширина под содержимое: `clientWidth` включает поля, и доска вылезала за край. */
export function contentWidth(element: HTMLElement | null): number {
  if (!element) return window.innerWidth;
  const style = getComputedStyle(element);
  const padding = (Number.parseFloat(style.paddingLeft) || 0) + (Number.parseFloat(style.paddingRight) || 0);
  return element.clientWidth - padding;
}
