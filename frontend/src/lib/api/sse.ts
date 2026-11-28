/**
 * Разбор Server-Sent Events для потока телеметрии принтеров.
 *
 * SSE приходит чанками произвольного размера, а событие отделяется пустой
 * строкой. Парсер терпим к разрезанным сообщениям, игнорирует keep-alive
 * комментарии и склеивает несколько строк `data:` одного события.
 */
export type SseHandler = (payload: string) => void;

export function createSseParser(handle: SseHandler): (chunk: string) => void {
  let pending = '';

  return (chunk: string) => {
    pending += chunk;

    let boundary = pending.search(/\r?\n\r?\n/);
    while (boundary >= 0) {
      const raw = pending.slice(0, boundary);
      const separator = pending.slice(boundary).match(/^\r?\n\r?\n/)?.[0] ?? '';
      pending = pending.slice(boundary + separator.length);

      const data = raw
        .split(/\r?\n/)
        .filter((line) => line.startsWith('data:'))
        .map((line) => line.slice(5).replace(/^ /, ''))
        .join('\n');

      if (data !== '') handle(data);
      boundary = pending.search(/\r?\n\r?\n/);
    }
  };
}
