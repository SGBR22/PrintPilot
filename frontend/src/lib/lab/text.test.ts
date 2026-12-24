import { describe, expect, it } from 'vitest';

import { list } from './text';

describe('lab text fields', () => {
  it('splits lists and drops empty items', () => {
    expect(list(' abs, , petg ,', /,/)).toEqual(['abs', 'petg']);
  });
});
