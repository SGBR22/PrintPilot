/** Разбор полей формы лаборатории, которые пользователь пишет строками. */

/** Непустые элементы через разделитель, без пробелов по краям. */
export function list(text: string, separator: RegExp): string[] {
  return text
    .split(separator)
    .map((item) => item.trim())
    .filter((item) => item !== '');
}

/** «параметр = значение» по строке; значение может само содержать «=». */
export function parseParams(text: string): Record<string, string> {
  const params: Record<string, string> = {};
  for (const line of list(text, /\n/)) {
    const [key = '', ...rest] = line.split('=');
    if (key.trim() !== '') params[key.trim()] = rest.join('=').trim();
  }
  return params;
}
