/**
 * Позиционирование всплывающих панелей (меню профилей).
 *
 * Панель рисуется в `position: fixed`, поэтому не обрезается прокручиваемым
 * контейнером рабочей области. Здесь живёт только математика: где поставить
 * панель относительно кнопки, чтобы она целиком осталась в окне и не заезжала
 * под боковую панель.
 *
 * Модуль не зависит от DOM: границы приходят прямоугольниками, поэтому
 * поведение проверяется тестами без браузера.
 */

/** Прямоугольник кнопки-якоря во viewport-координатах. */
export interface AnchorRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

/** Размер панели. */
export interface PanelSize {
  width: number;
  height: number;
}

/** Размер окна. */
export interface ViewportSize {
  width: number;
  height: number;
}

/** Область, за пределы которой панель не должна выходить (обычно контент). */
export interface BoundaryRect {
  left: number;
  right: number;
}

/** Результат расчёта. */
export interface PanelPlacement {
  /** Отступ сверху в пикселях. */
  top: number;
  /** Отступ слева в пикселях. */
  left: number;
  /** Итоговая ширина: панель не шире доступной области. */
  width: number;
  /** С какой стороны от кнопки встала панель. */
  placement: 'below' | 'above';
}

/** Минимальный зазор до краёв и между кнопкой и панелью. */
export const DEFAULT_MARGIN = 8;

/** Зазор между кнопкой и панелью. */
const OFFSET = 6;

/**
 * Ставит панель под кнопкой, при нехватке места — над ней.
 *
 * Ширина ограничивается доступной областью, координаты зажимаются так, чтобы
 * панель не выходила за окно и за границу контента (сайдбар остаётся видимым).
 */
export function placePanel(
  anchor: AnchorRect,
  panel: PanelSize,
  viewport: ViewportSize,
  boundary?: BoundaryRect,
  margin: number = DEFAULT_MARGIN,
): PanelPlacement {
  const minLeft = Math.max(margin, (boundary?.left ?? 0) + margin);
  const maxRight = Math.min(
    viewport.width - margin,
    (boundary?.right ?? viewport.width) - margin,
  );
  const availableWidth = Math.max(0, maxRight - minLeft);
  const desiredWidth = Number.isFinite(panel.width) ? panel.width : availableWidth;
  const width = Math.min(desiredWidth, availableWidth);
  const height = Number.isFinite(panel.height) ? panel.height : 0;

  const preferredLeft = anchor.right - width;
  const maxLeft = Math.max(minLeft, maxRight - width);
  // У левого края области правое выравнивание уводило бы панель под сайдбар:
  // в этом случае прижимаем её к левому краю кнопки.
  const left =
    preferredLeft >= minLeft
      ? clamp(preferredLeft, minLeft, maxLeft)
      : clamp(anchor.left, minLeft, maxLeft);

  const belowTop = anchor.bottom + OFFSET;
  const aboveTop = anchor.top - OFFSET - height;
  const maxTop = Math.max(margin, viewport.height - margin - height);

  const fitsBelow = belowTop + height <= viewport.height - margin;
  const fitsAbove = aboveTop >= margin;

  if (fitsBelow) {
    return { top: belowTop, left, width, placement: 'below' };
  }
  if (fitsAbove) {
    return { top: aboveTop, left, width, placement: 'above' };
  }

  // Панель выше окна: прижимаем к верху, прокрутка будет внутри неё.
  return {
    top: clamp(belowTop, margin, maxTop),
    left,
    width,
    placement: 'below',
  };
}

function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) return min;
  if (max < min) return min;
  return Math.min(max, Math.max(min, value));
}
