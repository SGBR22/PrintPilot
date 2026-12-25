/** Раскладка деталей на столе, пока их не поставили руками. */

const GAP = 12;

/** Середины прямоугольников, уложенных рядами; вся раскладка вокруг нуля. */
export function arrange(sizes: [width: number, depth: number][]): [x: number, y: number][] {
  const area = sizes.reduce((sum, [width, depth]) => sum + (width + GAP) * (depth + GAP), 0);
  const limit = Math.max(Math.sqrt(area) * 1.3, ...sizes.map(([width]) => width));
  let [x, y, row, right] = [0, 0, 0, 0];
  const places: [number, number][] = sizes.map(() => [0, 0]);
  // Похожие по глубине стоят в одном ряду: меньше пустого места.
  const order = sizes.map((_, at) => at).sort((a, b) => (sizes[b]?.[1] ?? 0) - (sizes[a]?.[1] ?? 0));
  for (const at of order) {
    const [width, depth] = sizes[at] ?? [0, 0];
    if (x > 0 && x + width > limit) {
      [x, y, row] = [0, y + row + GAP, 0];
    }
    places[at] = [x + width / 2, y + depth / 2];
    x += width + GAP;
    row = Math.max(row, depth);
    right = Math.max(right, x - GAP);
  }
  return places.map(([px, py]) => [px - right / 2, (y + row) / 2 - py]);
}
