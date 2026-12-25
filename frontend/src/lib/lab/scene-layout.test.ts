import { describe, expect, it } from 'vitest';

import { arrange } from './scene-layout';

describe('arrange', () => {
  it('детали не пересекаются и стоят вокруг середины', () => {
    const sizes: [number, number][] = [[300, 20], [40, 40], [40, 80], [10, 10], [120, 60]];
    const places = arrange(sizes);
    for (let a = 0; a < sizes.length; a++) {
      for (let b = a + 1; b < sizes.length; b++) {
        const apart = [0, 1].some((axis) => Math.abs(places[a]![axis]! - places[b]![axis]!) >= (sizes[a]![axis]! + sizes[b]![axis]!) / 2);
        expect(apart, `${a} и ${b}`).toBe(true);
      }
    }
    const left = Math.min(...places.map(([x], at) => x - sizes[at]![0] / 2));
    const right = Math.max(...places.map(([x], at) => x + sizes[at]![0] / 2));
    expect(left + right).toBeCloseTo(0);
    expect(arrange([])).toEqual([]);
  });
});
