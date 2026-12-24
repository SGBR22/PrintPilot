import { expect, it } from 'vitest';

import { isSearched, markSearched, SEARCH_TTL_MS } from './search';

it('обыск повторяется только через полчаса после ухода', () => {
  expect(isSearched(0)).toBe(false);
  markSearched(1000);
  expect(isSearched(1000 + 10 * 60_000)).toBe(true);
  expect(isSearched(1000 + SEARCH_TTL_MS)).toBe(false);
});
