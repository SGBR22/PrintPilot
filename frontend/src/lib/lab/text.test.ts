import { describe, expect, it } from 'vitest';

import { list, parseParams } from './text';

describe('lab text fields', () => {
  it('splits lists and drops empty items', () => {
    expect(list(' abs, , petg ,', /,/)).toEqual(['abs', 'petg']);
  });

  it('parses one parameter per line', () => {
    expect(parseParams('сопло = 240\n\n  поток=0.98  \nG-code = M221 S=98\n= пусто')).toEqual({
      сопло: '240',
      поток: '0.98',
      'G-code': 'M221 S=98',
    });
  });
});
