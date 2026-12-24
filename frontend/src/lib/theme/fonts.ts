/**
 * Верхняя метрика шрифтов из пакетов, при которой прописные стоят ровно
 * по центру строки. У остальных пакетов она уже верная; системные — в `fonts.css`.
 * WebKit правку не знает и оставляет как есть.
 */
const ASCENT: Readonly<Record<string, string>> = {
  'Literata Variable': '104%',
  'Playfair Display Variable': '96%',
  'Manrope Variable': '102%',
  'Jura Variable': '87%',
  'Shantell Sans Variable': '105%',
  'JetBrains Mono Variable': '105%',
};

export function centerFonts(fonts: Iterable<FontFace> = document.fonts): void {
  for (const face of fonts) {
    const ascent = ASCENT[face.family.replace(/["']/g, '')];
    if (ascent) face.ascentOverride = ascent;
  }
}
