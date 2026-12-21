import { describe, expect, it } from 'vitest';

import { pieces } from './reply';

const plain = (reply: string) => pieces(reply).map((piece) => piece.text).join('');
const bold = (reply: string) => pieces(reply).filter((piece) => piece.bold).map((piece) => piece.text).join('');

describe('pieces', () => {
  it('понимает жирный текст, списки и заголовки', () => {
    expect(plain('## Итог\n- **PETG**: 80 °C\n* PLA')).toBe('Итог\n• PETG: 80 °C\n• PLA');
    expect(bold('## Итог\n- **PETG**: 80 °C')).toBe('ИтогPETG');
  });

  it('не трогает остальное', () => {
    expect(plain('2 ** 3 <b>x</b> **не закрыт')).toBe('2 ** 3 <b>x</b> **не закрыт');
    expect(pieces('')).toEqual([]);
  });
});
