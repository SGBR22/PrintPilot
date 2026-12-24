/** Разбор полей формы лаборатории, которые пользователь пишет строками. */

/** Непустые элементы через разделитель, без пробелов по краям. */
export function list(text: string, separator: RegExp): string[] {
  return text
    .split(separator)
    .map((item) => item.trim())
    .filter((item) => item !== '');
}
