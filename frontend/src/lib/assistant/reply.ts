/** Кусок ответа: слово или пробелы, возможно жирные. */
export interface Piece {
  text: string;
  bold: boolean;
}

/**
 * Разбирает ответ модели на слова для показа.
 *
 * Из разметки понимает только то, чем модели пользуются в коротких ответах:
 * `**жирный**`, заголовки и списки. Остальное остаётся текстом, HTML не создаётся.
 */
export function pieces(reply: string): Piece[] {
  const text = reply.replace(/^#{1,6}\s+(.+)$/gm, '**$1**').replace(/^(\s*)[-*]\s+/gm, '$1• ');
  return text.split(/(\*\*(?=\S)[^*\n]+(?<=\S)\*\*)/).flatMap((part) => {
    const bold = /^\*\*(?=\S)[^*\n]+(?<=\S)\*\*$/.test(part);
    return (bold ? part.slice(2, -2) : part)
      .split(/(\s+)/)
      .filter((word) => word !== '')
      .map((word) => ({ text: word, bold }));
  });
}
