import { describe, expect, it } from 'vitest';

import { centerFonts } from './fonts';

describe('centerFonts', () => {
  it('правит только шрифты со сдвинутыми прописными', () => {
    const faces = ['"Literata Variable"', 'Inter Variable'].map(
      (family) => ({ family, ascentOverride: 'normal' }) as FontFace,
    );
    centerFonts(faces);
    expect(faces.map((face) => face.ascentOverride)).toEqual(['104%', 'normal']);
  });
});
